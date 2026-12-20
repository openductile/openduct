// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Supabase, through its REST API (`https://<project>.supabase.co/rest/v1`), on the Supabase app's credential: the
//! project's address and a secret key, sent as `apikey` (and, for an older key that is a token, as `Authorization`).
//!
//! Its pieces are rows of a table laid out as Supabase's own vector guide makes one - `id` (of any type), `content
//! text`, `metadata jsonb`, `embedding vector(<dimensions>)` - searched through the function made beside it
//! (`match_<table>` unless the step's `function` names another), called as `POST /rpc/<function>` with
//! `{query_embedding, match_count, filter}` and giving each row's `id, content, metadata, similarity`, the rows those
//! whose metadata holds the filter (`metadata @> filter`, the same rule as PostgreSQL's store). Supabase's REST API
//! cannot make a table or a function: `create: true` checks that both are there and says how to make them when not.
//!
//! A piece's own fields go in its metadata - `piece_id`, `piece_source`, `piece_position` - so a piece's metadata may
//! not use names beginning `piece_`. A row another program wrote is read too: its document is its metadata's
//! `source`, its id the row's. Pieces are written first (`POST`, the new rows' ids given back), then the rows they
//! replace deleted (`metadata->>piece_id=in.(...)` and `id=not.in.(<the new rows>)`); what a document added again no
//! longer has is found by reading its rows' ids, page by page, and deleted by id.

use std::collections::HashSet;

use serde_json::{Map, Value as Json, json};

use super::http::{Api, Reply, segment};
use super::{Got, Hit, Piece, StoreKind, Target, field, from_similarity, odd, vector_json};
use crate::apps::Credential;
use crate::retrieval::Distance;
use crate::run::Effects;

/// How many rows one request writes.
const BATCH: usize = 50;
/// How many rows one read asks for (Supabase gives at most 1,000 unless its project says fewer), and the most a
/// document's rows read to find what it no longer has.
const PAGE: usize = 1_000;
const MAX_SCAN: usize = 20_000;
/// The longest list of values one request's address carries, encoded.
const MAX_LIST: usize = 4_000;
/// The metadata names a piece's own fields have.
const OWN: [&str; 3] = ["piece_id", "piece_source", "piece_position"];

#[derive(Debug)]
pub(crate) struct Supabase<'a> {
    api: Api<'a>,
    table: String,
    function: String,
    distance: Distance,
}

/// The project's REST address, from the credential's `project_url` (its `/rest/v1` added when not there).
fn rest_url(credential: &Credential) -> Result<String, String> {
    if credential.kind == "test" && field(credential, "project_url").is_none() {
        return Ok("https://<the supabase credential's project_url>/rest/v1".to_owned());
    }
    let url = field(credential, "project_url").ok_or(
        "the supabase credential has no project_url: the project's address, as https://abcdefgh.supabase.co",
    )?;
    if !(url.starts_with("https://") || url.starts_with("http://")) || url.contains(char::is_whitespace) {
        return Err(format!("project_url: {url:?} is not an http or https address"));
    }
    let base = url.trim_end_matches('/');
    let base = base.strip_suffix("/rest/v1").unwrap_or(base);
    Ok(format!("{base}/rest/v1"))
}

/// A value of a PostgREST list, quoted: a `"` or a `\` in it escaped.
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The values as PostgREST lists (`("a","b")`), encoded for an address, each within [`MAX_LIST`].
fn lists<S: AsRef<str>>(values: &[S]) -> Vec<String> {
    let mut out = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let mut size = 0;
    for v in values {
        let one = segment(&quoted(v.as_ref()));
        if !current.is_empty() && size + one.len() + 3 > MAX_LIST {
            out.push(list_of(&current));
            current.clear();
            size = 0;
        }
        size += one.len() + 3;
        current.push(one);
    }
    if !current.is_empty() {
        out.push(list_of(&current));
    }
    out
}

/// Values already quoted and encoded, as one list.
fn list_of(encoded: &[String]) -> String {
    format!("%28{}%29", encoded.join("%2C"))
}

/// A row's id as text: a number as it is written, a text as it is.
fn id_text(id: &Json) -> String {
    match id {
        Json::String(s) => s.clone(),
        Json::Null => String::new(),
        other => other.to_string(),
    }
}

