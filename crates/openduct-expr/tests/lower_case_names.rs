// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The lower-case names, XML and compressed text in every situation: blanks, edges, what is refused and why, and the
//! limits that keep a document or a compressed text from growing past what a text may hold.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Write as _;

use openduct_expr::{Env, Value, compile_formula};

const PO: &str = r#"<?xml version="1.0"?><!-- an order --><PurchaseOrder number="PO-7" xmlns:x="urn:x"><Lines><Line no="1"><Sku>PAP-A4</Sku><Qty>5</Qty></Line><Line no="2"><Sku>TON-K</Sku><Qty>2</Qty></Line><Line no="3"><Sku>ENV-10</Sku><Qty>1</Qty></Line></Lines><x:Note lang="en">Rush &amp; <![CDATA[<fragile>]]></x:Note><Empty/></PurchaseOrder>"#;

fn input() -> Value {
    let po = serde_json::to_string(PO).unwrap();
    Value::parse_json(&format!(
        r#"{{ "placed": "2026-09-14T15:42:10Z", "po": {po}, "nothing": null,
              "customer": {{ "name": "GRACE HOPPER", "id": 7, "email": "g@example.com" }},
              "tags": ["vip", "ca", "vip"], "word": "café-1" }}"#
    ))
    .unwrap()
}

fn run(formula: &str) -> Result<Value, String> {
    compile_formula(formula)?.evaluate(&Env::of(&input()))
}

