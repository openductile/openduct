// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Values by name: `:email` in a statement's SQL, and `params: {email: '{{ value.email }}'}` beside it. Before the
//! step runs, each name becomes the database's own place for a value - `$1` (PostgreSQL), `?` (MySQL), `@p1` (SQL
//! Server) - so the values still go beside the SQL, never into it. Strings, quoted names and comments are left as
//! they are, and so is PostgreSQL's `::type`.

use super::Db;

/// Whether `name` may name a value: letters, digits and `_`, not starting with a digit.
pub(crate) fn is_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_alphabetic() || c == '_')
        && chars.all(|c| c.is_alphanumeric() || c == '_')
        && name.chars().count() <= 64
}

/// The SQL with each `:name` turned into a place of the database's own, and for each place the index in `names` of
/// the value it takes: PostgreSQL and SQL Server give a name used twice the same number, MySQL a `?` each time. A
/// name the SQL uses that `names` lacks, a name it never uses, and SQL with places of its own as well, are refused.
pub(crate) fn positional(sql: &str, db: Db, names: &[String]) -> Result<(String, Vec<usize>), String> {
    if super::check::places(sql, db)? > 0 {
        return Err(format!(
            "the SQL has places for values of its own ({}) as well as params by name: use :names only",
            super::check::placeholder(db)
        ));
    }
    let code: Vec<char> = super::check::code(sql, db, true)?.chars().collect();
    let chars: Vec<char> = sql.chars().collect();
    if code.len() != chars.len() {
        return Err("the SQL could not be read for its :names".to_owned());
    }
    let starts = |c: Option<&char>| c.is_some_and(|c| c.is_alphabetic() || *c == '_');
    let goes_on = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric() || *c == '_');
    let mut out = String::with_capacity(sql.len() + 8);
    let mut places = Vec::new();
    let mut numbered: Vec<usize> = Vec::new();
    let mut used = vec![false; names.len()];
    let mut i = 0;
    while let Some(c) = chars.get(i) {
        let before = i.checked_sub(1).and_then(|p| code.get(p));
        // A name: `:` then a letter, not part of `::type` nor of a word before it.
        if code.get(i) == Some(&':') && starts(code.get(i + 1)) && before != Some(&':') && !goes_on(before) {
            let end = (i + 1..=chars.len())
                .find(|&j| !goes_on(code.get(j)))
                .unwrap_or(chars.len());
            let name: String = chars.get(i + 1..end).unwrap_or_default().iter().collect();
            let k = names
                .iter()
                .position(|n| *n == name)
                .ok_or_else(|| format!(":{name} has no value: params has no {name}"))?;
            if let Some(u) = used.get_mut(k) {
                *u = true;
            }
            match db {
                Db::Mysql => {
                    places.push(k);
                    out.push('?');
                }
                Db::Postgres | Db::SqlServer => {
                    let n = match numbered.iter().position(|&x| x == k) {
                        Some(p) => p + 1,
                        None => {
                            numbered.push(k);
                            numbered.len()
                        }
                    };
                    out.push_str(&if db == Db::Postgres {
                        format!("${n}")
                    } else {
                        format!("@p{n}")
                    });
                }
            }
            i = end;
            continue;
        }
        out.push(*c);
        i += 1;
    }
    if let Some(k) = used.iter().position(|u| !u) {
        let name = names.get(k).map_or("", String::as_str);
        return Err(format!("params.{name} is not used: the SQL has no :{name}"));
    }
    if db != Db::Mysql {
        places = numbered;
    }
    Ok((out, places))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn names(n: &[&str]) -> Vec<String> {
        n.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn each_database_gets_its_own_places_and_a_name_used_twice_its_one_number() {
        let sql = "INSERT INTO t (a, b, c) VALUES (:bucket, :day::date, :bucket) ON CONFLICT DO NOTHING";
        let n = names(&["day", "bucket"]);
        assert_eq!(
            positional(sql, Db::Postgres, &n).unwrap(),
            (
                "INSERT INTO t (a, b, c) VALUES ($1, $2::date, $1) ON CONFLICT DO NOTHING".to_owned(),
                vec![1, 0]
            )
        );
        assert_eq!(
            positional(sql, Db::SqlServer, &n).unwrap().0,
            "INSERT INTO t (a, b, c) VALUES (@p1, @p2::date, @p1) ON CONFLICT DO NOTHING"
        );
        assert_eq!(
            positional(sql, Db::Mysql, &n).unwrap(),
            (
                "INSERT INTO t (a, b, c) VALUES (?, ?::date, ?) ON CONFLICT DO NOTHING".to_owned(),
                vec![1, 0, 1]
            )
        );
    }

    #[test]
    fn strings_quoted_names_comments_and_casts_are_left_as_they_are() {
        let sql =
            "SELECT ':no', \":nor\", x::text -- :nor\nFROM t /* :nor */ WHERE at > '10:30' AND id = :id";
        assert_eq!(
            positional(sql, Db::Postgres, &names(&["id"])).unwrap().0,
            "SELECT ':no', \":nor\", x::text -- :nor\nFROM t /* :nor */ WHERE at > '10:30' AND id = $1"
        );
        // A name runs to the first character that cannot be in one.
        assert_eq!(
            positional("WHERE a = :id_2)", Db::Postgres, &names(&["id_2"]))
                .unwrap()
                .0,
            "WHERE a = $1)"
        );
    }

    #[test]
    fn a_name_without_a_value_one_never_used_and_mixed_places_are_refused() {
        assert_eq!(
            positional("WHERE a = :emial", Db::Postgres, &names(&["email"])).unwrap_err(),
            ":emial has no value: params has no emial"
        );
        assert_eq!(
            positional("WHERE a = :email", Db::Postgres, &names(&["email", "day"])).unwrap_err(),
            "params.day is not used: the SQL has no :day"
        );
        assert!(
            positional("WHERE a = $1 AND b = :b", Db::Postgres, &names(&["b"]))
                .unwrap_err()
                .contains("use :names only")
        );
        assert!(positional("WHERE a = ? AND b = :b", Db::Mysql, &names(&["b"])).is_err());
    }

    #[test]
    fn names_are_letters_digits_and_underscores() {
        assert!(is_name("email") && is_name("_x") && is_name("day_2") && is_name("größe"));
        assert!(!is_name("2day") && !is_name("a-b") && !is_name("") && !is_name("a b"));
    }
}