/// A PostgREST error's code (`PGRST205`: no such table; `PGRST202`: no such function).
fn code(body: &Json) -> &str {
    body.get("code").and_then(Json::as_str).unwrap_or_default()
}

impl<'a> Supabase<'a> {
    pub(crate) fn open(
        effects: &'a dyn Effects,
        credential: &Credential,
        target: &Target,
    ) -> Result<Self, String> {
        let mut headers = Vec::new();
        if let Some(key) = field(credential, "api_key") {
            // An older key (anon, service_role) is a token read from Authorization too; a new one goes alone.
            if key.starts_with("eyJ") {
                headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
            }
            headers.push(("apikey".to_owned(), key));
        }
        Ok(Self {
            api: Api {
                effects,
                base: rest_url(credential)?,
                headers,
                kind: StoreKind::Supabase,
            },
            table: target.name.clone(),
            function: target
                .function
                .clone()
                .unwrap_or_else(|| format!("match_{}", target.name)),
            distance: target.distance,
        })
    }

    fn rows(&self, query: &str) -> String {
        format!("/{}{query}", segment(&self.table))
    }

    /// A request asking for an answer of its own kind (`Prefer`): the rows written or deleted, or none.
    async fn sent(
        &self,
        method: &str,
        path: &str,
        body: Option<&Json>,
        prefer: &str,
    ) -> Result<Got<Json>, String> {
        let mut headers = self.api.headers.clone();
        headers.push(("Prefer".to_owned(), prefer.to_owned()));
        let api = Api {
            effects: self.api.effects,
            base: self.api.base.clone(),
            headers,
            kind: StoreKind::Supabase,
        };
        api.ok(method, path, body, false).await
    }

    fn missing(&self, what: &str) -> String {
        format!(
            "the Supabase project has no {what}: make the table {} and its search function {} once, in Supabase's \
             SQL editor (the statements are on OpenDuct's Documents page, under Supabase)",
            self.table, self.function
        )
    }

    /// Checks the table and its search function are there (Supabase's REST API makes neither); it made nothing.
    pub(crate) async fn ensure(&self, dimensions: u32) -> Result<Got<bool>, String> {
        match self
            .api
            .send("GET", &self.rows("?select=id&limit=1"), None, true)
            .await?
        {
            Reply::Shown(s) => return Ok(Got::Shown(s)),
            Reply::Got(status, _) if (200..300).contains(&status) => {}
            Reply::Got(status, body)
                if status == 404 || code(&body) == "PGRST205" || code(&body) == "42P01" =>
            {
                return Err(self.missing(&format!("table {}", self.table)));
            }
            Reply::Got(status, body) => return Err(self.api.refused(status, &body)),
        }
        // The function, asked for one row near a vector of the pieces' width: a table of another width says so.
        let mut probe = vec![0.0; usize::try_from(dimensions.max(1)).unwrap_or(1)];
        if let Some(first) = probe.first_mut() {
            *first = 1.0;
        }
        let body = json!({ "query_embedding": probe, "match_count": 1, "filter": {} });
        let path = format!("/rpc/{}", segment(&self.function));
        match self.api.send("POST", &path, Some(&body), true).await? {
            Reply::Shown(s) => Ok(Got::Shown(s)),
            Reply::Got(status, _) if (200..300).contains(&status) => Ok(Got::Done(false)),
            Reply::Got(status, body) if status == 404 || code(&body) == "PGRST202" => {
                Err(self.missing(&format!("search function {}", self.function)))
            }
            Reply::Got(status, body) => Err(self.api.refused(status, &body)),
        }
    }

