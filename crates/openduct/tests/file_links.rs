// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Files shared by link in `openduct start`: a picture a webhook brings, given a link by a run and fetched by anyone
//! with it - whole, in parts, its head - never in the run's record; a page and a drawing only ever saved, nothing served
//! running; a link revoked, used up or never made answered alike; links off, and the installation keeping nothing,
//! saying what to do; and a listener of their own that serves nothing else.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(all(feature = "studio", unix))]

mod studio;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use serde_json::{Value, json};
use studio::{call, owner, start_with};

const PUBLIC: &str = "https://flows.example.com";

/// One request with a body of bytes; the answer's status, headers (in small letters) and body as they came.
fn raw(addr: &str, method: &str, path: &str, headers: &[&str], body: &[u8]) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(120))).unwrap();
    let mut head = format!("{method} {path} HTTP/1.1\r\nhost: {addr}\r\nconnection: close\r\n");
    for h in headers {
        head.push_str(h);
        head.push_str("\r\n");
    }
    head.push_str(&format!("content-length: {}\r\n\r\n", body.len()));
    stream.write_all(head.as_bytes()).unwrap();
    stream.write_all(body).unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).unwrap();
    let at = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&answer[..at]).to_ascii_lowercase();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, head, answer[at + 4..].to_vec())
}

/// A form with one file (field `photo`).
fn form(name: &str, kind: &str, bytes: &[u8]) -> (String, Vec<u8>) {
    let mut body = format!(
        "--b0und\r\nContent-Disposition: form-data; name=\"photo\"; filename=\"{name}\"\r\nContent-Type: {kind}\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n--b0und--\r\n");
    (
        "content-type: multipart/form-data; boundary=b0und".to_owned(),
        body,
    )
}

/// A workflow called by webhook that shares the file it is sent (`share` beside `file`) and answers with its link;
/// its id and webhook address.
fn sharing(studio: &str, signed: &[String], name: &str, share: Value) -> (String, String) {
    let mut settings = json!({ "file": "{{ value.photo }}" });
    if let (Some(s), Some(more)) = (settings.as_object_mut(), share.as_object()) {
        s.extend(more.clone());
    }
    let definition = json!({
        "name": name,
        "trigger": { "webhook": {} },
        "steps": [
            { "name": "link", "share_file": settings },
            { "name": "answer", "respond": { "body": "{{ steps.link }}" } },
        ],
    });
    let made = call(
        studio,
        signed,
        "POST",
        "/api/workflows",
        Some(&json!({ "definition": definition }).to_string()),
    );
    assert_eq!(made.status, 201, "{}", made.body);
    let id = made.body["id"].as_str().unwrap().to_owned();
    let on = call(
        studio,
        signed,
        "POST",
        &format!("/api/workflows/{id}/active"),
        Some(r#"{"active": true}"#),
    );
    assert_eq!(on.status, 200, "{}", on.body);
    (id, made.body["hook"].as_str().unwrap().to_owned())
}

/// The file sent to the webhook, shared: the step's result.
fn shared(studio: &str, hook: &str, name: &str, kind: &str, bytes: &[u8]) -> Value {
    let (kind, body) = form(name, kind, bytes);
    let (status, _, said) = raw(studio, "POST", hook, &[&kind], &body);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&said));
    serde_json::from_slice(&said).unwrap()
}

/// The path of a link's address.
fn path_of(link: &Value) -> String {
    link["url"]
        .as_str()
        .unwrap()
        .strip_prefix(PUBLIC)
        .unwrap()
        .to_owned()
}

fn header<'a>(head: &'a str, name: &str) -> Option<&'a str> {
    head.lines().find_map(|l| l.strip_prefix(&format!("{name}: ")))
}

