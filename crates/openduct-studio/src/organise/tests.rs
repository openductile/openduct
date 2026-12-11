// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use serde_json::json;

use super::*;

fn folder(id: &str, name: &str, parent: Option<&str>) -> Folder {
    Folder {
        schema: 1,
        id: id.to_owned(),
        workspace: "w".to_owned(),
        name: name.to_owned(),
        parent: parent.map(str::to_owned),
        created: 0,
        updated: 0,
        by: String::new(),
        deleted: None,
    }
}

/// Clients / Acme / Billing, and Internal at the top.
fn tree() -> Tree {
    Tree::new([
        folder("c", "Clients", None),
        folder("a", "Acme", Some("c")),
        folder("b", "Billing", Some("a")),
        folder("i", "Internal", None),
    ])
}

#[test]
fn folder_names_are_trimmed_and_bounded() {
    assert_eq!(folder_name("  Clients   2026 ").unwrap(), "Clients 2026");
    for bad in ["", "   ", "a/b", &"x".repeat(MAX_NAME + 1), "tab\u{7}"] {
        assert!(folder_name(bad).is_err(), "{bad:?}");
    }
    assert!(
        folder_name(&"é".repeat(MAX_NAME)).is_ok(),
        "counted in characters"
    );
}

#[test]
fn tags_are_checked_kept_once_and_bounded() {
    assert_eq!(
        tags(&json!(["Billing", " billing ", "EU  clients", "v1.2"])).unwrap(),
        vec!["Billing", "EU clients", "v1.2"]
    );
    assert!(tags(&json!("billing")).unwrap_err().contains("a list"));
    assert!(tags(&json!([1])).unwrap_err().contains("each a text"));
    assert!(tags(&json!(["a+b"])).unwrap_err().contains("letters, digits"));
    assert!(tags(&json!(["x".repeat(MAX_TAG + 1)])).is_err());
    let many: Vec<String> = (0..=MAX_TAGS).map(|n| format!("t{n}")).collect();
    assert!(tags(&json!(many)).unwrap_err().contains("at most 20"));
    assert!(tags(&json!([])).unwrap().is_empty(), "every tag taken off");
}

#[test]
fn a_folder_knows_its_depth_and_its_whole_name() {
    let t = tree();
    assert_eq!(t.depth("c"), 1);
    assert_eq!(t.depth("b"), 3);
    assert_eq!(t.path("b"), "Clients / Acme / Billing");
    let mut below: Vec<&str> = t.below("c").iter().map(|f| f.id.as_str()).collect();
    below.sort_unstable();
    assert_eq!(below, ["a", "b"]);
    assert!(t.below("i").is_empty());
}

#[test]
fn folders_go_no_deeper_than_the_limit() {
    let mut chain = vec![folder("f1", "1", None)];
    for n in 2..=MAX_DEPTH {
        chain.push(folder(
            &format!("f{n}"),
            &n.to_string(),
            Some(&format!("f{}", n - 1)),
        ));
    }
    let t = Tree::new(chain);
    assert!(t.may_place(None, Some("f4"), "new").is_ok(), "5 deep");
    let refused = t.may_place(None, Some("f5"), "new").unwrap_err();
    assert!(refused.contains("at most 5 deep"), "{refused}");
    // Moving a folder counts what is under it too: Clients holds two levels.
    assert!(
        tree().may_place(Some("c"), Some("i"), "Clients").is_ok(),
        "4 deep"
    );
    let deep = Tree::new([
        folder("c", "Clients", None),
        folder("a", "Acme", Some("c")),
        folder("b", "Billing", Some("a")),
        folder("x", "X", None),
        folder("y", "Y", Some("x")),
        folder("z", "Z", Some("y")),
    ]);
    assert!(deep.may_place(Some("c"), Some("y"), "Clients").is_ok(), "5 deep");
    let refused = deep.may_place(Some("c"), Some("z"), "Clients").unwrap_err();
    assert!(refused.contains("would make 6"), "{refused}");
}

#[test]
fn a_folder_cannot_go_into_itself_or_one_in_it() {
    let t = tree();
    for parent in ["c", "a", "b"] {
        let refused = t.may_place(Some("c"), Some(parent), "Clients").unwrap_err();
        assert!(refused.contains("into itself"), "{parent}: {refused}");
    }
    assert!(t.may_place(Some("a"), Some("i"), "Acme").is_ok());
    assert!(
        t.may_place(None, Some("gone"), "x")
            .unwrap_err()
            .contains("no such folder")
    );
}

#[test]
fn two_folders_beside_each_other_have_different_names() {
    let t = tree();
    assert!(
        t.may_place(None, None, "clients")
            .unwrap_err()
            .contains("already")
    );
    assert!(
        t.may_place(None, Some("c"), "Clients").is_ok(),
        "the same name one level down"
    );
    assert!(
        t.may_place(Some("c"), None, "CLIENTS").is_ok(),
        "a folder renamed to itself"
    );
    assert!(
        t.may_place(Some("i"), None, "Clients")
            .unwrap_err()
            .contains("already")
    );
}

#[test]
fn a_list_is_narrowed_by_folder_tag_and_words() {
    let t = tree();
    let f = Filter::from_query("folder=a&tag=EU&q=Daily%20invoice");
    assert_eq!(f.folder.as_deref(), Some("a"));
    assert_eq!(f.tags, ["eu"]);
    assert_eq!(f.words, ["daily", "invoice"]);
    let tags = vec!["EU".to_owned()];
    assert!(f.shows(&t, "Daily invoices", Some("a"), &tags));
    assert!(!f.shows(&t, "Daily invoices", Some("b"), &tags), "not deep");
    assert!(!f.shows(&t, "Daily invoices", Some("a"), &[]), "untagged");
    assert!(!f.shows(&t, "Weekly report", Some("a"), &tags), "other words");
    let deep = Filter::from_query("folder=c&deep=true");
    assert!(deep.shows(&t, "x", Some("b"), &[]));
    assert!(!deep.shows(&t, "x", Some("i"), &[]));
    assert!(!deep.shows(&t, "x", None, &[]));
    let top = Filter::from_query("folder=top");
    assert!(top.shows(&t, "x", None, &[]) && !top.shows(&t, "x", Some("c"), &[]));
    // A word may be a tag.
    assert!(Filter::from_query("q=eu").shows(&t, "Daily", None, &tags));
    assert_eq!(Filter::from_query(""), Filter::default());
}

#[test]
fn a_workspace_uses_a_bounded_number_of_tags() {
    let places: Vec<Place> = (0..MAX_WORKSPACE_TAGS)
        .map(|n| Place {
            kind: "workflow".to_owned(),
            item: format!("w{n}"),
            tags: vec![format!("t{n}")],
            ..Place::default()
        })
        .collect();
    assert!(workspace_tags_after(&places, "workflow", "new", &["t1".to_owned()]).is_ok());
    assert!(
        workspace_tags_after(&places, "workflow", "w0", &["fresh".to_owned()]).is_ok(),
        "one taken off"
    );
    let refused = workspace_tags_after(&places, "workflow", "new", &["fresh".to_owned()]).unwrap_err();
    assert!(refused.contains("at most 500"), "{refused}");
    let counts = tag_counts(places.iter().take(2));
    assert_eq!(counts.get("t1"), Some(&("t1".to_owned(), 1, 0)));
}