    /// Adds the pieces, then deletes the rows they had before.
    pub(crate) async fn upsert(&self, pieces: &[Piece]) -> Result<Got<u64>, String> {
        let mut added = 0;
        for batch in pieces.chunks(BATCH) {
            let rows = batch
                .iter()
                .map(|p| {
                    let mut metadata = match &p.metadata {
                        Json::Object(m) => m.clone(),
                        _ => Map::new(),
                    };
                    metadata.insert("piece_id".to_owned(), json!(p.id));
                    metadata.insert("piece_source".to_owned(), json!(p.source));
                    metadata.insert("piece_position".to_owned(), json!(p.position));
                    Ok(json!({ "content": p.text, "metadata": metadata, "embedding": vector_json(&p.vector)? }))
                })
                .collect::<Result<Vec<Json>, String>>()?;
            let made = match self
                .sent(
                    "POST",
                    &self.rows("?select=id"),
                    Some(&Json::Array(rows)),
                    "return=representation",
                )
                .await?
            {
                Got::Shown(s) => return Ok(Got::Shown(s)),
                Got::Done(made) => made,
            };
            let new: Vec<String> = made
                .as_array()
                .ok_or_else(|| odd(StoreKind::Supabase, "the rows it added"))?
                .iter()
                .map(|r| id_text(r.get("id").unwrap_or(&Json::Null)))
                .filter(|id| !id.is_empty())
                .collect();
            if new.len() != batch.len() {
                return Err(odd(StoreKind::Supabase, "the ids of the rows it added"));
            }
            // At most a batch of ids, each a number, a UUID or a short text: one list.
            let not_new = list_of(&new.iter().map(|id| segment(&quoted(id))).collect::<Vec<_>>());
            let ids: Vec<&str> = batch.iter().map(|p| p.id.as_str()).collect();
            for list in lists(&ids) {
                let path = self.rows(&format!("?metadata-%3E%3Epiece_id=in.{list}&id=not.in.{not_new}"));
                if let Got::Shown(s) = self.sent("DELETE", &path, None, "return=minimal").await? {
                    return Ok(Got::Shown(s));
                }
            }
            added += batch.len() as u64;
        }
        Ok(Got::Done(added))
    }

    /// Removes the pieces of `sources` (but those in `keep`); how many.
    pub(crate) async fn remove(
        &self,
        sources: &[&str],
        keep: Option<&[&str]>,
    ) -> Result<Got<Option<u64>>, String> {
        let Some(keep) = keep else {
            let mut deleted = 0;
            for list in lists(sources) {
                let path = self.rows(&format!("?metadata-%3E%3Epiece_source=in.{list}&select=id"));
                match self.sent("DELETE", &path, None, "return=representation").await? {
                    Got::Shown(s) => return Ok(Got::Shown(s)),
                    Got::Done(rows) => deleted += rows.as_array().map_or(0, Vec::len) as u64,
                }
            }
            return Ok(Got::Done(Some(deleted)));
        };
        // The documents' rows are read, and those whose piece is not kept deleted by their id.
        let keep: HashSet<&str> = keep.iter().copied().collect();
        let mut stale: Vec<String> = Vec::new();
        for list in lists(sources) {
            let mut offset = 0;
            while offset < MAX_SCAN {
                let path = self.rows(&format!(
                    "?select=id,piece:metadata-%3E%3Epiece_id&metadata-%3E%3Epiece_source=in.{list}&order=id&limit={PAGE}&offset={offset}"
                ));
                let page = match self.api.ok("GET", &path, None, true).await? {
                    Got::Shown(s) => return Ok(Got::Shown(s)),
                    Got::Done(page) => page,
                };
                let rows = page.as_array().map(Vec::as_slice).unwrap_or_default();
                if rows.is_empty() {
                    break;
                }
                offset += rows.len();
                stale.extend(
                    rows.iter()
                        .filter(|r| !keep.contains(r.get("piece").and_then(Json::as_str).unwrap_or_default()))
                        .map(|r| id_text(r.get("id").unwrap_or(&Json::Null)))
                        .filter(|id| !id.is_empty()),
                );
            }
        }
        for list in lists(&stale) {
            if let Got::Shown(s) = self
                .sent(
                    "DELETE",
                    &self.rows(&format!("?id=in.{list}")),
                    None,
                    "return=minimal",
                )
                .await?
            {
                return Ok(Got::Shown(s));
            }
        }
        Ok(Got::Done(Some(stale.len() as u64)))
    }

    /// The `k` rows nearest `vector` whose metadata holds `filter`, through the search function.
    pub(crate) async fn search(
        &self,
        vector: &[f64],
        k: usize,
        filter: Option<&Json>,
    ) -> Result<Got<Vec<Hit>>, String> {
        let body = json!({
            "query_embedding": vector_json(vector)?,
            "match_count": k,
            "filter": filter.cloned().unwrap_or_else(|| json!({})),
        });
        let path = format!("/rpc/{}", segment(&self.function));
        let answer = match self.api.send("POST", &path, Some(&body), true).await? {
            Reply::Shown(s) => return Ok(Got::Shown(s)),
            Reply::Got(404, _) => {
                return Err(self.missing(&format!("search function {}", self.function)));
            }
            reply => match self.api.checked(reply)? {
                Got::Shown(s) => return Ok(Got::Shown(s)),
                Got::Done(a) => a,
            },
        };
        let rows = answer
            .as_array()
            .ok_or_else(|| odd(StoreKind::Supabase, "the rows found"))?;
        Ok(Got::Done(rows.iter().map(|r| self.hit(r)).collect()))
    }