/// What every answer of a link carries, served or not: nothing it serves runs, and no cookie.
fn guarded(head: &str) {
    let policy = header(head, "content-security-policy").unwrap_or_default();
    assert!(
        policy.contains("sandbox") && policy.contains("default-src 'none'"),
        "{head}"
    );
    assert_eq!(header(head, "x-content-type-options"), Some("nosniff"), "{head}");
    assert_eq!(header(head, "referrer-policy"), Some("no-referrer"), "{head}");
    assert!(header(head, "set-cookie").is_none(), "{head}");
}

fn start_links(data: &std::path::Path, more: &[&str]) -> studio::Running {
    let mut args = vec![
        "--listen",
        "127.0.0.1:0",
        "--studio-listen",
        "127.0.0.1:0",
        "--studio-url",
        PUBLIC,
        "--file-links",
    ];
    args.extend_from_slice(more);
    start_with(data, &args, &[])
}

#[test]
fn a_picture_is_shared_by_link_fetched_whole_and_in_parts_and_its_token_is_never_in_the_run_s_record() {
    let data = tempfile::tempdir().unwrap();
    let running = start_links(data.path(), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (id, hook) = sharing(&studio, &signed, "Post a picture", json!({ "expires": "2h" }));
    let picture: Vec<u8> = (0..70_000u32).map(|i| (i % 253) as u8).collect();
    let link = shared(&studio, &hook, "beach.png", "image/png", &picture);
    let url = link["url"].as_str().unwrap();
    assert!(
        url.starts_with(&format!("{PUBLIC}/links/odl_")) && url.ends_with("/beach.png"),
        "{link}"
    );
    assert_eq!(
        (link["name"].clone(), link["size"].clone()),
        (json!("beach.png"), json!(70_000))
    );
    assert!(link["expires_at"].as_str().unwrap().ends_with('Z'), "{link}");
    let path = path_of(&link);

    // Anyone with it, with no session - a cookie sent is not read, and none is set.
    let (status, head, bytes) = raw(&studio, "GET", &path, &["cookie: openduct_session=whatever"], b"");
    assert_eq!(status, 200, "{head}");
    assert_eq!(bytes, picture);
    guarded(&head);
    assert_eq!(header(&head, "content-type"), Some("image/png"));
    assert!(
        header(&head, "content-disposition")
            .unwrap()
            .starts_with("inline"),
        "{head}"
    );
    assert_eq!(header(&head, "accept-ranges"), Some("bytes"));
    // Its name in the address is for services that read a type from it: the token alone finds the file.
    let bare = path.rsplit_once('/').unwrap().0;
    assert_eq!(raw(&studio, "GET", bare, &[], b"").2, picture);

    // A part (as a player asks for a video's), its last bytes, its head; a part beyond its end.
    let (status, head, bytes) = raw(&studio, "GET", &path, &["range: bytes=1000-1999"], b"");
    assert_eq!(status, 206, "{head}");
    assert_eq!(bytes, picture[1000..2000]);
    assert_eq!(header(&head, "content-range"), Some("bytes 1000-1999/70000"));
    let (status, _, bytes) = raw(&studio, "GET", &path, &["range: bytes=-10"], b"");
    assert_eq!((status, bytes.as_slice()), (206, &picture[69_990..]));
    let (status, head, bytes) = raw(&studio, "HEAD", &path, &[], b"");
    assert_eq!(status, 200);
    assert_eq!(header(&head, "content-length"), Some("70000"));
    assert!(bytes.is_empty());
    let (status, head, _) = raw(&studio, "GET", &path, &["range: bytes=70000-"], b"");
    assert_eq!(status, 416);
    assert_eq!(header(&head, "content-range"), Some("bytes */70000"));
    // Only fetched: nothing is sent to it.
    let (status, head, _) = raw(&studio, "POST", &path, &[], b"{}");
    assert_eq!(status, 405);
    guarded(&head);
    // Reached by any name: it is the address that is the key, not the host.
    let (status, ..) = raw(&studio, "GET", &path, &["host: files.example.org"], b"");
    assert_eq!(status, 200);

    // The run's record says a link was made and until when - never its token.
    let token = path.split('/').nth(2).unwrap().to_owned();
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/runs"),
        None,
    );
    let run = &runs.body["runs"][0];
    assert_eq!(run["status"], "done", "{run}");
    let record = run.to_string();
    assert!(!record.contains(&token), "{record}");
    assert!(!record.contains(&token[4..20]), "{record}");
    let kept = &run["steps"][0]["result"];
    assert_eq!(kept["url"], format!("{PUBLIC}/links/odl_•••/beach.png"), "{kept}");
    assert_eq!(kept["expires_at"], link["expires_at"]);
    assert_eq!(kept["id"], link["id"]);

    // The workspace's links: listed without their addresses.
    let listed = call(&studio, &signed, "GET", "/api/links", None);
    assert_eq!(listed.status, 200, "{}", listed.body);
    assert_eq!(listed.body["on"], true);
    assert_eq!(listed.body["links"][0]["id"], link["id"]);
    assert_eq!(listed.body["links"][0]["workflow"], id);
    assert!(!listed.body.to_string().contains(&token[4..20]));
}