fn gives(cases: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (formula, want) in cases {
        let want = Value::parse_json(want).unwrap().to_json();
        match run(formula) {
            Ok(v) if v.to_json() == want => {}
            other => wrong.push(format!("{formula}\n    want: {want}\n    got:  {other:?}")),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn refuses(cases: &[(&str, &str)]) {
    for (formula, says) in cases {
        let refused = run(formula).expect_err(formula);
        assert!(refused.contains(says), "{formula}: {refused}");
    }
}

#[test]
fn times_are_written_read_and_cut_in_a_zone() {
    gives(&[
        (r#"format_time(placed)"#, r#""2026-09-14T15:42:10Z""#),
        (
            r#"format_time(placed, "%A %H:%M", "Asia/Tokyo")"#,
            r#""Tuesday 00:42""#,
        ),
        (
            r#"format_time(placed, "", "Asia/Tokyo")"#,
            r#""2026-09-15T00:42:10+09:00""#,
        ),
        (r#"format_time(nothing, "%Y")"#, "null"),
        (
            r#"format_time(parse_time("2026-09-15", "%Y-%m-%d"))"#,
            r#""2026-09-15T00:00:00Z""#,
        ),
        (
            r#"format_time(parse_time("2026-09-15 08:00 +0530", "%Y-%m-%d %H:%M %z"))"#,
            r#""2026-09-15T02:30:00Z""#,
        ),
        (
            r#"format_time(parse_time("15.01.2026 10:30", "%d.%m.%Y %H:%M", "Europe/Berlin"))"#,
            r#""2026-01-15T09:30:00Z""#,
        ),
        (r#"parse_time("")"#, "null"),
        (
            r#"format_time(trunc_time(placed, "month"))"#,
            r#""2026-09-01T00:00:00Z""#,
        ),
        (
            r#"format_time(trunc_time(placed, "years"))"#,
            r#""2026-01-01T00:00:00Z""#,
        ),
        (
            r#"format_time(trunc_time(placed, "hour"))"#,
            r#""2026-09-14T15:00:00Z""#,
        ),
        (
            r#"format_time(trunc_time(placed, "day", "Asia/Tokyo"))"#,
            r#""2026-09-14T15:00:00Z""#,
        ),
        (
            r#"format_time(from_unix(1763200000.5), "%H:%M:%S%.3f")"#,
            r#""09:46:40.500""#,
        ),
        (r#"to_unix(from_unix(0))"#, "0"),
        (
            r#"diff_time(placed, add_time(placed, -3, "hours"), "hours")"#,
            "3",
        ),
        (
            r#"diff_time(add_time(placed, 2, "months"), placed, "months")"#,
            "2",
        ),
        (r#"Weekday(placed)"#, "2"),
        (r#"Weekday(placed, "Asia/Tokyo")"#, "3"),
        (r#"Day(placed, "Pacific/Honolulu")"#, "14"),
        (r#"Minute(placed, "Asia/Kolkata")"#, "12"),
    ]);
    refuses(&[
        (r#"format_time(placed, "%Y", "Mars/Olympus")"#, "not a time zone"),
        (r#"Hour(placed, "nowhere")"#, "not a time zone"),
        (r#"format_time(placed, "%Q")"#, "cannot be read"),
        (r#"parse_time("yesterday", "%Y-%m-%d")"#, "not a time written as"),
        (r#"trunc_time(placed, "fortnight")"#, "not a unit"),
        (r#"from_unix(99999999999999999)"#, "not a time"),
        (r#"add_time(placed, 1, "eons")"#, "not a unit of time"),
    ]);
}

#[test]
fn text_and_patterns() {
    gives(&[
        (r#"title(customer.name)"#, r#""Grace Hopper""#),
        (r#"contains(customer.email, "@example")"#, "true"),
        (r#"contains(tags, "ca")"#, "true"),
        (r#"contains(tags, "us")"#, "false"),
        (r#"contains(nothing, "a")"#, "false"),
        (r#"starts_with(customer.email, "G")"#, "false"),
        (r#"StartsWith(customer.email, "G")"#, "true"),
        (r#"ends_with(nothing, "x")"#, "false"),
        (r#"replace("a-b-c", "-", "/")"#, r#""a/b/c""#),
        (r#"replace("abc", "", "x")"#, r#""abc""#),
        (
            r#"Replace("4111111111111111", 1, 12, Rept("*", 12))"#,
            r#""************1111""#,
        ),
        (r#"Replace("abc", 3, 10, "Z")"#, r#""abZ""#),
        (r#"Replace("abc", 9, 1, "Z")"#, r#""abcZ""#),
        (r#"substring(word, 3, 1)"#, r#""é""#),
        (r#"substring(word, 40)"#, r#""""#),
        (r#"pad_left("42", 5, "0")"#, r#""00042""#),
        (r#"pad_left("42", 5)"#, r#""   42""#),
        (r#"pad_right("ab", 5, "xy")"#, r#""abxyx""#),
        (r#"pad_left("toolong", 3, "0")"#, r#""toolong""#),
        (r#"join(tags, ", ")"#, r#""vip, ca, vip""#),
        (r#"join([1, nothing, 2])"#, r#""12""#),
        (r#"fixed(24.5, 2)"#, r#""24.50""#),
        (r#"fixed(2.345, 2)"#, r#""2.35""#),
        (r#"fixed(-2.5, 0)"#, r#""-3""#),
        (r#"ceil(-2.5)"#, "-2"),
        (r#"floor(-2.5)"#, "-3"),
        (r#"to_number("19.90")"#, "19.9"),
        (r#"to_number("abc")"#, "null"),
        (r#"to_text(42)"#, r#""42""#),
        (r#"regex_match("A-17", "^[A-Z]-\d+$")"#, "true"),
        (r#"regex_match(nothing, ".")"#, "false"),
        (r#"regex_extract("order 1042 ok", "\d+")"#, r#""1042""#),
        (r#"regex_extract("v2.7", "v(\d+)\.(\d+)", 2)"#, r#""7""#),
        (r#"regex_extract("v2.7", "v(?P<major>\d+)", "major")"#, r#""2""#),
        (r#"regex_extract("none here", "\d+")"#, "null"),
        (
            r#"regex_replace("2026-11-15", "(\d+)-(\d+)-(\d+)", "$3/$2/$1")"#,
            r#""15/11/2026""#,
        ),
        (r#"regex_replace("ab", "(a)", "${1}1")"#, r#""a1b""#),
        (r#"case(false, "a", false, "b")"#, "null"),
        (r#"url_encode("a b&c")"#, r#""a%20b%26c""#),
        (r#"url_decode("a%20b%26c")"#, r#""a b&c""#),
    ]);
    refuses(&[
        (r#"regex_match("a", "(")"#, "cannot be read"),
        (r#"pad_left("a", 99999999, "0")"#, "at most"),
        (r#"fixed(1, 30)"#, "at most 20 decimals"),
        (r#"substring("abc", -1)"#, "not negative"),
    ]);
}

#[test]
fn records_lists_digests_and_identifiers() {
    gives(&[
        (r#"get(customer, "id")"#, "7"),
        (r#"get(customer, "phone", "none")"#, r#""none""#),
        (r#"get(tags, -1)"#, r#""vip""#),
        (r#"get(tags, 7, "past the end")"#, r#""past the end""#),
        (r#"pick(customer, "id", "nope")"#, r#"{"id": 7}"#),
        (
            r#"pick(customer, ["id", "email"])"#,
            r#"{"id": 7, "email": "g@example.com"}"#,
        ),
        (r#"omit(customer, "email", "name")"#, r#"{"id": 7}"#),
        (r#"merge({a: 1, b: 1}, nothing, {b: 2})"#, r#"{"a": 1, "b": 2}"#),
        (r#"keys({a: 1, b: 2})"#, r#"["a", "b"]"#),
        (r#"values({a: 1, b: 2})"#, "[1, 2]"),
        (r#"unique(tags)"#, r#"["vip", "ca"]"#),
        (r#"reverse(tags)"#, r#"["vip", "ca", "vip"]"#),
        (r#"reverse("abc")"#, r#""cba""#),
        (r#"find(tags, t -> t = "ca")"#, r#""ca""#),
        (r#"find(tags, t -> t = "us")"#, "null"),
        (r#"Find("@", customer.email)"#, "2"),
        (r#"is_null(nothing)"#, "true"),
        (r#"is_null(customer.missing)"#, "true"),
        (r#"is_null("")"#, "false"),
        (r#"parse_json(to_json({a: [1, "x"]})).a"#, r#"[1, "x"]"#),
        (
            r#"sha256("")"#,
            r#""e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855""#,
        ),
        (
            r#"hmac_sha256("", "")"#,
            r#""b613679a0814d9ec772f95d778c35fc5ff1697c493715653c6c712144292c5ad""#,
        ),
        // A key longer than SHA-256's block is hashed first (RFC 2104).
        (
            r#"hmac_sha256("message", Rept("k", 100))"#,
            r#""1c28735416d320163f56f81bdbb83d651eed508d184e6b8b03662740a533293e""#,
        ),
        (r#"uuid() = uuid()"#, "false"),
        (
            r#"regex_match(uuid(), "^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$")"#,
            "true",
        ),
        (r#"Len(GUID())"#, "36"),
    ]);
    refuses(&[
        (r#"pick("text", "a")"#, "not a record"),
        (r#"merge({a: 1}, [1])"#, "not a record"),
        (r#"keys([1])"#, "not a record"),
        (r#"reverse(5)"#, "not a list"),
    ]);
}

#[test]
fn xml_is_read_and_written() {
    gives(&[
        (r#"ParseXML(po).PurchaseOrder.'@number'"#, r#""PO-7""#),
        (
            r#"ForAll(ParseXML(po).PurchaseOrder.Lines.Line, Sku)"#,
            r#"["PAP-A4", "TON-K", "ENV-10"]"#,
        ),
        (
            r#"ParseXML(po).PurchaseOrder.Note"#,
            r##"{"@lang": "en", "#text": "Rush & <fragile>"}"##,
        ),
        (r#"ParseXML(po).PurchaseOrder.Empty"#, r#""""#),
        (
            r#"ParseXML("<a>&#65;&#x42;&lt;&unknown;</a>").a"#,
            r#""AB<&unknown;""#,
        ),
        (r#"ParseXML("<a><b>1</b></a>").a.b"#, r#""1""#),
        (r#"ParseXML(nothing)"#, "null"),
        (r#"XPath(po, "//Line[2]/Sku")"#, r#""TON-K""#),
        (r#"XPath(po, "//Line[last()]/Sku")"#, r#""ENV-10""#),
        (r#"XPath(po, "//Line[@no=""3""]/Qty")"#, r#""1""#),
        (r#"XPath(po, "//Line[Sku='TON-K']/@no")"#, r#""2""#),
        (r#"XPath(po, "/PurchaseOrder/@number")"#, r#""PO-7""#),
        (r#"XPath(po, "//Sku/text()")"#, r#"["PAP-A4", "TON-K", "ENV-10"]"#),
        (r#"XPath(po, "/PurchaseOrder/Lines/*[1]/Qty")"#, r#""5""#),
        (r#"CountRows(XPath(po, "//Line"))"#, "3"),
        (r#"XPath(po, "//Missing")"#, "null"),
        (
            r#"ToXML({ a: { '@id': "1&2", b: ["x", "y"], c: nothing, d: "<&>" } })"#,
            r#""<?xml version=\"1.0\" encoding=\"UTF-8\"?><a id=\"1&amp;2\"><b>x</b><b>y</b><c/><d>&lt;&amp;&gt;</d></a>""#,
        ),
        (
            r#"ToXML({ x: 1, y: 2 })"#,
            r#""<?xml version=\"1.0\" encoding=\"UTF-8\"?><root><x>1</x><y>2</y></root>""#,
        ),
        (
            r#"ToXML({ 'two words': 1 })"#,
            r#""<?xml version=\"1.0\" encoding=\"UTF-8\"?><two_words>1</two_words>""#,
        ),
        (r#"ParseXML(ToXML({ note: { to: "Ada" } })).note.to"#, r#""Ada""#),
    ]);
    refuses(&[
        (r#"ParseXML("<a><b></a>")"#, "closed by"),
        (r#"ParseXML("<a>")"#, "not closed"),
        (r#"ParseXML("just text")"#, "does not start with an element"),
        (r#"ParseXML("<a b=c/>")"#, "not in quotes"),
        (r#"XPath(po, "//Line[")"#, "not closed"),
        (r#"XPath(po, "//Line[0]")"#, "cannot be read"),
        (r#"ToXML("text")"#, "not a record"),
    ]);
}

#[test]
fn a_doctype_never_defines_an_entity() {
    let laughs =
        r#"<!DOCTYPE r [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;">]><r>&b;</r>"#;
    let record = Value::parse_json(&format!(
        r#"{{ "doc": {} }}"#,
        serde_json::to_string(laughs).unwrap()
    ))
    .unwrap();
    let got = compile_formula("ParseXML(doc).r")
        .unwrap()
        .evaluate(&Env::of(&record))
        .unwrap();
    assert_eq!(got.to_json(), r#""&b;""#);
}

#[test]
fn a_document_is_at_most_200_levels_deep() {
    let doc = |n: usize| format!("{}x{}", "<a>".repeat(n), "</a>".repeat(n));
    let ok = Value::parse_json(&format!(r#"{{ "doc": "{}" }}"#, doc(200))).unwrap();
    assert!(
        compile_formula("ParseXML(doc)")
            .unwrap()
            .evaluate(&Env::of(&ok))
            .is_ok()
    );
    let deep = Value::parse_json(&format!(r#"{{ "doc": "{}" }}"#, doc(201))).unwrap();
    let refused = compile_formula("ParseXML(doc)")
        .unwrap()
        .evaluate(&Env::of(&deep))
        .unwrap_err();
    assert!(refused.contains("more than 200 levels deep"), "{refused}");
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            out.push(if i <= chunk.len() {
                char::from(LETTERS[((n >> (18 - 6 * i)) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

#[test]
fn compressed_text_comes_back_and_never_grows_past_a_text() {
    let round = run(r#"Decompress(Compress(word & Rept("ab", 500)))"#).unwrap();
    assert_eq!(round.to_text(), format!("café-1{}", "ab".repeat(500)));
    assert_eq!(run("Compress(nothing)").unwrap().to_json(), "null");
    refuses(&[(
        r#"Decompress("not base64 at all!")"#,
        "not text that compress made",
    )]);
    refuses(&[(r#"Decompress("aGVsbG8=")"#, "not text that compress made")]);

    // 8 MiB of zeros packs into a few kilobytes: given back, it is refused at what a text may hold.
    let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    packer.write_all(&vec![b'0'; 8 << 20]).unwrap();
    let bomb = base64(&packer.finish().unwrap());
    assert!(bomb.len() < 64 * 1024);
    let record = Value::parse_json(&format!(r#"{{ "packed": "{bomb}" }}"#)).unwrap();
    let refused = compile_formula("Decompress(packed)")
        .unwrap()
        .evaluate(&Env::of(&record))
        .unwrap_err();
    assert!(refused.contains("at most"), "{refused}");
}

#[test]
fn text_is_matched_the_way_people_type_it() {
    gives(&[
        (r#"unaccent("dipirona sódica")"#, r#""dipirona sodica""#),
        (r#"unaccent("Müller Straße")"#, r#""Muller Strasse""#),
        (r#"unaccent(word)"#, r#""cafe-1""#),
        (r#"unaccent("दवा")"#, r#""दवा""#),
        (r#"unaccent(nothing)"#, "null"),
        // PostgreSQL's own example.
        (r#"similarity("word", "words")"#, "0.571429"),
        (r#"similarity("Dipirona Sódica", "dipirona sodica")"#, "1"),
        (r#"similarity(word, nothing)"#, "0"),
        (r#"similarity("ibuprofeno", "paracetamol") < 0.2"#, "true"),
        (r#"edit_distance("teh", "the")"#, "1"),
        (r#"edit_distance("paracetmol", "paracetamol")"#, "1"),
        (r#"edit_distance(nothing, "abc")"#, "3"),
        (r#"edit_distance(Lower(unaccent("SÓDICA")), "sodica")"#, "0"),
    ]);
    refuses(&[(r#"edit_distance(pad_left("a", 1001, "a"), "a")"#, "at most 1000")]);
}

#[test]
fn the_addresses_in_a_text_come_with_where_they_are() {
    gives(&[
        // The accent is 2 bytes and the rocket 4: the bytes are not the characters.
        (
            r#"links_in("Café 🚀 lire https://example.com/a?b=1 demain")"#,
            r#"[{"url":"https://example.com/a?b=1","start":13,"length":25,"byte_start":16,"byte_end":41}]"#,
        ),
        (
            r#"index(links_in("See https://example.com/a."), 1).url"#,
            r#""https://example.com/a""#,
        ),
        (
            r#"count_rows(links_in("http://example.com and https://example.org"))"#,
            "2",
        ),
        (r#"links_in("no address here")"#, "[]"),
        (r#"links_in(nothing)"#, "[]"),
    ]);
}