    fn hit(&self, row: &Json) -> Hit {
        let mut metadata = match row.get("metadata") {
            Some(Json::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        let own: Vec<Option<Json>> = OWN.iter().map(|k| metadata.remove(*k)).collect();
        let [id, source, position] = [0, 1, 2].map(|i| own.get(i).cloned().flatten());
        let similarity = row.get("similarity").and_then(Json::as_f64).unwrap_or(f64::NAN);
        Hit {
            id: id.map_or_else(|| id_text(row.get("id").unwrap_or(&Json::Null)), |v| id_text(&v)),
            source: source
                .or_else(|| metadata.get("source").cloned())
                .map(|v| id_text(&v))
                .unwrap_or_default(),
            position: position.unwrap_or(Json::Null),
            text: super::text_of(row, "content"),
            metadata: Json::Object(metadata),
            distance: from_similarity(self.distance, similarity),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_as_quoted_lists_each_within_the_address_s_bound() {
        assert_eq!(quoted(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        assert_eq!(
            lists(&["handbook", "a,b"]),
            ["%28%22handbook%22%2C%22a%2Cb%22%29"]
        );
        let many: Vec<String> = (0..400).map(|i| format!("document-{i:04}")).collect();
        let made = lists(&many);
        assert!(made.len() > 1, "split: {}", made.len());
        assert!(
            made.iter().all(|l| l.len() <= MAX_LIST + 3),
            "each within the bound"
        );
        let back: usize = made.iter().map(|l| l.matches("%2C").count() + 1).sum();
        assert_eq!(back, 400, "every value in one list");
        assert!(lists::<&str>(&[]).is_empty());
    }

    #[test]
    fn the_project_s_address_is_its_rest_api() {
        let c = |url: &str| Credential {
            kind: "supabase".to_owned(),
            fields: [("project_url".to_owned(), url.to_owned())].into(),
        };
        assert_eq!(
            rest_url(&c("https://abc.supabase.co/")).unwrap(),
            "https://abc.supabase.co/rest/v1"
        );
        assert_eq!(
            rest_url(&c("https://abc.supabase.co/rest/v1")).unwrap(),
            "https://abc.supabase.co/rest/v1"
        );
        assert!(rest_url(&c("abc.supabase.co")).is_err());
        let none = Credential {
            kind: "supabase".to_owned(),
            fields: Default::default(),
        };
        assert!(rest_url(&none).unwrap_err().contains("no project_url"));
    }

    #[test]
    fn a_row_is_read_with_its_piece_s_own_fields_or_another_program_s() {
        let target = Target {
            store: Some(StoreKind::Supabase),
            credential: None,
            name: "kb".to_owned(),
            distance: Distance::Cosine,
            namespace: None,
            index: None,
            function: None,
        };
        let effects = crate::run::DryRun::default();
        let credential = Credential {
            kind: "supabase".to_owned(),
            fields: [("project_url".to_owned(), "https://abc.supabase.co".to_owned())].into(),
        };
        let s = Supabase::open(&effects, &credential, &target).unwrap();
        assert_eq!(s.function, "match_kb");
        let ours = s.hit(&json!({ "id": 7, "content": "Hello", "similarity": 0.75,
            "metadata": { "team": "it", "piece_id": "doc#2", "piece_source": "doc", "piece_position": 2 } }));
        assert_eq!((ours.id.as_str(), ours.source.as_str()), ("doc#2", "doc"));
        assert_eq!(
            (ours.position.clone(), ours.metadata.clone()),
            (json!(2), json!({ "team": "it" }))
        );
        assert!((ours.distance - 0.25).abs() < 1e-12);
        let theirs = s
            .hit(&json!({ "id": 9, "content": "Hi", "similarity": 0.5, "metadata": { "source": "faq.md" } }));
        assert_eq!((theirs.id.as_str(), theirs.source.as_str()), ("9", "faq.md"));
        assert_eq!(theirs.position, Json::Null);
    }
}
