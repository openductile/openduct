// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Data steps that work on what a run already has: JSON Web Tokens signed, checked and read ([`jwt`]), Markdown
//! written as HTML and back ([`markdown`]), two lists of records compared, only the items not seen in an earlier
//! run passed on, and the rows of a list that what someone typed most likely means.

use std::time::Duration;

use crate::model::Tree;
use crate::template::Template;

pub mod compare;
pub mod email_check;
pub mod invoice_check;
pub mod jwt;
pub mod markdown;

pub use compare::{As, LastTime, Rule, Store, Within};

/// One of the data steps here.
#[derive(Debug, Clone)]
pub enum DataStep {
    Jwt(Box<JwtStep>),
    Markdown(MarkdownStep),
    Compare(Box<CompareStep>),
    OnlyNew(Box<OnlyNewStep>),
    Match(Box<MatchStep>),
    InvoiceCheck(Box<invoice_check::InvoiceCheckStep>),
    EmailCheck(Box<email_check::EmailCheckStep>),
    /// A cart priced by a business's own rules, and the quote kept ([`crate::pricing`]).
    Price(Box<crate::pricing::PriceStep>),
}

impl DataStep {
    /// What a run's record calls it.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Jwt(_) => "jwt",
            Self::Markdown(_) => "markdown",
            Self::Compare(_) => "compare",
            Self::OnlyNew(_) => "only_new",
            Self::Match(_) => "match",
            Self::InvoiceCheck(_) => "invoice_check",
            Self::EmailCheck(_) => "email_check",
            Self::Price(_) => "price",
        }
    }
}

/// A `jwt` step: a token signed with a credential's key, checked against it, or read.
#[derive(Debug, Clone)]
pub struct JwtStep {
    pub action: jwt::JwtAction,
    pub credential: Option<String>,
    pub algorithm: jwt::Algorithm,
    /// Sign: the claims, and fields added to the header (`kid`).
    pub claims: Option<Tree>,
    pub header: Option<Tree>,
    /// Sign: `exp` this long after now.
    pub expires_in: Option<Duration>,
    /// Verify and decode: the token (`Bearer ` before it is left out).
    pub token: Option<Template>,
    /// Verify: the `iss` and `aud` it must have, and how far clocks may differ.
    pub issuer: Option<Template>,
    pub audience: Option<Template>,
    pub leeway: Duration,
}

/// A `markdown` step: a text written as HTML, or HTML written as Markdown.
#[derive(Debug, Clone)]
pub struct MarkdownStep {
    /// `html` (Markdown to HTML) or `markdown` (HTML to Markdown).
    pub to_html: bool,
    pub text: Template,
    /// Markdown to HTML: what becomes of HTML inside the Markdown.
    pub raw_html: markdown::RawHtml,
}

/// A `compare` step: two lists of records matched on fields, and told apart - or one list, against what the step kept
/// of it on its last run.
#[derive(Debug, Clone)]
pub struct CompareStep {
    pub a: Template,
    /// None with `against: last_time`.
    pub b: Option<Template>,
    /// Each field of `a`'s records with the field of `b`'s it matches.
    pub on: Vec<(String, String)>,
    /// Only these fields compared; all but the matched ones when none are named.
    pub fields: Option<Vec<String>>,
    /// Fields never compared (a time of change).
    pub ignore: Vec<String>,
    /// Values compared as trimmed text, blank and missing alike.
    pub loosely: bool,
    /// How some fields, or paths into them, are compared: as sets, numbers within a share, colours, addresses.
    pub rules: Vec<(String, Rule)>,
    /// `against: last_time`: the list compared with what this step kept of it on its last run.
    pub last_time: Option<Box<LastTime>>,
}

/// What an `only_new` step passes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The items whose key no earlier run passed.
    New,
    /// The items whose key is a number higher than any an earlier run passed.
    Higher,
    /// The items whose key is a time later than any an earlier run passed.
    Later,
}

/// An `only_new` step: a list's items passed on only when an earlier run of the workflow did not pass them - their
/// keys remembered with the workflow's state, under the history's name.
#[derive(Debug, Clone)]
pub struct OnlyNewStep {
    pub items: Template,
    /// What tells one item from another (`{{ item.id }}`); the whole item when none is given.
    pub key: Option<Template>,
    pub keep: Keep,
    /// How many keys are remembered: the oldest are forgotten first.
    pub remember: usize,
    /// `keep: new` only: a key not offered for this long is forgotten, so its item passes again (a job ad listed
    /// again a month later). Each run that offers a key still remembered renews its time, so an item that stays in
    /// the list is not passed again while it stays. None: kept until `remember` newer keys push it out.
    pub forget_after: Option<Duration>,
    /// The name the keys are remembered under: the step's name unless said, so two steps can share one.
    pub history: String,
    /// Forget the history, and pass nothing.
    pub clear: bool,
}

/// A `match` step: what someone typed, matched to the rows of a list by the fields named - typos, missing accents
/// and other names for the same thing allowed for, with no model.
#[derive(Debug, Clone)]
pub struct MatchStep {
    /// What was typed.
    pub text: Template,
    /// The rows: a list of records.
    pub from: Template,
    /// The fields compared by how alike they are; one may hold a list (other names for the row).
    pub fields: Vec<String>,
    /// The fields that match only letter for letter, and then outright: a product code, a barcode.
    pub exact: Vec<String>,
    /// How many matches are given, the best first.
    pub limit: usize,
    /// The least a row scores to be a match, in millionths.
    pub least: u32,
    /// The best match is clear when it scores at least `.0` and is `.1` ahead of the second, in millionths.
    pub clear: (u32, u32),
}
