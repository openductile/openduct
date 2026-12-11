// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Tables shaped by their columns - added, renamed, kept, dropped, read by a name worked out as the formula runs -
//! and numbers nobody chose. A table is a list of records; a row that is not a record is left as it is. See
//! [`super::helpers`] for the rules these share.

use openduct_value::{Record, Value};
use rust_decimal::Decimal;
use rust_decimal::prelude::ToPrimitive;

use super::helpers::{ANY, Helper, arg, h, joinable, list_of, needs_number, text_of};

pub(super) const TABLES: &[Helper] = &[
    h("renamecolumns", "fx_renamecolumns", 3, ANY, rename_columns),
    h("showcolumns", "fx_showcolumns", 2, ANY, |a| chosen(a, true)),
    h("dropcolumns", "fx_dropcolumns", 2, ANY, |a| chosen(a, false)),
    h("column", "fx_column", 2, 2, column),
    h("columnnames", "fx_columnnames", 1, 1, column_names),
    h("canonicaljson", "fx_canonicaljson", 1, 1, canonical_json),
    h("rand", "fx_rand", 0, 0, |_| rand()),
    h("randbetween", "fx_randbetween", 2, 2, rand_between),
];

/// A record as a formula writes one, `{ sku: "MUG-11", qty: 2 }`: a name, then its value, as often as there are
/// fields - in the order written. A name written twice keeps its first place and its last value.
pub(super) fn record(args: &[Value]) -> Result<Value, String> {
    let (pairs, _) = args.as_chunks::<2>();
    let mut out = Record::with_capacity(pairs.len());
    for [name, value] in pairs {
        out.insert(joinable(name), value.clone());
    }
    Ok(Value::record(out))
}

/// The rows of a table, to go through: a list is one; nothing else is.
pub(super) fn rows(args: &[Value]) -> Result<Value, String> {
    match arg(args, 0) {
        Value::List(_) => Ok(arg(args, 0).clone()),
        other => Err(format!("{} is not a table", other.describe())),
    }
}

/// A row with one more column: put last, or in the place of the column of that name.
pub(super) fn with_column(args: &[Value]) -> Result<Value, String> {
    let Value::Record(fields) = arg(args, 0) else {
        return Ok(arg(args, 0).clone());
    };
    let name = column_name(arg(args, 1))?;
    let mut out = (**fields).clone();
    out.insert(name, arg(args, 2).clone());
    Ok(Value::record(out))
}

fn column_name(value: &Value) -> Result<String, String> {
    match value {
        Value::Text(name) if !name.is_empty() => Ok(name.to_string()),
        Value::Number(_) | Value::BigNumber(_) => Ok(value.to_text()),
        other => Err(format!("{} is not a column's name", other.describe())),
    }
}

/// The column names given from the second value on, one by one or in lists.
fn names_given(args: &[Value]) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for given in args.iter().skip(1) {
        match given {
            Value::List(several) => {
                for one in several.iter() {
                    names.push(column_name(one)?);
                }
            }
            one => names.push(column_name(one)?),
        }
    }
    Ok(names)
}

/// A table with each of its rows made anew; no table (a blank) stays blank.
fn reshaped(table: &Value, shape: impl Fn(&Record) -> Record) -> Result<Value, String> {
    match table {
        Value::Null => Ok(Value::Null),
        Value::List(rows) => list_of(
            rows.iter()
                .map(|row| match row {
                    Value::Record(fields) => Value::record(shape(fields)),
                    other => other.clone(),
                })
                .collect(),
        ),
        other => Err(format!("{} is not a table", other.describe())),
    }
}

/// `RenameColumns(rows, "old", "new", ...)`: the column keeps its place and its value.
fn rename_columns(args: &[Value]) -> Result<Value, String> {
    let names = names_given(args)?;
    let (pairs, odd) = names.as_chunks::<2>();
    if !odd.is_empty() {
        return Err("RenameColumns takes a column's name and its new name, as often as needed".to_owned());
    }
    reshaped(arg(args, 0), |fields| {
        let mut out = Record::with_capacity(fields.len());
        for (name, value) in fields.iter() {
            let to = pairs
                .iter()
                .find(|[old, _]| old == name)
                .map_or(name, |[_, new]| new);
            out.insert(to.clone(), value.clone());
        }
        out
    })
}

