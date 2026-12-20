// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Text compared the way people type it: accents left out, letters swapped, a name half remembered. Accents are
//! taken off ([`unaccent`]), two texts are scored by the three-letter pieces they share ([`similarity`], the measure
//! PostgreSQL's `pg_trgm` uses) and by the fewest slips of the keyboard between them ([`edit_distance`]). Both
//! formula engines and the `match` step call these, so they answer alike.

use std::collections::BTreeSet;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The longest text compared: a name or a line someone typed, not a document.
pub const MAX_COMPARED: usize = 10_000;
/// The longest text an edit distance is worked out for: its work grows with both lengths multiplied.
pub const MAX_EDITED: usize = 1_000;

/// Whether a letter is of a script whose accents are marks on a base letter that reads without them: Latin, Greek
/// and Cyrillic. In others (Devanagari, Arabic, Thai) the marks are vowels, and taking them off changes the word.
fn loses_its_marks(base: char) -> bool {
    matches!(u32::from(base),
        0x0041..=0x024F | 0x1E00..=0x1EFF | 0x0370..=0x03FF | 0x1F00..=0x1FFF | 0x0400..=0x052F)
}

/// Letters that are one letter with no mark to take off, as they are written without it.
fn plain(letter: char) -> Option<&'static str> {
    Some(match letter {
        'ß' => "ss",
        'ẞ' => "SS",
        'æ' => "ae",
        'Æ' => "AE",
        'œ' => "oe",
        'Œ' => "OE",
        'ø' => "o",
        'Ø' => "O",
        'đ' | 'ð' => "d",
        'Đ' | 'Ð' => "D",
        'ł' => "l",
        'Ł' => "L",
        'þ' => "th",
        'Þ' => "Th",
        'ı' => "i",
        _ => return None,
    })
}

/// The text with its accents taken off: `sódica` as `sodica`, `Müller` as `Muller`, `straße` as `strasse`. Latin,
/// Greek and Cyrillic letters lose their marks; text in other scripts stays as it is.
pub fn unaccent(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut base = ' ';
    for c in text.nfd() {
        if is_combining_mark(c) {
            if !loses_its_marks(base) {
                out.push(c);
            }
            continue;
        }
        base = c;
        match plain(c) {
            Some(written) => out.push_str(written),
            None => out.push(c),
        }
    }
    out.nfc().collect()
}

/// A text as it is compared: without accents, in lower case.
pub fn folded(text: &str) -> String {
    unaccent(text).to_lowercase()
}

