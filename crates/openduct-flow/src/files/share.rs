// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Share a file by link (`share_file`): a run's file given a public address for a while, for a service that takes a
//! file only as a URL. The studio serves it itself when its admin turned links on ([`Links`]); with `via`, a store
//! the workspace has a credential for (S3, Azure Blob Storage, Google Cloud Storage) keeps it and presigns the
//! address instead, so one step works either way.
//!
//! **The token.** A link's address carries a token of 256 random bits (`odl_` and 43 characters): the studio keeps
//! only its hash. A run's record never holds it - [`hide`] replaces every token in the record before it is kept - so
//! the record says that a link was made, its id and when it expires, and nothing that opens it.

use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use openduct_expr::{Compiled, Env, Record, Value};
use serde_json::Value as Json;

use super::{FileData, RunFiles, clean_name, clean_type};
use crate::run::Effects;
use crate::template::Template;

/// How long a link lasts unless the step says.
pub const DEFAULT_EXPIRES: Duration = Duration::from_secs(3600);
/// The longest a link lasts.
pub const MOST_EXPIRES: Duration = Duration::from_secs(7 * 86_400);
/// The shortest a link lasts.
pub const LEAST_EXPIRES: Duration = Duration::from_secs(60);
/// The most times a link's file may be fetched, when the step limits it.
pub const MOST_DOWNLOADS: u64 = 1_000;
/// What every link's token begins with: what tells a token from any other text.
pub const TOKEN_PREFIX: &str = "odl_";
/// How many characters follow the prefix: 256 bits, base64url without padding.
pub const TOKEN_CHARS: usize = 43;
/// What stands in a run's record where a token was.
pub const HIDDEN: &str = "odl_•••";
/// The folder of a store a file shared `via` it is written in, unless the step names a path.
pub const VIA_FOLDER: &str = "openduct-links";

/// What a run that asks for a link is told when the installation serves none.
pub const OFF: &str = "file links are off in this installation: its admin turns them on with --file-links \
    (OPENDUCT_FILE_LINKS=true) and the studio's public address (--studio-url); or give the step via: the name of a \
    storage credential (S3, Azure Blob Storage or Google Cloud Storage), and the link is that store's";

/// What a run that asks for a link is told in an installation that keeps nothing of its runs' values.
pub const KEEP_NOTHING: &str = "this installation keeps nothing of its runs' values, so it keeps no file for a link: \
    give the step via: the name of a storage credential (S3, Azure Blob Storage or Google Cloud Storage), and the \
    link is that store's";

/// A `share_file` step, as read.
#[derive(Debug, Clone)]
pub struct ShareStep {
    pub file: Compiled,
    /// How long the link lasts.
    pub expires: Duration,
    /// The most times the file may be fetched (its bytes counted: fetched in parts, the parts add up).
    pub downloads: Option<u64>,
    /// The name it is given at its address.
    pub name: Option<Template>,
    /// The media type it is served as.
    pub media_type: Option<String>,
    /// A storage credential whose store keeps the file and presigns its address.
    pub via: Option<String>,
    /// Where in that store, when not the default.
    pub path: Option<Template>,
}

/// A link asked of the installation.
#[derive(Debug, Clone)]
pub struct NewLink {
    pub file: FileData,
    pub expires: Duration,
    pub downloads: Option<u64>,
    /// The workflow and the step that asked: what the installation's list of links shows.
    pub workflow: String,
    pub step: String,
}

/// A link made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made {
    /// What names it - for revoking it - and opens nothing.
    pub id: String,
    /// Its address, its token in it.
    pub url: String,
    /// When it stops working, in milliseconds since 1970.
    pub expires_at: i64,
}

type Pending<'a, T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send + 'a>>;

/// Where links are made and served: the studio's, when its admin turned them on.
pub trait Links: Send + Sync + Debug {
    /// Keeps the file and makes its link.
    fn make<'a>(&'a self, link: NewLink) -> Pending<'a, Made>;
}

