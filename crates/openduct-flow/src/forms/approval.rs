// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An approval's answers: approve or reject - or its own `choices`, each saying whether it takes a comment, the first
//! the one that approves - who alone may answer it, and what it is `about` (a file's sha256, a version), shown small
//! and kept with the answer so a later step can check it is what was approved.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::{MAX_LABEL, short, text};

/// The most choices an approval offers.
pub const MAX_CHOICES: usize = 5;
/// The longest `about`, once worked out.
pub const MAX_ABOUT: usize = 200;

/// An approval's answers, whether it asks for a comment, who alone may answer it, and what it is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Approval {
    pub approve: String,
    pub reject: String,
    pub comment: bool,
    /// Who alone may answer it, in lower case: the e-mail addresses of the studio's people, signed in - or, for a
    /// press in the chat, a messenger's ids (`telegram:12345`) and `requester` (the person whose message started the
    /// run). None: anyone with its page, or in its chat, may. Never shown on the page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub approvers: Vec<String>,
    /// Its own answers instead of approve and reject, a button each: the first approves (`approved` is true for it
    /// alone), and `decision` is the name of the one chosen.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    /// What it is about, worked out from the run: shown small with the question, and kept with the answer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub about: String,
}

/// One of an approval's own answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub name: String,
    pub comment: Comment,
}

/// Whether an answer takes a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comment {
    No,
    May,
    Must,
}

/// One answer an approval offers, as its button: what it sends, its words, and how it looks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    /// What the page's button sends as `_decision`: `approve`, `reject`, or a choice's place (`1`, `2`, ...).
    pub value: String,
    pub label: String,
    /// `primary`, `danger`, or nothing (a choice between the first and the last).
    pub style: &'static str,
}

/// The answer a person chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    pub approved: bool,
    pub decision: String,
    pub comment: Comment,
}

impl Approval {
    /// Plain approve and reject, as an approval that says nothing else has.
    pub fn plain(approve: &str, reject: &str, comment: bool) -> Self {
        Self {
            approve: approve.to_owned(),
            reject: reject.to_owned(),
            comment,
            approvers: Vec::new(),
            choices: Vec::new(),
            about: String::new(),
        }
    }

    /// Whether the person signed in as `email` may answer it.
    pub fn may_answer(&self, email: Option<&str>) -> bool {
        self.approvers.is_empty()
            || email.is_some_and(|e| self.approvers.iter().any(|a| a.eq_ignore_ascii_case(e.trim())))
    }

    /// The answers it offers, a button each: approve and reject, or its choices in order.
    pub fn offered(&self) -> Vec<Offered> {
        if self.choices.is_empty() {
            return vec![
                Offered {
                    value: "approve".to_owned(),
                    label: self.approve.clone(),
                    style: "primary",
                },
                Offered {
                    value: "reject".to_owned(),
                    label: self.reject.clone(),
                    style: "danger",
                },
            ];
        }
        let last = self.choices.len().saturating_sub(1);
        self.choices
            .iter()
            .enumerate()
            .map(|(i, c)| Offered {
                value: (i + 1).to_string(),
                label: c.name.clone(),
                style: match i {
                    0 => "primary",
                    i if i == last => "danger",
                    _ => "",
                },
            })
            .collect()
    }

    /// The answer a button's `value` sends, when it is one of those it offers.
    pub fn chosen(&self, value: &str) -> Option<Chosen> {
        let plain = if self.comment { Comment::May } else { Comment::No };
        if self.choices.is_empty() {
            return match value {
                "approve" => Some(Chosen {
                    approved: true,
                    decision: "approved".to_owned(),
                    comment: plain,
                }),
                "reject" => Some(Chosen {
                    approved: false,
                    decision: "rejected".to_owned(),
                    comment: plain,
                }),
                _ => None,
            };
        }
        let at: usize = value.parse().ok()?;
        let choice = self.choices.get(at.checked_sub(1)?)?;
        Some(Chosen {
            approved: at == 1,
            decision: choice.name.clone(),
            comment: choice.comment,
        })
    }

    /// Whether its page asks for a comment: for one of its answers at least.
    pub fn asks_comment(&self) -> bool {
        if self.choices.is_empty() {
            self.comment
        } else {
            self.choices.iter().any(|c| c.comment != Comment::No)
        }
    }

    /// What its page and its message say to choose among, as `A, B or C`.
    pub fn choose_among(&self) -> String {
        let labels: Vec<String> = self.offered().into_iter().map(|o| o.label).collect();
        match labels.split_last() {
            Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
            Some((last, _)) => last.clone(),
            None => String::new(),
        }
    }
}

