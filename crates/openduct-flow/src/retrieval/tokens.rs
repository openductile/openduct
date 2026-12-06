// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Tokens, estimated: how many tokens a model's tokenizer makes of a text, worked out from its words without the
//! tokenizer's vocabulary - for `split_text` with `by: tokens`, whose sizes are in tokens.
//!
//! A text is cut into words the way byte-pair tokenizers cut it before they merge: letters (with the space or mark
//! before them), digits in threes, runs of other marks, white space. Each word is then given a cost: a short Latin
//! word (with its space) one token, a longer one more by its length; a group of digits and a run of white space one;
//! a run of marks one, more when it is long; and a letter of another script by what that script costs (Chinese,
//! Japanese and Korean about one each, Cyrillic about 0.6, Greek about one, Arabic and Hebrew about 0.9, the Indic
//! scripts about 1.35). The costs were set against OpenAI's `cl100k_base` encoding (its embedding models and GPT-4):
//! on English, Markdown, YAML and code the estimate came out 0 to 16% above the exact count, and on German, French,
//! Spanish, Russian, Chinese, Japanese, Korean, Hindi, Arabic and Greek within 10% either side. Other models'
//! tokenizers count somewhat differently: leave room.

use super::split::Piece;

/// A short Latin word: one token.
const SHORT: usize = 5;
/// The letters past [`SHORT`] each further token takes: after a space, and without one.
const PER_TOKEN_SPACED: f64 = 4.0;
const PER_TOKEN_BARE: f64 = 3.0;
/// What a mark or a space before a word's letters adds.
const LEAD: f64 = 0.3;
/// What an accented Latin letter adds.
const ACCENTED: f64 = 0.6;
/// What each mark of a run past its third adds.
const MARKS: f64 = 0.5;

/// What one letter (or mark) of a script other than Latin costs.
fn letter_cost(c: char) -> f64 {
    match u32::from(c) {
        // Chinese, Japanese and Korean.
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0x2_0000.. => 1.1,
        0x0370..=0x03FF => 1.05,        // Greek
        0x0400..=0x052F => 0.62,        // Cyrillic
        0x0590..=0x06FF => 0.9,         // Hebrew, Arabic
        0x0900..=0x0DFF => 1.35,        // Devanagari and the other Indic scripts
        0x0080..=0x024F => ACCENTED,    // accented Latin
        _ => c.len_utf8() as f64 / 2.0, // anything else: by its bytes
    }
}

fn is_letter(c: char) -> bool {
    c.is_alphabetic()
}

fn is_digit(c: char) -> bool {
    c.is_numeric()
}

fn is_mark(c: char) -> bool {
    !c.is_whitespace() && !is_letter(c) && !is_digit(c)
}

/// The words of `chars[from..to]`, as spans: see the module's description.
pub(crate) fn words(chars: &[char], (from, to): (usize, usize)) -> Vec<(usize, usize)> {
    let at = |i: usize| if i < to { chars.get(i).copied() } else { None };
    let run = |mut j: usize, f: &dyn Fn(char) -> bool| {
        while at(j).is_some_and(f) {
            j += 1;
        }
        j
    };
    let line_ends = |c: char| c == '\n' || c == '\r';
    let mut out = Vec::new();
    let mut i = from;
    while let Some(c) = at(i) {
        let next = at(i + 1);
        let end = if let Some(n) = contraction(chars, i, to) {
            i + n
        } else if is_letter(c) {
            run(i, &is_letter)
        } else if !line_ends(c) && !is_digit(c) && next.is_some_and(is_letter) {
            // A space or a mark, then letters: one word.
            run(i + 1, &is_letter)
        } else if is_digit(c) {
            let mut j = i;
            while j - i < 3 && at(j).is_some_and(is_digit) {
                j += 1;
            }
            j
        } else if is_mark(c) || (c == ' ' && next.is_some_and(is_mark)) {
            let marks = run(if c == ' ' { i + 1 } else { i }, &is_mark);
            run(marks, &line_ends)
        } else {
            white(chars, i, to)
        };
        let end = end.clamp(i + 1, to);
        out.push((i, end));
        i = end;
    }
    out
}

