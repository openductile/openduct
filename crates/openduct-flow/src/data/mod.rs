// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Data steps that work on what a run already has: JSON Web Tokens signed, checked and read ([`jwt`]), Markdown
//! written as HTML and back ([`markdown`]), two lists of records compared, and only the items not seen in an earlier
//! run passed on.

use std::time::Duration;

use crate::model::Tree;
use crate::template::Template;

pub mod jwt;
pub mod markdown;

/// One of the data steps here.
#[derive(Debug, Clone)]
pub enum DataStep {
    Jwt(Box<JwtStep>),
    Markdown(MarkdownStep),
    Compare(Box<CompareStep>),
    OnlyNew(Box<OnlyNewStep>),
}

impl DataStep {
    /// What a run's record calls it.
    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Jwt(_) => "jwt",
            Self::Markdown(_) => "markdown",
            Self::Compare(_) => "compare",
            Self::OnlyNew(_) => "only_new",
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

/// A `compare` step: two lists of records matched on fields, and told apart.
#[derive(Debug, Clone)]
pub struct CompareStep {
    pub a: Template,
    pub b: Template,
    /// Each field of `a`'s records with the field of `b`'s it matches.
    pub on: Vec<(String, String)>,
    /// Only these fields compared; all but the matched ones when none are named.
    pub fields: Option<Vec<String>>,
    /// Fields never compared (a time of change).
    pub ignore: Vec<String>,
    /// Values compared as trimmed text, blank and missing alike.
    pub loosely: bool,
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
    /// The name the keys are remembered under: the step's name unless said, so two steps can share one.
    pub history: String,
    /// Forget the history, and pass nothing.
    pub clear: bool,
}
