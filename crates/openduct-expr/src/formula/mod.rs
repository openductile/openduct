// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Formulas: the language a person writes between `{{` and `}}` - `{{ If(total > 500, "big", "small") }}`. One reader ([`read`]) turns the text into a tree, the same for every engine
//! that runs formulas, so no two can read one differently.

mod both;
pub mod braces;
mod crypto;
/// Authenticator codes (RFC 6238), as `Totp` makes them: for the studio's two-factor sign-in.
pub use crypto::{authenticator_code, base32};
pub mod from_cel;
pub(crate) mod helpers;
mod layout;
mod more;
pub mod read;
mod shared;
mod tables;
pub mod to_cel;
mod xml;

pub use helpers::{joinable as as_text, names as function_names};

use std::fmt;

/// A formula that cannot be read: a misspelled function, a missing bracket, a rule where none is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompileError {
    pub message: String,
    /// The character the problem is at, counting from 0.
    pub position: usize,
    pub source: String,
}

impl CompileError {
    pub fn at(source: &str, byte: usize, message: impl Into<String>) -> Self {
        let position = source
            .get(..byte.min(source.len()))
            .map_or(0, |s| s.chars().count());
        Self {
            message: message.into(),
            position,
            source: source.to_owned(),
        }
    }
}

impl fmt::Display for CompileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "{}", self.message)?;
        // The line holding the problem, and a caret under it.
        let mut seen = 0usize;
        for line in self.source.split('\n') {
            let length = line.chars().count();
            if self.position <= seen + length {
                writeln!(f, "  {line}")?;
                return write!(f, "  {}^", " ".repeat(self.position - seen));
            }
            seen += length + 1;
        }
        Ok(())
    }
}

impl std::error::Error for CompileError {}