#[test]
fn a_page_and_a_drawing_are_only_saved_and_a_link_used_up_revoked_or_never_made_answers_alike() {
    let data = tempfile::tempdir().unwrap();
    let running = start_links(data.path(), &[]);
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (_, once) = sharing(&studio, &signed, "Once", json!({ "downloads": 1 }));
    let (_, hook) = sharing(&studio, &signed, "Share", json!({}));

    let page = b"<html><script>alert(document.cookie)</script></html>";
    let drawing = br#"<svg xmlns="http://www.w3.org/2000/svg"><script>alert(1)</script></svg>"#;
    let page_link = shared(&studio, &once, "page.html", "text/html", page);
    let drawing_link = shared(&studio, &hook, "drawing.svg", "image/svg+xml", drawing);
    for (link, bytes) in [(&page_link, &page[..]), (&drawing_link, &drawing[..])] {
        let (status, head, served) = raw(&studio, "GET", &path_of(link), &[], b"");
        assert_eq!((status, served.as_slice()), (200, bytes), "{head}");
        guarded(&head);
        assert!(
            header(&head, "content-disposition")
                .unwrap()
                .starts_with("attachment"),
            "{head}"
        );
    }

    // What an address that never worked is answered with.
    let never = format!("/links/odl_{}", "Q".repeat(43));
    let (status, never_head, never_body) = raw(&studio, "GET", &never, &[], b"");
    assert_eq!(status, 404);
    guarded(&never_head);
    let alike = |path: &str| {
        let (status, head, body) = raw(&studio, "GET", path, &[], b"");
        assert_eq!((status, body.as_slice()), (404, never_body.as_slice()), "{path}");
        let without_date = |h: &str| {
            h.lines()
                .filter(|l| !l.starts_with("date:"))
                .collect::<Vec<_>>()
                .join("\n")
        };
        assert_eq!(without_date(&head), without_date(&never_head), "{path}");
    };
    // Its one download used up.
    alike(&path_of(&page_link));
    // Revoked: by its id, by a member of its workspace.
    let id = drawing_link["id"].as_str().unwrap();
    let revoked = call(&studio, &signed, "DELETE", &format!("/api/links/{id}"), None);
    assert_eq!(revoked.status, 200, "{}", revoked.body);
    alike(&path_of(&drawing_link));
    assert_eq!(
        call(&studio, &signed, "DELETE", &format!("/api/links/{id}"), None).status,
        404
    );
    // Not the shape of a token at all.
    alike("/links/whatever");
    // Revoking is written in the audit log.
    let audit = call(&studio, &signed, "GET", "/api/audit", None);
    assert!(
        audit.body.to_string().contains("file-link.revoked"),
        "{}",
        audit.body
    );
}

