// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Finding and keeping work in order: a workspace's folders (folders in folders, at most [`MAX_DEPTH`] deep) and
//! tags on its workflows and credentials. Where a workflow is and which tags it has are the studio's, not the
//! workflow's: moving or tagging one saves no version and changes none of its runs.
//!
//! Two kinds of record, each in a topic of its own: **folders** (`<workspace>/<id>`: a name and the folder it is
//! in) and **places** (`<workspace>/<kind>/<item>`: the folder a workflow is in and the tags of a workflow or a
//! credential). A folder deleted gives what it held to the folder it was in.

pub(crate) mod api;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

/// Where folders are kept.
pub(crate) const FOLDERS: &str = "__openduct.model.folders";
/// Where each workflow's folder and each workflow's and credential's tags are kept.
pub(crate) const PLACES: &str = "__openduct.model.places";

/// How deep folders go: a folder at the top is 1 deep.
pub(crate) const MAX_DEPTH: usize = 5;
/// The most folders a workspace has.
pub(crate) const MAX_FOLDERS: usize = 1000;
/// The longest folder name, in characters.
pub(crate) const MAX_NAME: usize = 80;
/// The most tags one workflow or credential has.
pub(crate) const MAX_TAGS: usize = 20;
/// The longest tag, in characters.
pub(crate) const MAX_TAG: usize = 40;
/// The most different tags a workspace uses.
pub(crate) const MAX_WORKSPACE_TAGS: usize = 500;

/// A folder of a workspace's.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Folder {
    pub schema: u32,
    pub id: String,
    pub workspace: String,
    pub name: String,
    /// The folder it is in; `None` at the top.
    #[serde(default)]
    pub parent: Option<String>,
    pub created: u64,
    pub updated: u64,
    pub by: String,
    #[serde(default)]
    pub deleted: Option<u64>,
}

pub(crate) fn folder_key(workspace: &str, id: &str) -> String {
    format!("{workspace}/{id}")
}

/// Where a workflow is, and the tags of a workflow or a credential.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Place {
    pub schema: u32,
    pub workspace: String,
    /// `workflow` or `credential`.
    pub kind: String,
    /// The workflow's id, or the credential's name.
    pub item: String,
    #[serde(default)]
    pub folder: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub updated: u64,
    #[serde(default)]
    pub by: String,
}

pub(crate) fn place_key(workspace: &str, kind: &str, item: &str) -> String {
    format!("{workspace}/{kind}/{item}")
}

/// A folder's name, trimmed: 1 to [`MAX_NAME`] characters, no `/` and nothing unprintable.
pub(crate) fn folder_name(raw: &str) -> Result<String, String> {
    let name = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty()
        || name.chars().count() > MAX_NAME
        || name.contains('/')
        || name.chars().any(char::is_control)
    {
        return Err(format!(
            "name: a folder's name of 1 to {MAX_NAME} characters, without /"
        ));
    }
    Ok(name)
}

/// A tag, trimmed: 1 to [`MAX_TAG`] letters, digits, spaces, `-`, `_` and `.`.
pub(crate) fn tag(raw: &str) -> Result<String, String> {
    let tag = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if tag.is_empty()
        || tag.chars().count() > MAX_TAG
        || !tag
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.'))
    {
        return Err(format!(
            "{tag:?}: a tag of 1 to {MAX_TAG} letters, digits, spaces, - _ and ."
        ));
    }
    Ok(tag)
}

/// The tags a change sends: each checked, each once (told apart without regard to case), at most [`MAX_TAGS`].
pub(crate) fn tags(given: &serde_json::Value) -> Result<Vec<String>, String> {
    let serde_json::Value::Array(list) = given else {
        return Err("tags: a list of tags, as [\"billing\", \"clients\"]".to_owned());
    };
    let mut out: Vec<String> = Vec::new();
    for t in list {
        let t = tag(t.as_str().ok_or("tags: each a text")?)?;
        if !out.iter().any(|o| o.to_lowercase() == t.to_lowercase()) {
            out.push(t);
        }
    }
    if out.len() > MAX_TAGS {
        return Err(format!("tags: at most {MAX_TAGS} on one"));
    }
    Ok(out)
}

/// The different tags of a workspace's places, each once (the first spelling seen), with how many of each kind
/// carry it.
pub(crate) fn tag_counts<'a>(
    places: impl Iterator<Item = &'a Place>,
) -> BTreeMap<String, (String, usize, usize)> {
    let mut out: BTreeMap<String, (String, usize, usize)> = BTreeMap::new();
    for place in places {
        for t in &place.tags {
            let entry = out.entry(t.to_lowercase()).or_insert_with(|| (t.clone(), 0, 0));
            if place.kind == "workflow" {
                entry.1 += 1;
            } else {
                entry.2 += 1;
            }
        }
    }
    out
}

/// The folders of one workspace (not deleted), to check a change against.
#[derive(Debug, Default)]
pub(crate) struct Tree {
    folders: Vec<Folder>,
}