/// `ShowColumns(rows, "name", ...)`: only those columns, in the order named. `DropColumns`: every column but those.
fn chosen(args: &[Value], keep: bool) -> Result<Value, String> {
    let names = names_given(args)?;
    reshaped(arg(args, 0), |fields| {
        if keep {
            names
                .iter()
                .filter_map(|name| fields.get(name).map(|v| (name.clone(), v.clone())))
                .collect()
        } else {
            fields
                .iter()
                .filter(|(name, _)| !names.contains(name))
                .map(|(name, v)| (name.clone(), v.clone()))
                .collect()
        }
    })
}

/// `Column(record, name)`: the field of that name, the name worked out as the formula runs; blank when the record
/// has none, or it is no record.
fn column(args: &[Value]) -> Result<Value, String> {
    Ok(match (arg(args, 0), arg(args, 1)) {
        (_, Value::Null) => Value::Null,
        (Value::Record(fields), name) => fields.get(&joinable(name)).cloned().unwrap_or(Value::Null),
        _ => Value::Null,
    })
}

/// `ColumnNames(record)`: its fields' names, in their order. Of a table, its first row's.
fn column_names(args: &[Value]) -> Result<Value, String> {
    let names = |fields: &Record| Value::list(fields.keys().map(|k| Value::text(k.as_str())).collect());
    Ok(match arg(args, 0) {
        Value::Record(fields) => names(fields),
        Value::List(rows) => match rows.first() {
            Some(Value::Record(fields)) => names(fields),
            _ => Value::list(Vec::new()),
        },
        _ => Value::Null,
    })
}

/// A value with the fields of every record in it in the order of their names, by their characters' numbers.
fn sorted(value: &Value) -> Value {
    match value {
        Value::List(items) => Value::list(items.iter().map(sorted).collect()),
        Value::Record(fields) => {
            let mut all: Vec<(&String, &Value)> = fields.iter().collect();
            all.sort_by(|a, b| a.0.cmp(b.0));
            Value::record(all.into_iter().map(|(k, v)| (k.clone(), sorted(v))).collect())
        }
        other => other.clone(),
    }
}

/// `CanonicalJSON(value)`: the value as JSON text that is the same whatever order its fields arrived in - the
/// names of every record in order, no spaces, a number written without the zeros that say nothing (`1.50` is
/// `1.5`), a time as ISO 8601 in UTC. What to make a duplicate-check key or a digest of. A list keeps its order:
/// that is part of what it says.
fn canonical_json(args: &[Value]) -> Result<Value, String> {
    text_of(sorted(arg(args, 0)).to_json())
}

/// 64 bits nobody chose, from the operating system.
fn chance() -> Result<u64, String> {
    let mut bytes = [0_u8; 8];
    getrandom::fill(&mut bytes).map_err(|e| format!("no random number could be made: {e}"))?;
    Ok(u64::from_be_bytes(bytes))
}

/// `Rand()`: a number from 0 up to, never reaching, 1.
fn rand() -> Result<Value, String> {
    // 53 bits: as many as such a number holds truly.
    let (bits, of) = (Decimal::from(chance()? >> 11), Decimal::from(1_u64 << 53));
    Ok(bits.checked_div(of).map_or(Value::Null, Value::number))
}