/// The length of the English ending at `i` ('s, 't, 're, 've, 'm, 'll, 'd), if one is there.
fn contraction(chars: &[char], i: usize, to: usize) -> Option<usize> {
    if chars.get(i) != Some(&'\'') {
        return None;
    }
    let low = |k: usize| {
        (i + k < to)
            .then(|| chars.get(i + k))
            .flatten()
            .map(char::to_ascii_lowercase)
    };
    match (low(1), low(2)) {
        (Some('s' | 't' | 'm' | 'd'), _) => Some(2),
        (Some('r' | 'v'), Some('e')) | (Some('l'), Some('l')) => Some(3),
        _ => None,
    }
}

/// A run of white space from `i`: up to its last line end if it has one; else all of it at the text's end, or all
/// but its last character (which goes with the word after it).
fn white(chars: &[char], i: usize, to: usize) -> usize {
    let mut j = i;
    while j < to && chars.get(j).is_some_and(|c| c.is_whitespace()) {
        j += 1;
    }
    if let Some(last) = (i..j).rev().find(|k| matches!(chars.get(*k), Some('\n' | '\r'))) {
        return last + 1;
    }
    if j < to && j - i > 1 { j - 1 } else { j }
}

/// What one word costs, in tokens (a fraction: a text's words are added up, then rounded up).
pub(crate) fn cost(word: &[char]) -> f64 {
    let spaced = word.first() == Some(&' ');
    let core = if spaced {
        word.get(1..).unwrap_or_default()
    } else {
        word
    };
    if core.is_empty() || word.iter().all(|c| c.is_whitespace()) || word.iter().all(|c| is_digit(*c)) {
        return 1.0;
    }
    let letters = core.iter().filter(|c| is_letter(**c)).count();
    if letters > 0 && letters + 1 >= core.len() {
        let lead = if letters == core.len() { 0.0 } else { LEAD };
        let latin = core
            .iter()
            .filter(|c| is_letter(**c))
            .all(|c| u32::from(*c) < 0x250);
        if latin {
            let per = if spaced { PER_TOKEN_SPACED } else { PER_TOKEN_BARE };
            let length = letters.saturating_sub(SHORT) as f64 / per;
            let accented = core.iter().filter(|c| !c.is_ascii() && is_letter(**c)).count() as f64 * ACCENTED;
            return 1.0 + length + lead + accented;
        }
        let script: f64 = core
            .iter()
            .filter(|c| is_letter(**c))
            .map(|c| letter_cost(*c))
            .sum();
        return script.max(1.0) + lead;
    }
    let plain = core.iter().filter(|c| c.is_ascii()).count();
    let base = if plain > 0 {
        1.0 + plain.saturating_sub(3) as f64 * MARKS
    } else {
        0.0
    };
    let other: f64 = core
        .iter()
        .filter(|c| !c.is_ascii())
        .map(|c| letter_cost(*c))
        .sum();
    (base + other).max(1.0)
}