/// A text's words as they are compared: runs of letters and digits, folded.
pub fn words(text: &str) -> Vec<String> {
    folded(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// The three-letter pieces of a text, as `pg_trgm` takes them: each word of letters and digits, folded, with two
/// spaces before it and one after - `cat` gives `  c`, ` ca`, `cat` and `at `.
pub fn trigrams(text: &str) -> BTreeSet<[char; 3]> {
    let mut pieces = BTreeSet::new();
    for word in words(text) {
        let padded: Vec<char> = "  ".chars().chain(word.chars()).chain(" ".chars()).collect();
        for piece in padded.windows(3) {
            if let [a, b, c] = piece {
                pieces.insert([*a, *b, *c]);
            }
        }
    }
    pieces
}

/// How alike two sets of pieces are: the share of all their pieces that both have, 0 to 1.
pub fn shared(a: &BTreeSet<[char; 3]>, b: &BTreeSet<[char; 3]>) -> f64 {
    let both = a.intersection(b).count();
    let all = a.len() + b.len() - both;
    if all == 0 {
        return 0.0;
    }
    // Counts of pieces of texts of at most MAX_COMPARED letters: far inside what a double holds exactly.
    #[allow(clippy::cast_precision_loss)]
    {
        both as f64 / all as f64
    }
}

/// How alike two texts are, 0 (nothing shared) to 1 (the same words): the share of their three-letter pieces that
/// both have, accents and case aside. `word` and `words` score 0.571429, as in PostgreSQL.
pub fn similarity(a: &str, b: &str) -> Result<f64, String> {
    for text in [a, b] {
        if text.len() > MAX_COMPARED {
            return Err(format!(
                "a text of {} bytes: at most {MAX_COMPARED} are compared",
                text.len()
            ));
        }
    }
    Ok(shared(&trigrams(a), &trigrams(b)))
}

/// [`similarity`] as the exact number a formula gives: to six decimal places, as PostgreSQL shows it.
pub fn similarity_number(a: &str, b: &str) -> Result<rust_decimal::Decimal, String> {
    for text in [a, b] {
        if text.len() > MAX_COMPARED {
            return Err(format!(
                "a text of {} bytes: at most {MAX_COMPARED} are compared",
                text.len()
            ));
        }
    }
    let (a, b) = (trigrams(a), trigrams(b));
    let both = a.intersection(&b).count();
    let all = a.len() + b.len() - both;
    Ok(rust_decimal::Decimal::from(both)
        .checked_div(rust_decimal::Decimal::from(all))
        .map_or(rust_decimal::Decimal::ZERO, |share| share.round_dp(6).normalize()))
}

/// The fewest slips of the keyboard that make one text the other: a letter added, left out or mistyped, or two
/// neighbours swapped (`teh` for `the` is one). Letters are compared as they are: fold or lower the texts first to
/// set case and accents aside.
pub fn edit_distance(a: &str, b: &str) -> Result<usize, String> {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    if a.len() > MAX_EDITED || b.len() > MAX_EDITED {
        return Err(format!(
            "a text of {} letters: at most {MAX_EDITED}",
            a.len().max(b.len())
        ));
    }
    // Three rows of the table are enough: the one being filled, the one before, and the one before that for a swap.
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut row = Vec::with_capacity(b.len() + 1);
        row.push(i + 1);
        for (j, y) in b.iter().enumerate() {
            let cost = usize::from(x != y);
            let at = |r: &[usize], k: usize| r.get(k).copied().unwrap_or(usize::MAX - 1);
            let mut least = (at(&last, j + 1) + 1)
                .min(at(&row, j) + 1)
                .min(at(&last, j) + cost);
            let swapped = i > 0 && j > 0 && a.get(i - 1) == Some(y) && b.get(j - 1) == Some(x);
            if swapped {
                least = least.min(at(&before, j - 1) + 1);
            }
            row.push(least);
        }
        before = std::mem::replace(&mut last, row);
    }
    Ok(last.last().copied().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::float_cmp)]

    use super::*;

    #[test]
    fn accents_come_off_latin_greek_and_cyrillic_and_stay_where_they_are_the_word() {
        for (given, plain) in [
            ("dipirona sódica", "dipirona sodica"),
            ("São João", "Sao Joao"),
            ("año, niño, pingüino", "ano, nino, pinguino"),
            ("Müller Straße", "Muller Strasse"),
            ("Ærø smørrebrød", "AEro smorrebrod"),
            ("Łódź", "Lodz"),
            ("Tiếng Việt", "Tieng Viet"),
            ("Ελληνικά", "Ελληνικα"),
            ("ёлка", "елка"),
            // Hindi in Latin letters, as people type it, loses its marks; in Devanagari the marks are its vowels.
            ("davā kī golī", "dava ki goli"),
            ("दवा की गोली", "दवा की गोली"),
            ("日本語 abc", "日本語 abc"),
            ("", ""),
        ] {
            assert_eq!(unaccent(given), plain, "{given}");
        }
    }

    #[test]
    fn similarity_is_the_share_of_three_letter_pieces_as_postgres_counts_them() {
        // PostgreSQL's own page: the pieces of "cat", and similarity('word', 'words') = 0.571429.
        let cat: Vec<String> = trigrams("cat").iter().map(|t| t.iter().collect()).collect();
        assert_eq!(cat, ["  c", " ca", "at ", "cat"]);
        assert_eq!(trigrams("foo|bar").len(), 8);
        let round = |n: f64| (n * 1_000_000.0).round() / 1_000_000.0;
        assert_eq!(round(similarity("word", "words").unwrap()), 0.571_429);
        // 4 pieces shared of the 11 there are: " w", " wo", "wor", "ord".
        assert_eq!(round(similarity("word", "two words").unwrap()), 0.363_636);
        assert_eq!(similarity("Dipirona Sódica", "dipirona sodica").unwrap(), 1.0);
        assert_eq!(similarity("abc", "xyz").unwrap(), 0.0);
        assert_eq!(similarity("", "").unwrap(), 0.0);
        assert_eq!(similarity("!!", "abc").unwrap(), 0.0);
        assert!(similarity("paracetamol", "paracetmol").unwrap() > 0.6);
        assert_eq!(
            similarity_number("word", "words").unwrap().to_string(),
            "0.571429"
        );
        assert_eq!(similarity_number("", "!").unwrap().to_string(), "0");
        assert_eq!(similarity_number("Sódica", "sodica").unwrap().to_string(), "1");
        assert!(similarity(&"a".repeat(MAX_COMPARED + 1), "a").is_err());
    }

    #[test]
    fn an_edit_distance_counts_a_swap_of_neighbours_as_one() {
        for (a, b, slips) in [
            ("the", "teh", 1),
            ("kitten", "sitting", 3),
            ("dipirona", "dipriona", 1),
            ("ca", "abc", 3),
            ("", "abc", 3),
            ("same", "same", 0),
            ("Año", "Ano", 1),
        ] {
            assert_eq!(edit_distance(a, b).unwrap(), slips, "{a} {b}");
            assert_eq!(edit_distance(b, a).unwrap(), slips, "{b} {a}");
        }
        assert!(edit_distance(&"a".repeat(MAX_EDITED + 1), "a").is_err());
    }
}