/// `RandBetween(low, high)`: a whole number from `low` to `high`, both included.
fn rand_between(args: &[Value]) -> Result<Value, String> {
    if arg(args, 0).is_null() || arg(args, 1).is_null() {
        return Ok(Value::Null);
    }
    let whole = |value: &Value| -> Result<i64, String> {
        let number = needs_number(value)?;
        number
            .trunc()
            .to_i64()
            .ok_or_else(|| format!("{number} is too large a number to choose between"))
    };
    let (low, high) = (whole(arg(args, 0))?, whole(arg(args, 1))?);
    if high < low {
        return Err(format!("{high} is below {low}"));
    }
    // How many numbers there are to choose from, and one of them: each as likely as the next.
    let span = (i128::from(high) - i128::from(low)).unsigned_abs() + 1;
    let step = (u128::from(chance()?) * span) >> 64;
    let chosen = i128::from(low) + i128::try_from(step).unwrap_or(0);
    Ok(Value::number(Decimal::from(
        i64::try_from(chosen).unwrap_or(high).min(high),
    )))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn json(text: &str) -> Value {
        Value::parse_json(text).unwrap()
    }

    fn t(text: &str) -> Value {
        Value::text(text)
    }

    #[test]
    fn a_record_is_written_in_the_order_given() {
        assert_eq!(
            record(&[t("b"), json("1"), t("a"), json("2"), t("b"), json("3")])
                .unwrap()
                .to_json(),
            r#"{"b":3,"a":2}"#
        );
        assert_eq!(record(&[]).unwrap().to_json(), "{}");
        // A name with nothing after it is left out; other alphabets are names like any.
        assert_eq!(
            record(&[t("ünï"), t("é"), t("odd")]).unwrap().to_json(),
            r#"{"ünï":"é"}"#
        );
    }

    #[test]
    fn columns_are_renamed_kept_and_dropped() {
        let rows = json(r#"[{"sku": "MUG", "qty": 2, "price": 14.5}, "loose", {"qty": 1}, null]"#);
        assert_eq!(
            rename_columns(&[rows.clone(), t("qty"), t("quantity"), t("none"), t("x")])
                .unwrap()
                .to_json(),
            r#"[{"sku":"MUG","quantity":2,"price":14.5},"loose",{"quantity":1},null]"#
        );
        // Names one by one or in a list; the order named is the order kept; a column a row has not is not made.
        assert_eq!(
            chosen(&[rows.clone(), json(r#"["price", "sku"]"#), t("gone")], true)
                .unwrap()
                .to_json(),
            r#"[{"price":14.5,"sku":"MUG"},"loose",{},null]"#
        );
        assert_eq!(
            chosen(&[rows.clone(), t("qty"), t("gone")], false)
                .unwrap()
                .to_json(),
            r#"[{"sku":"MUG","price":14.5},"loose",{},null]"#
        );
        // Two columns renamed to one name: the first's place, the last's value.
        assert_eq!(
            rename_columns(&[json(r#"[{"a": 1, "b": 2, "c": 3}]"#), t("a"), t("c")])
                .unwrap()
                .to_json(),
            r#"[{"c":3,"b":2}]"#
        );
    }

    #[test]
    fn no_table_is_blank_and_what_is_not_one_is_refused() {
        assert!(rename_columns(&[Value::Null, t("a"), t("b")]).unwrap().is_null());
        assert!(chosen(&[Value::Null, t("a")], true).unwrap().is_null());
        assert_eq!(chosen(&[json("[]"), t("a")], false).unwrap().to_json(), "[]");
        assert!(
            chosen(&[t("text"), t("a")], true)
                .unwrap_err()
                .contains("is not a table")
        );
        assert!(
            rows(&[json(r#"{"a": 1}"#)])
                .unwrap_err()
                .contains("is not a table")
        );
        assert!(
            rename_columns(&[json("[]"), t("a")])
                .unwrap_err()
                .contains("its new name")
        );
        assert!(
            chosen(&[json("[]"), Value::Null], true)
                .unwrap_err()
                .contains("not a column's name")
        );
        assert!(
            with_column(&[json(r#"{"a": 1}"#), t(""), t("x")])
                .unwrap_err()
                .contains("not a column's name")
        );
    }

    #[test]
    fn a_column_is_added_last_or_in_its_own_place() {
        let row = json(r#"{"b": 1, "a": 2}"#);
        assert_eq!(
            with_column(&[row.clone(), t("ünï"), t("é")]).unwrap().to_json(),
            r#"{"b":1,"a":2,"ünï":"é"}"#
        );
        assert_eq!(
            with_column(&[row, t("b"), Value::Null]).unwrap().to_json(),
            r#"{"b":null,"a":2}"#
        );
        assert_eq!(
            with_column(&[t("loose"), t("b"), t("x")]).unwrap().to_json(),
            r#""loose""#
        );
    }

    #[test]
    fn a_column_is_read_by_a_name_worked_out() {
        let row = json(r#"{"2026": 560000, "2025": 480000, "note": null}"#);
        assert_eq!(column(&[row.clone(), t("2026")]).unwrap().to_json(), "560000");
        assert_eq!(column(&[row.clone(), json("2025")]).unwrap().to_json(), "480000");
        for (of, name) in [
            (row.clone(), t("none")),
            (row.clone(), t("note")),
            (row.clone(), Value::Null),
            (t("id"), t("id")),
            (Value::Null, t("id")),
            (json("[1]"), json("0")),
        ] {
            assert!(column(&[of, name]).unwrap().is_null());
        }
        assert_eq!(
            column_names(&[row]).unwrap().to_json(),
            r#"["2026","2025","note"]"#
        );
        assert_eq!(
            column_names(&[json(r#"[{"b": 1, "a": 2}, {"c": 3}]"#)])
                .unwrap()
                .to_json(),
            r#"["b","a"]"#
        );
        assert_eq!(column_names(&[json("[]")]).unwrap().to_json(), "[]");
        assert_eq!(column_names(&[json("[1, 2]")]).unwrap().to_json(), "[]");
        assert!(column_names(&[t("text")]).unwrap().is_null());
        assert!(column_names(&[Value::Null]).unwrap().is_null());
    }

    #[test]
    fn a_canonical_text_is_the_same_whatever_order_the_fields_came_in() {
        let one = json(r#"{"b": [{"z": 1.50, "a": null}, 2], "a": {"é": "x", "Z": true, "10": 1, "9": 2}}"#);
        let other =
            json(r#"{"a": {"9": 2, "Z": true, "é": "x", "10": 1}, "b": [{"a": null, "z": 1.5}, 2.0]}"#);
        let text = r#"{"a":{"10":1,"9":2,"Z":true,"é":"x"},"b":[{"a":null,"z":1.5},2]}"#;
        assert_eq!(
            canonical_json(&[one]).unwrap().to_json(),
            Value::text(text).to_json()
        );
        assert_eq!(canonical_json(&[other]).unwrap().to_text(), text);
        // A list's order is kept; what is not a record or a list is written as JSON writes it.
        assert_eq!(canonical_json(&[json("[3, 1, 2]")]).unwrap().to_text(), "[3,1,2]");
        assert_eq!(
            canonical_json(&[t("a \"b\"\n")]).unwrap().to_text(),
            r#""a \"b\"\n""#
        );
        assert_eq!(canonical_json(&[Value::Null]).unwrap().to_text(), "null");
        assert_eq!(canonical_json(&[json("{}")]).unwrap().to_text(), "{}");
        assert_eq!(canonical_json(&[json("1e3")]).unwrap().to_text(), "1000");
        assert_eq!(
            canonical_json(&[json("123456789012345678901234567890123")])
                .unwrap()
                .to_text(),
            "123456789012345678901234567890123"
        );
        let at = Value::Time(openduct_value::parse_iso_time("2026-09-14T17:42:10+02:00").unwrap());
        assert_eq!(
            canonical_json(&[at]).unwrap().to_text(),
            r#""2026-09-14T15:42:10Z""#
        );
    }

    #[test]
    fn numbers_nobody_chose_stay_in_their_range() {
        let n = |v: &Value| needs_number(v).unwrap();
        let mut seen = std::collections::BTreeSet::new();
        for _ in 0..500 {
            let r = n(&rand().unwrap());
            assert!(r >= Decimal::ZERO && r < Decimal::ONE, "{r}");
            let b = n(&rand_between(&[json("-2"), json("3")]).unwrap());
            assert!(
                b >= Decimal::from(-2) && b <= Decimal::from(3) && b.fract().is_zero(),
                "{b}"
            );
            seen.insert(b);
        }
        assert_eq!(seen.len(), 6, "every number from -2 to 3 turns up in 500 tries");
        assert_eq!(rand_between(&[json("7"), json("7")]).unwrap().to_json(), "7");
        assert_eq!(rand_between(&[t("7.9"), json("7.2")]).unwrap().to_json(), "7");
        // The widest range there is, and its ends.
        let wide = [json("-9223372036854775808"), json("9223372036854775807")];
        for _ in 0..50 {
            assert!(n(&rand_between(&wide).unwrap()).fract().is_zero());
        }
        assert!(rand_between(&[Value::Null, json("3")]).unwrap().is_null());
        assert!(rand_between(&[json("3"), Value::Null]).unwrap().is_null());
        assert_eq!(rand_between(&[json("3"), json("1")]).unwrap_err(), "1 is below 3");
        assert!(
            rand_between(&[t("x"), json("1")])
                .unwrap_err()
                .contains("is not a number")
        );
        assert!(
            rand_between(&[json("1"), json("99999999999999999999999")])
                .unwrap_err()
                .contains("too large")
        );
    }
}