/// The step's result.
pub(crate) async fn run(
    effects: &dyn Effects,
    files: &RunFiles,
    step: &ShareStep,
    asked_by: (&str, &str),
    env: &Env<'_>,
) -> Result<Value, String> {
    let given = super::steps::file_of(effects, files, &step.file, env).await?;
    let name = match &step.name {
        Some(n) => clean_name(&n.render(env).map_err(|e| format!("name: {e}"))?),
        None => given.name.clone(),
    };
    let media_type = step
        .media_type
        .as_deref()
        .map_or_else(|| given.media_type.clone(), clean_type);
    let file = FileData {
        name,
        media_type,
        bytes: given.bytes,
    };
    if let Some(via) = &step.via {
        let path = step
            .path
            .as_ref()
            .map(|p| p.render(env).map_err(|e| format!("path: {e}")))
            .transpose()?;
        return crate::storage::share_via(effects, via, &file, path, step.expires).await;
    }
    let (workflow, at) = asked_by;
    let link = NewLink {
        file: file.clone(),
        expires: step.expires,
        downloads: step.downloads,
        workflow: workflow.to_owned(),
        step: at.to_owned(),
    };
    let mut out = Record::new();
    let mut put = |k: &str, v: Value| {
        out.insert(k.to_owned(), v);
    };
    match effects.share_file(link).await? {
        Some(made) => {
            put("url", Value::text(made.url));
            put("id", Value::text(made.id));
            put("expires_at", Value::text(crate::runner::iso(made.expires_at)));
        }
        // A test run, a preview: what it would make, not made.
        None => {
            put("url", Value::Null);
            put("test", Value::text("not shared"));
            let until = crate::runner::now_ms()
                .saturating_add(i64::try_from(step.expires.as_millis()).unwrap_or(i64::MAX));
            put("expires_at", Value::text(crate::runner::iso(until)));
        }
    }
    put("name", Value::text(file.name.as_str()));
    put("type", Value::text(file.media_type.as_str()));
    put("size", Value::from_json(&serde_json::json!(file.bytes.len())));
    put("downloads", Value::from_json(&serde_json::json!(step.downloads)));
    Ok(Value::record(out))
}

/// Whether `text` is a link's token: the prefix and 43 characters of base64url.
pub fn is_token(text: &str) -> bool {
    text.strip_prefix(TOKEN_PREFIX).is_some_and(|rest| {
        rest.len() == TOKEN_CHARS
            && rest
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    })
}

/// Whether `json` holds a link's token anywhere - in any text, a record's names too.
pub fn holds_token(json: &Json) -> bool {
    match json {
        Json::String(text) => hidden(text).is_some(),
        Json::Array(items) => items.iter().any(holds_token),
        Json::Object(fields) => fields.iter().any(|(k, v)| hidden(k).is_some() || holds_token(v)),
        _ => false,
    }
}

/// Every link's token in `json` - in any text, a record's names too - replaced by [`HIDDEN`]: whether one was.
pub fn hide(json: &mut Json) -> bool {
    match json {
        Json::String(text) => match hidden(text) {
            Some(h) => {
                *text = h;
                true
            }
            None => false,
        },
        Json::Array(items) => {
            // Every item is visited: a token further on is hidden too.
            let mut any = false;
            for item in items.iter_mut() {
                any |= hide(item);
            }
            any
        }
        Json::Object(fields) => {
            let mut any = false;
            let renamed: Vec<(String, String)> = fields
                .keys()
                .filter_map(|k| hidden(k).map(|h| (k.clone(), h)))
                .collect();
            for (old, new) in renamed {
                if let Some(v) = fields.remove(&old) {
                    fields.insert(new, v);
                    any = true;
                }
            }
            for value in fields.values_mut() {
                any |= hide(value);
            }
            any
        }
        _ => false,
    }
}

/// `text` with every token in it hidden; `None` when it holds none.
fn hidden(text: &str) -> Option<String> {
    if !text.contains(TOKEN_PREFIX) {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let mut found = false;
    while let Some(at) = rest.find(TOKEN_PREFIX) {
        let (before, from) = rest.split_at(at);
        out.push_str(before);
        let end = TOKEN_PREFIX.len() + TOKEN_CHARS;
        match from.get(..end) {
            // Whatever follows it: a token run into other text is hidden all the same.
            Some(candidate) if is_token(candidate) => {
                out.push_str(HIDDEN);
                rest = from.get(end..).unwrap_or_default();
                found = true;
            }
            _ => {
                out.push_str(TOKEN_PREFIX);
                rest = from.get(TOKEN_PREFIX.len()..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    found.then_some(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TOKEN: &str = "odl_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

    #[test]
    fn a_token_is_hidden_wherever_it_is_and_nothing_else_is() {
        assert!(is_token(TOKEN));
        assert!(!is_token("odl_short") && !is_token(&format!("{TOKEN}A")));
        let mut record = json!({
            "url": format!("https://flows.example.com/links/{TOKEN}/photo.jpg"),
            "said": [format!("posted {TOKEN} and {TOKEN}")],
            TOKEN: 1,
            "other": "odl_ and odl_x stay",
            "longer": format!("{TOKEN}B"),
        });
        assert!(holds_token(&record) && hide(&mut record));
        assert!(!holds_token(&record));
        assert_eq!(record["url"], "https://flows.example.com/links/odl_•••/photo.jpg");
        assert_eq!(record["said"][0], "posted odl_••• and odl_•••");
        assert_eq!(record[HIDDEN], 1);
        assert_eq!(record["other"], "odl_ and odl_x stay");
        assert_eq!(record["longer"], "odl_•••B", "run into other text");
        assert!(!record.to_string().contains(TOKEN));
        let mut none = json!({ "url": "https://example.com/a.jpg" });
        assert!(!hide(&mut none));
    }
}
