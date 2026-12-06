// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A workspace's variables: named values its workflows read as `vars` (`{{ vars.region }}`, `{{ vars.support_email
//! }}`), set by its editors and the same for every workflow of it - so a value that changes is changed once. Each is
//! text. They are not secrets: a test run reads them as a live run does, and a key or a password is a credential's.

use std::collections::BTreeMap;

use openduct_expr::Value;

/// A workspace's variables by name, as they are read.
pub type Values<'a> =
    std::pin::Pin<Box<dyn Future<Output = Result<BTreeMap<String, String>, String>> + Send + 'a>>;

/// The most variables a workspace has.
pub const MOST: usize = 200;
/// The longest name.
pub const MOST_NAME: usize = 64;
/// The longest value, in bytes.
pub const MOST_VALUE: usize = 4 * 1024;
/// The most all of a workspace's values hold together, in bytes.
pub const MOST_TOTAL: usize = 64 * 1024;

/// What is wrong with a variable's name, if anything: a letter or `_` first, then letters, digits and `_` - so a
/// formula reads it as `vars.name`.
#[must_use]
pub fn name_problem(name: &str) -> Option<String> {
    let fine = name.len() <= MOST_NAME
        && name
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    (!fine).then(|| {
        format!("{name:?}: a name of 1 to {MOST_NAME} letters, digits and '_', starting with a letter or '_'")
    })
}

/// What is wrong with a workspace's variables, if anything: each name, each value and how many and how much.
///
/// # Errors
/// Why the variables cannot be kept.
pub fn check(values: &BTreeMap<String, String>) -> Result<(), String> {
    if values.len() > MOST {
        return Err(format!("at most {MOST} variables"));
    }
    let mut total = 0;
    for (name, value) in values {
        if let Some(why) = name_problem(name) {
            return Err(why);
        }
        if value.len() > MOST_VALUE {
            return Err(format!("{name}: a value of at most {} KiB", MOST_VALUE / 1024));
        }
        if value.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\t')) {
            return Err(format!("{name}: a value without control characters"));
        }
        total += name.len() + value.len();
    }
    if total > MOST_TOTAL {
        return Err(format!("variables of at most {} KiB together", MOST_TOTAL / 1024));
    }
    Ok(())
}

/// The variables `from` holds, as a run reads them: a record of texts. Nothing when there is nothing to read them
/// from.
pub(crate) async fn of(from: Option<&dyn crate::Variables>) -> Result<Value, String> {
    let Some(from) = from else {
        return Ok(Value::Null);
    };
    let values = from.values().await?;
    Ok(Value::record(
        values
            .into_iter()
            .take(MOST)
            .map(|(k, v)| (k, Value::text(v)))
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn names_are_what_a_formula_reads_and_values_are_bounded() {
        assert!(check(&set(&[("region", "eu-west"), ("_team", "ops"), ("Rate2", "0.2")])).is_ok());
        for bad in ["", "2fast", "a-b", "a b", "région", &"x".repeat(65)] {
            assert!(name_problem(bad).is_some(), "{bad}");
        }
        assert!(
            check(&set(&[("a", &"v".repeat(MOST_VALUE + 1))]))
                .unwrap_err()
                .contains("4 KiB")
        );
        assert!(
            check(&set(&[("a", "line\u{7}")]))
                .unwrap_err()
                .contains("control")
        );
        assert!(check(&set(&[("a", "two\nlines\tand a tab")])).is_ok());
        let many: BTreeMap<String, String> = (0..=MOST).map(|i| (format!("v{i}"), String::new())).collect();
        assert!(check(&many).unwrap_err().contains("at most 200"));
        let big: BTreeMap<String, String> = (0..20).map(|i| (format!("v{i}"), "x".repeat(4000))).collect();
        assert!(check(&big).unwrap_err().contains("64 KiB together"));
    }
}