impl Tree {
    pub(crate) fn new(folders: impl IntoIterator<Item = Folder>) -> Self {
        Self {
            folders: folders.into_iter().filter(|f| f.deleted.is_none()).collect(),
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.folders.len()
    }

    pub(crate) fn get(&self, id: &str) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub(crate) fn all(&self) -> &[Folder] {
        &self.folders
    }

    /// The folders `id` is in, the nearest first; a loop (which no change makes) stops the walk.
    fn above(&self, id: &str) -> Vec<&Folder> {
        let mut out: Vec<&Folder> = Vec::new();
        let mut at = self.get(id).and_then(|f| f.parent.as_deref());
        while let Some(parent) = at {
            match self.get(parent) {
                Some(f) if !out.iter().any(|o| o.id == f.id) && f.id != id => {
                    out.push(f);
                    at = f.parent.as_deref();
                }
                _ => break,
            }
        }
        out
    }

    /// How deep a folder is: 1 at the top.
    pub(crate) fn depth(&self, id: &str) -> usize {
        self.above(id).len() + 1
    }

    /// The folders under `id`, at every depth.
    pub(crate) fn below(&self, id: &str) -> Vec<&Folder> {
        self.folders
            .iter()
            .filter(|f| self.above(&f.id).iter().any(|a| a.id == id))
            .collect()
    }

    /// How many levels `id` and what is under it take: 1 for a folder with none under it.
    fn height(&self, id: &str) -> usize {
        let base = self.depth(id);
        self.below(id)
            .iter()
            .map(|f| self.depth(&f.id) + 1 - base)
            .max()
            .unwrap_or(1)
    }

    /// A folder's whole name: `Clients / Acme / Billing`.
    pub(crate) fn path(&self, id: &str) -> String {
        let mut names: Vec<&str> = self.above(id).iter().map(|f| f.name.as_str()).collect();
        names.reverse();
        if let Some(f) = self.get(id) {
            names.push(&f.name);
        }
        names.join(" / ")
    }

    /// Whether a folder named `name` may be in `parent` - `moving` being the folder moved or renamed, `None` for a
    /// new one: the parent there, not the folder itself nor one under it, no deeper than [`MAX_DEPTH`], and no other
    /// folder of that name beside it.
    pub(crate) fn may_place(
        &self,
        moving: Option<&str>,
        parent: Option<&str>,
        name: &str,
    ) -> Result<(), String> {
        if let Some(parent) = parent {
            if self.get(parent).is_none() {
                return Err("parent: no such folder".to_owned());
            }
            if let Some(moving) = moving
                && (parent == moving || self.below(moving).iter().any(|f| f.id == parent))
            {
                return Err("parent: a folder cannot go into itself or a folder in it".to_owned());
            }
        }
        let levels = moving.map_or(1, |m| self.height(m));
        let depth = parent.map_or(0, |p| self.depth(p)) + levels;
        if depth > MAX_DEPTH {
            return Err(format!(
                "folders go at most {MAX_DEPTH} deep: this would make {depth}"
            ));
        }
        let lower = name.to_lowercase();
        if self.folders.iter().any(|f| {
            f.parent.as_deref() == parent && Some(f.id.as_str()) != moving && f.name.to_lowercase() == lower
        }) {
            return Err(format!("there is a folder called {name:?} there already"));
        }
        Ok(())
    }
}

/// What a list of workflows is narrowed to: a folder's (with those in its folders when `deep`), a tag's, words.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Filter {
    /// A folder's id, or `top` for the workflows in no folder.
    pub folder: Option<String>,
    pub deep: bool,
    /// Every one of these tags.
    pub tags: Vec<String>,
    /// Words, each in the name or a tag.
    pub words: Vec<String>,
}

impl Filter {
    /// The filter a list's query asks for: `folder=<id>|top`, `deep=true`, `tag=<t>` (again for more), `q=<words>`.
    pub(crate) fn from_query(query: &str) -> Self {
        let mut filter = Self::default();
        for (k, v) in query.split('&').filter_map(|p| p.split_once('=')) {
            let v = crate::hooks::decode(v);
            match k {
                "folder" if !v.is_empty() => filter.folder = Some(v),
                "deep" => filter.deep = v == "true",
                "tag" if !v.trim().is_empty() && filter.tags.len() < MAX_TAGS => {
                    filter.tags.push(v.trim().to_lowercase());
                }
                "q" => {
                    filter.words = v.split_whitespace().take(20).map(str::to_lowercase).collect();
                }
                _ => {}
            }
        }
        filter
    }

    /// Whether a workflow named `name`, in `folder` with `tags`, is shown.
    pub(crate) fn shows(&self, tree: &Tree, name: &str, folder: Option<&str>, tags: &[String]) -> bool {
        let in_folder = match self.folder.as_deref() {
            None => true,
            Some("top") => self.deep || folder.is_none(),
            Some(id) => {
                folder == Some(id)
                    || (self.deep && folder.is_some_and(|f| tree.above(f).iter().any(|a| a.id == id)))
            }
        };
        let lower: Vec<String> = tags.iter().map(|t| t.to_lowercase()).collect();
        let tagged = self.tags.iter().all(|t| lower.contains(t));
        let text = format!("{} {}", name.to_lowercase(), lower.join(" "));
        let said = self.words.iter().all(|w| text.contains(w.as_str()));
        in_folder && tagged && said
    }
}

/// The different tags a workspace would have, were `item`'s tags `new`: refused past [`MAX_WORKSPACE_TAGS`].
pub(crate) fn workspace_tags_after(
    places: &[Place],
    kind: &str,
    item: &str,
    new: &[String],
) -> Result<(), String> {
    let mut seen: HashSet<String> = places
        .iter()
        .filter(|p| !(p.kind == kind && p.item == item))
        .flat_map(|p| p.tags.iter().map(|t| t.to_lowercase()))
        .collect();
    seen.extend(new.iter().map(|t| t.to_lowercase()));
    if seen.len() > MAX_WORKSPACE_TAGS {
        return Err(format!(
            "a workspace uses at most {MAX_WORKSPACE_TAGS} different tags: use one it has"
        ));
    }
    Ok(())
}