/// A text cut into pieces of about `size` tokens at most, each beginning with about `overlap` tokens of the one
/// before: whole words, but a word longer than a piece is cut by its length. Each piece knows its tokens.
pub(crate) fn pieces(chars: &[char], size: usize, overlap: usize) -> Vec<Piece> {
    let (size, overlap) = (size.max(1) as f64, overlap as f64);
    let mut units: Vec<(usize, usize, f64)> = Vec::new();
    for (start, end) in words(chars, (0, chars.len())) {
        let c = cost(chars.get(start..end).unwrap_or_default());
        if c <= size {
            units.push((start, end, c));
            continue;
        }
        // A word longer than a piece: cut by its length, each part about `size` tokens.
        let parts = (c / size).ceil().max(1.0) as usize;
        let length = end - start;
        for p in 0..parts {
            let (a, b) = (start + length * p / parts, start + length * (p + 1) / parts);
            if b > a {
                units.push((a, b, c / parts as f64));
            }
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < units.len() {
        let mut total = 0.0;
        let mut j = i;
        while let Some((_, _, c)) = units.get(j) {
            if j > i && total + c > size {
                break;
            }
            total += c;
            j += 1;
        }
        if let (Some(first), Some(last)) = (units.get(i), units.get(j.saturating_sub(1))) {
            let (mut start, mut end) = (first.0, last.1);
            while start < end && chars.get(start).is_some_and(|c| c.is_whitespace()) {
                start += 1;
            }
            while end > start && chars.get(end - 1).is_some_and(|c| c.is_whitespace()) {
                end -= 1;
            }
            if end > start {
                out.push(Piece {
                    start,
                    end,
                    headings: Vec::new(),
                    tokens: Some(total.ceil() as usize),
                });
            }
        }
        if j >= units.len() {
            break;
        }
        // The next piece begins with the last words of this one, as many as fit in the overlap.
        let mut k = j;
        let mut back = 0.0;
        while k > i + 1 {
            let Some((_, _, c)) = units.get(k - 1) else { break };
            if back + c > overlap {
                break;
            }
            back += c;
            k -= 1;
        }
        i = k;
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    /// About how many tokens a text is.
    fn count(text: &str) -> usize {
        let chars: Vec<char> = text.chars().collect();
        let total: f64 = words(&chars, (0, chars.len()))
            .iter()
            .map(|(s, e)| cost(chars.get(*s..*e).unwrap_or_default()))
            .sum();
        total.ceil() as usize
    }

    fn said(text: &str) -> Vec<String> {
        let chars: Vec<char> = text.chars().collect();
        words(&chars, (0, chars.len()))
            .into_iter()
            .map(|(s, e)| chars[s..e].iter().collect())
            .collect()
    }

    #[test]
    fn words_are_cut_as_a_byte_pair_tokenizer_cuts_them() {
        assert_eq!(said("hello world"), ["hello", " world"]);
        assert_eq!(
            said("It's 12345 (yes)!\n\n  Next"),
            ["It", "'s", " ", "123", "45", " (", "yes", ")!\n\n", " ", " Next"]
        );
        assert_eq!(said("a  b   "), ["a", " ", " b", "   "]);
        assert_eq!(said("商店星期日"), ["商店星期日"]);
    }

    #[test]
    fn a_count_is_near_the_exact_one_for_common_texts() {
        // The exact counts, by cl100k_base: 2, 6, 21, 19, 50.
        assert_eq!(count("hello world"), 2);
        let cases = [
            ("tiktoken is great!", 6),
            (
                "The shop opens on Sunday at ten and closes at four. Orders received before noon ship the same day.",
                21,
            ),
            (
                "Der Laden öffnet am Sonntag um zehn Uhr und schließt um vier.",
                19,
            ),
            (
                "商店星期日上午十点开门，下午四点关门。中午之前收到的订单当天发货。如对发票有疑问，请写信给会计部门。",
                50,
            ),
        ];
        for (text, exact) in cases {
            let n = count(text) as f64;
            assert!(
                (n / f64::from(exact) - 1.0).abs() <= 0.2,
                "{text}: {n} for {exact}"
            );
        }
        assert_eq!(count(""), 0);
    }

    #[test]
    fn pieces_hold_whole_words_up_to_the_size_and_overlap_by_words() {
        let text = "one two three four five six seven eight nine ten eleven twelve";
        let chars: Vec<char> = text.chars().collect();
        let got: Vec<(String, usize)> = pieces(&chars, 4, 0)
            .into_iter()
            .map(|p| (chars[p.start..p.end].iter().collect(), p.tokens.unwrap()))
            .collect();
        assert_eq!(got[0], ("one two three four".to_owned(), 4));
        assert!(got.iter().all(|(_, t)| *t <= 4));
        let joined: Vec<String> = got.iter().map(|(t, _)| t.clone()).collect();
        assert_eq!(joined.join(" "), text, "nothing lost, nothing doubled");
        let overlapped: Vec<String> = pieces(&chars, 4, 2)
            .into_iter()
            .map(|p| chars[p.start..p.end].iter().collect())
            .collect();
        assert_eq!(overlapped[1], "three four five six", "{overlapped:?}");
    }

    #[test]
    fn a_word_longer_than_a_piece_is_cut_and_white_space_makes_no_piece() {
        let long = "x".repeat(400);
        let chars: Vec<char> = long.chars().collect();
        let got = pieces(&chars, 50, 0);
        assert!(got.len() > 1);
        assert!(got.iter().all(|p| p.tokens.unwrap() <= 50), "{got:?}");
        assert_eq!(got.last().unwrap().end, 400);
        let blank: Vec<char> = " \n\n  \t".chars().collect();
        assert!(pieces(&blank, 50, 0).is_empty());
    }
}