#[test]
fn links_off_fail_saying_how_to_turn_them_on_and_their_addresses_answer_nothing() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &["--listen", "127.0.0.1:0", "--studio-listen", "127.0.0.1:0"],
        &[],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (id, hook) = sharing(&studio, &signed, "Off", json!({}));
    let (kind, body) = form("a.png", "image/png", b"png");
    let (status, _, said) = raw(&studio, "POST", &hook, &[&kind], &body);
    assert_ne!(status, 200, "{}", String::from_utf8_lossy(&said));
    let runs = call(
        &studio,
        &signed,
        "GET",
        &format!("/api/workflows/{id}/runs"),
        None,
    );
    let run = &runs.body["runs"][0];
    let error = run.to_string();
    assert!(
        error.contains("file links are off") && error.contains("--file-links") && error.contains("via:"),
        "{run}"
    );
    let (status, head, _) = raw(
        &studio,
        "GET",
        &format!("/links/odl_{}", "Q".repeat(43)),
        &[],
        b"",
    );
    assert_eq!(status, 404);
    guarded(&head);
    let listed = call(&studio, &signed, "GET", "/api/links", None);
    assert_eq!(listed.body["on"], false, "{}", listed.body);
}

#[test]
fn an_installation_that_keeps_nothing_refuses_a_link_it_would_keep_and_takes_one_through_a_store() {
    let data = tempfile::tempdir().unwrap();
    let running = start_with(
        data.path(),
        &[
            "--listen",
            "127.0.0.1:0",
            "--studio-listen",
            "127.0.0.1:0",
            "--studio-url",
            PUBLIC,
            "--file-links",
        ],
        &[("OPENDUCT_KEEP_VALUES", "none")],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let definition = |share: Value| {
        json!({ "definition": {
            "name": "Kept",
            "trigger": { "webhook": {} },
            "steps": [{ "name": "link", "share_file": share }],
        } })
        .to_string()
    };
    let refused = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&definition(json!({ "file": "{{ value.photo }}" }))),
    );
    assert_eq!(refused.status, 422, "{}", refused.body);
    let said = refused.body.to_string();
    assert!(
        said.contains("a file kept for its link") && said.contains("via:"),
        "{said}"
    );
    let through_a_store = call(
        &studio,
        &signed,
        "POST",
        "/api/workflows",
        Some(&definition(
            json!({ "file": "{{ value.photo }}", "via": "media" }),
        )),
    );
    assert_eq!(through_a_store.status, 201, "{}", through_a_store.body);
}

#[test]
fn a_listener_of_their_own_serves_links_and_nothing_else_and_the_studio_s_port_none() {
    let data = tempfile::tempdir().unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let links = format!("127.0.0.1:{port}");
    let own = format!("http://{links}");
    let running = start_links(
        data.path(),
        &["--file-links-address", &links, "--file-links-url", &own],
    );
    let studio = running.studio.clone();
    let signed = owner(&studio);
    let (_, hook) = sharing(&studio, &signed, "Own", json!({}));
    let link = shared(&studio, &hook, "clip.mp4", "video/mp4", b"a short clip");
    let url = link["url"].as_str().unwrap();
    assert!(url.starts_with(&format!("{own}/links/odl_")), "{url}");
    let path = url.strip_prefix(&own).unwrap();
    let (status, head, bytes) = raw(&links, "GET", path, &[], b"");
    assert_eq!((status, bytes.as_slice()), (200, &b"a short clip"[..]), "{head}");
    guarded(&head);
    // The studio's own port serves no link; the links' listener serves nothing of the studio.
    assert_eq!(raw(&studio, "GET", path, &[], b"").0, 404);
    for other in ["/", "/api/status", "/api/session", "/health"] {
        let (status, head, _) = raw(&links, "GET", other, &[], b"");
        assert_eq!(status, 404, "{other}");
        guarded(&head);
    }
}