/// Reads an approval's own settings - its buttons' words, its comment, its choices - from a step's.
pub(super) fn read(s: &Map<String, Json>, at: &str) -> Result<Approval, String> {
    let label = |name: &str, otherwise: &str| -> Result<String, String> {
        text(s.get(name)).map_or_else(
            || Ok(otherwise.to_owned()),
            |t| short(t, &format!("{at}.{name}"), MAX_LABEL),
        )
    };
    let comment = match s.get("comment") {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(_) => return Err(format!("{at}.comment: true to ask for a comment")),
    };
    let mut approval = Approval::plain(
        &label("approve", "Approve")?,
        &label("reject", "Reject")?,
        comment,
    );
    let Some(given) = s.get("choices").filter(|c| !c.is_null()) else {
        return Ok(approval);
    };
    if s.contains_key("approve") || s.contains_key("reject") {
        return Err(format!(
            "{at}.choices: its own answers instead of approve and reject - name the first (the one that approves) \
             among them"
        ));
    }
    let shape = || {
        format!(
            "{at}.choices: 2 to {MAX_CHOICES} answers, the first the one that approves - each a name, or \
             {{name, comment: true, false or required}}"
        )
    };
    let items = given
        .as_array()
        .filter(|l| (2..=MAX_CHOICES).contains(&l.len()))
        .ok_or_else(shape)?;
    let otherwise = if comment { Comment::May } else { Comment::No };
    for (i, item) in items.iter().enumerate() {
        let here = format!("{at}.choices[{i}]");
        let (name, rule) = match item {
            Json::String(n) => (n.as_str(), otherwise),
            Json::Object(o) => {
                if let Some(k) = o.keys().find(|k| !["name", "comment"].contains(&k.as_str())) {
                    return Err(format!("{here}.{k}: not a setting of a choice (name, comment)"));
                }
                let name =
                    text(o.get("name")).ok_or_else(|| format!("{here}.name: its words on the button"))?;
                let rule = match o.get("comment") {
                    None | Some(Json::Null) => otherwise,
                    Some(Json::Bool(true)) => Comment::May,
                    Some(Json::Bool(false)) => Comment::No,
                    Some(Json::String(r)) if r == "required" => Comment::Must,
                    Some(_) => return Err(format!("{here}.comment: true, false or required")),
                };
                (name, rule)
            }
            _ => return Err(shape()),
        };
        let name = short(name.trim(), &format!("{here}.name"), MAX_LABEL)?;
        if name.is_empty() {
            return Err(format!("{here}.name: its words on the button"));
        }
        if approval
            .choices
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case(&name))
        {
            return Err(format!("{here}.name: {name} is named twice"));
        }
        approval.choices.push(Choice { name, comment: rule });
    }
    Ok(approval)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use serde_json::json;

    use super::*;

    fn read_json(settings: Json) -> Result<Approval, String> {
        read(settings.as_object().unwrap(), "steps.ok")
    }

    #[test]
    fn its_own_choices_each_say_whether_they_take_a_comment_and_the_first_approves() {
        let a = read_json(json!({
            "choices": ["Post it", { "name": "Change", "comment": "required" }, { "name": "Drop", "comment": false }],
            "comment": true,
        }))
        .unwrap();
        let offered: Vec<(String, &str)> = a.offered().into_iter().map(|o| (o.value, o.style)).collect();
        assert_eq!(
            offered,
            [
                ("1".to_owned(), "primary"),
                ("2".to_owned(), ""),
                ("3".to_owned(), "danger")
            ]
        );
        assert_eq!(
            a.chosen("1"),
            Some(Chosen {
                approved: true,
                decision: "Post it".to_owned(),
                comment: Comment::May
            })
        );
        assert_eq!(
            a.chosen("2").map(|c| (c.approved, c.comment)),
            Some((false, Comment::Must))
        );
        assert_eq!(a.chosen("3").map(|c| c.comment), Some(Comment::No));
        assert!(a.chosen("4").is_none() && a.chosen("approve").is_none() && a.chosen("0").is_none());
        assert!(a.asks_comment());
        assert_eq!(a.choose_among(), "Post it, Change or Drop");

        // Plain approve and reject, as before.
        let plain = read_json(json!({ "approve": "Send" })).unwrap();
        assert_eq!(
            plain.chosen("approve").map(|c| c.decision),
            Some("approved".to_owned())
        );
        assert_eq!(plain.chosen("reject").map(|c| c.comment), Some(Comment::No));
        assert!(plain.chosen("1").is_none() && !plain.asks_comment());
        assert_eq!(plain.choose_among(), "Send or Reject");
    }

    #[test]
    fn choices_that_cannot_be_are_refused_saying_why() {
        let says = |settings: Json, what: &str| {
            let e = read_json(settings).unwrap_err();
            assert!(e.contains(what), "{e}");
        };
        says(json!({ "choices": ["Only"] }), "2 to 5 answers");
        says(
            json!({ "choices": ["A", "B", "C", "D", "E", "F"] }),
            "2 to 5 answers",
        );
        says(
            json!({ "choices": ["Yes", "yes"] }),
            "choices[1].name: yes is named twice",
        );
        says(
            json!({ "choices": ["Yes", { "name": "No", "comment": "maybe" }] }),
            "true, false or required",
        );
        says(
            json!({ "choices": ["Yes", "No"], "approve": "Go" }),
            "instead of approve and reject",
        );
        says(
            json!({ "choices": ["Yes", { "label": "No" }] }),
            "not a setting of a choice",
        );
    }
}
