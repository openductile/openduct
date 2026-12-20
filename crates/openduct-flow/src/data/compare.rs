// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A `compare` step's settings beyond its lists: how a field is compared (`rules`), and - given `against: last_time`
//! instead of a second list - how the list is kept between runs, so each run is told what is new, what changed field
//! by field, what is gone and what could not be read.

use rust_decimal::Decimal;

use crate::template::Template;

/// How one field, or a path into one (`address.city`), is compared.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub kind: As,
    /// How far apart two values may be and still be alike: a number's, as an amount or a share of the earlier
    /// value; a colour's, as a distance.
    pub within: Option<Within>,
    /// Text: whether capitals count (they do unless `case: false`).
    pub case: bool,
}

/// What a field's values are compared as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum As {
    /// Trimmed text.
    Text,
    /// Exact decimals: `12.5` and `"12.50"` are alike.
    Number,
    /// A list whose order does not matter.
    Set,
    /// A list whose order does.
    List,
    /// An address, with what only tracks a visit or busts a cache left out.
    Url,
    /// A colour: hex, `rgb()` or a name.
    Colour,
    /// Deeply, lists too: a change names its path (`tags[2]`).
    Json,
}

impl As {
    pub const NAMES: &'static str = "text, number, set, list, url, colour or json";

    pub fn of(name: &str) -> Option<Self> {
        Some(match name {
            "text" => Self::Text,
            "number" => Self::Number,
            "set" => Self::Set,
            "list" => Self::List,
            "url" => Self::Url,
            "colour" | "color" => Self::Colour,
            "json" => Self::Json,
            _ => return None,
        })
    }
}

/// How far apart two values may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Within {
    /// An amount (a number), or a distance (a colour).
    Amount(Decimal),
    /// A share of the earlier value: `0.01` for `1%`.
    Share(Decimal),
}

/// Where a `compare` step against last time keeps the list between runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Store {
    /// With the workflow's state, under the step's name.
    State,
    /// In the data table of that name: a row for each item, its key and what is kept of it.
    Table(String),
}

/// A `compare` step's `against: last_time`.
#[derive(Debug, Clone)]
pub struct LastTime {
    /// The step's name: what the list is kept under, in the workflow's state.
    pub name: String,
    pub store: Store,
    /// How many earlier versions of each item are kept, as what changed and when; the oldest go first.
    pub history: usize,
    /// How many runs in a row an item must be missing from before it is gone.
    pub gone_after: u32,
    /// A formula over `item`: true, or a text saying why, for an item that could not be read. Its kept copy stays.
    pub failed: Option<Template>,
    /// The first run's items reported as new, instead of kept quietly as what the next run compares with.
    pub report_first: bool,
}

impl LastTime {
    /// How many versions of each item are kept unless said.
    pub const HISTORY: usize = 10;
    /// The most versions of each item kept.
    pub const MOST_HISTORY: usize = 100;
    /// The most runs an item may be missing from before it is gone.
    pub const MOST_GONE_AFTER: u32 = 1_000;
}
