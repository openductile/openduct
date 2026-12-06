// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The browser step and the agent's `browse` tool.
//!
//! Against a real browser - a headless Chrome or Chromium of this machine, started for the test with a profile folder
//! of its own and stopped after it - and a small site served here: a portal signed in to with a stored secret, a
//! choice made, a button whose script adds a row, values read, a file fetched signed in as the page is, a picture
//! and a PDF; a profile that is new each time; this machine's network refused unless allowed; and an agent that reads
//! the page as numbered elements and acts by number, a person approving the click that sends the form. Where no
//! Chrome is installed these tests say so and pass by.
//!
//! And against a stand-in for the DevTools address (`browser_support`), wherever the tests run: what the step sends,
//! a request to a private address held back, an answer from one refused, a page that hangs, the profile thrown away.

// A test file: a failed step should stop the test where it failed.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_possible_truncation
)]

mod browser_support;

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use openduct_expr::Value;
use openduct_flow::approval::{Approver, Ask};
use openduct_flow::browser::{Address, Reach};
use openduct_flow::{
    Credential, DryRun, Effects, Event, HttpRequest, Live, Outcome, RunRecord, Secrets, Workflow, run,
};
use serde_json::{Value as Json, json};

type Pending<'a> = Pin<Box<dyn Future<Output = Result<Value, String>> + Send + 'a>>;

const PASS: &str = "stand-in-pass-phrase";
const INVOICE: &[u8] = b"%PDF-1.4 a stand-in invoice, number 1042\n";

#[derive(Debug)]
struct Held;

impl Secrets for Held {
    fn get(&self, name: &str) -> Option<Credential> {
        (name == "portal").then(|| Credential {
            kind: "basic".to_owned(),
            fields: BTreeMap::from([("password".to_owned(), PASS.to_owned())]),
        })
    }
}

/// The site: a sign-in page, the invoices behind it, a file, and a page that opens a dialog. It keeps every request.
fn site() -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let log = Arc::clone(&log);
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut stream = stream;
                let (mut first, mut cookie, mut length) = (String::new(), String::new(), 0usize);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if first.is_empty() {
                        first = line.trim().to_owned();
                    }
                    if let Some((name, value)) = line.split_once(':') {
                        match name.to_ascii_lowercase().as_str() {
                            "cookie" => cookie = value.trim().to_owned(),
                            "content-length" => length = value.trim().parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                }
                let mut body = vec![0u8; length];
                let _ = reader.read_exact(&mut body);
                let body = String::from_utf8_lossy(&body).into_owned();
                let mut parts = first.split(' ');
                let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                log.lock()
                    .unwrap()
                    .push(format!("{method} {path} | {cookie} | {body}"));
                let signed_in = cookie.contains("session=abc");
                let page = |html: &str| {
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                        html.len()
                    )
                    .into_bytes()
                };
                let to = |where_to: &str, more: &str| {
                    format!("HTTP/1.1 303 See Other\r\nLocation: {where_to}\r\n{more}Content-Length: 0\r\nConnection: close\r\n\r\n")
                        .into_bytes()
                };
                let answer = match (method, path) {
                    ("GET", "/login") => page(
                        "<html><head><title>Sign in</title></head><body><h1>Portal</h1><form method=\"post\" action=\"/login\">\
                         <input id=\"email\" name=\"email\" type=\"email\" placeholder=\"Email\">\
                         <input id=\"password\" name=\"password\" type=\"password\" placeholder=\"Password\">\
                         <button type=\"submit\">Sign in</button></form></body></html>",
                    ),
                    ("POST", "/login") => to("/invoices", "Set-Cookie: session=abc; Path=/\r\n"),
                    ("GET", "/invoices") if signed_in => page(
                        "<html><head><title>Invoices</title></head><body><h1>Invoices</h1>\
                         <select id=\"year\"><option value=\"2025\">2025</option><option value=\"2026\">2026</option></select>\
                         <table class=\"invoices\"><tr class=\"row\"><td>INV-1041</td></tr></table>\
                         <p class=\"total\">Total due: 1,250.00</p>\
                         <a id=\"latest\" href=\"/files/invoice-1042.pdf\">Latest invoice</a>\
                         <button id=\"more\" type=\"button\">Load more</button>\
                         <script>document.getElementById('more').onclick=()=>setTimeout(()=>{const r=document.createElement('tr');\
                         r.className='row';r.innerHTML='<td>INV-1040</td>';document.querySelector('.invoices').appendChild(r);},300);\
                         document.getElementById('year').onchange=(e)=>{document.querySelector('.total').textContent=\
                         'Total due in '+e.target.value+': 980.00';};</script></body></html>",
                    ),
                    ("GET", "/invoices") => to("/login", ""),
                    ("GET", "/files/invoice-1042.pdf") if signed_in => {
                        let mut out = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; \
                             filename=\"invoice-1042.pdf\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                            INVOICE.len()
                        )
                        .into_bytes();
                        out.extend_from_slice(INVOICE);
                        out
                    }
                    ("GET", "/dialog") => page(
                        "<html><head><title>Dialog</title></head><body><script>alert('Read this first')</script>\
                         <p id=\"after\">After the dialog</p></body></html>",
                    ),
                    _ => b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec(),
                };
                let _ = stream.write_all(&answer);
            });
        }
    });
    (address, seen)
}

/// A headless Chrome started for the tests, stopped (and its profile folder removed) when dropped.
struct Chrome {
    child: Child,
    profile: PathBuf,
    address: String,
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

fn chrome() -> Option<Chrome> {
    let program = [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())?;
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let profile = std::env::temp_dir().join(format!("openduct-browser-test-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&profile);
    let mut child = Command::new(program)
        .args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-gpu",
            "--disable-extensions",
            "--disable-background-networking",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    // The browser says where its DevTools are on its error output.
    let errors = child.stderr.take()?;
    let (found, port) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(errors).lines().map_while(Result::ok) {
            if let Some(rest) = line.strip_prefix("DevTools listening on ws://") {
                let _ = found.send(rest.split('/').next().unwrap_or_default().to_owned());
            }
        }
    });
    match port.recv_timeout(Duration::from_secs(30)) {
        Ok(host) => Some(Chrome {
            child,
            profile,
            address: format!("ws://{host}"),
        }),
        Err(_) => {
            let _ = child.kill();
            let _ = child.wait();
            None
        }
    }
}

/// The people asked: each ask kept, answered with the next answer given.
#[derive(Debug, Default)]
struct People {
    answers: Mutex<VecDeque<bool>>,
    asked: Mutex<Vec<Ask>>,
}

impl Approver for People {
    fn ask<'a>(&'a self, ask: Ask) -> Pending<'a> {
        Box::pin(async move {
            self.asked.lock().unwrap().push(ask);
            match self.answers.lock().unwrap().pop_front() {
                Some(answer) => Ok(Value::Bool(answer)),
                None => Err("nobody answered".to_owned()),
            }
        })
    }
}

fn live(address: Option<&str>, allow_private: bool, people: Option<&Arc<People>>) -> Live {
    let live = Live::new("127.0.0.1:1", allow_private)
        .unwrap()
        .with_secrets(Arc::new(Held))
        .with_browser(address.map(|a| Address::parse(a).unwrap()));
    match people {
        Some(p) => live.with_approver(Arc::clone(p) as Arc<dyn Approver>),
        None => live,
    }
}

fn go(workflow: &str, value: &Json, effects: &dyn Effects) -> RunRecord {
    let workflow = Workflow::parse(workflow).unwrap_or_else(|e| panic!("{e}"));
    let event = Event {
        value: Value::from_json(value),
        details: Value::Null,
    };
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
        .block_on(run(&workflow, &event, effects))
}

fn result(record: &RunRecord, step: &str) -> Json {
    let found = record
        .steps
        .iter()
        .rev()
        .find(|s| s.name == step)
        .unwrap_or_else(|| panic!("no step {step}: {}", record.to_json()));
    serde_json::from_str(&found.result.to_json()).unwrap()
}

fn error(record: &RunRecord) -> String {
    match &record.outcome {
        Outcome::Failed { error, .. } => error.clone(),
        other => panic!("not failed: {other:?} {}", record.to_json()),
    }
}

const PORTAL: &str = r##"
name: Portal
steps:
  - name: portal
    browser:
      url: "{{ value.site }}/login"
      actions:
        - type: { into: "#email", text: "{{ value.email }}" }
        - type: { into: "#password", secret: portal.password }
        - click: { text: Sign in }
        - wait_for: ".invoices"
        - select: { from: "#year", value: "2026" }
        - click: "#more"
        - wait_for: { text: INV-1040, timeout: 5s }
        - read: { name: total, selector: ".total" }
        - read: { name: rows, selector: ".row", all: true }
        - read: { name: link, selector: "#latest", attribute: href }
        - fields: form
        - download: { name: invoice, link: "#latest" }
        - screenshot: { name: page, full_page: true }
        - pdf: printed
        - text: all
"##;

#[test]
fn a_real_browser_signs_in_clicks_reads_and_fetches_a_file_with_a_profile_new_each_time() {
    let Some(chrome) = chrome() else {
        println!("passed by: no Chrome or Chromium on this machine");
        return;
    };
    let (site, seen) = site();
    let effects = live(Some(&chrome.address), true, None);
    let record = go(
        PORTAL,
        &json!({ "site": site, "email": "ada@example.com" }),
        &effects,
    );
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let portal = result(&record, "portal");
    assert_eq!(portal["url"], format!("{site}/invoices"));
    assert_eq!(portal["title"], "Invoices");
    assert_eq!(portal["read"]["total"], "Total due in 2026: 980.00");
    assert_eq!(portal["read"]["rows"], json!(["INV-1041", "INV-1040"]));
    assert_eq!(portal["read"]["link"], "/files/invoice-1042.pdf");
    assert!(
        portal["read"]["all"].as_str().unwrap().contains("Latest invoice"),
        "{portal}"
    );
    assert_eq!(portal["read"]["form"][0]["value"], "2026", "{portal}");
    let files = &portal["files"];
    assert_eq!(files["invoice"]["name"], "invoice-1042.pdf", "{files}");
    assert_eq!(files["invoice"]["size"], INVOICE.len(), "{files}");
    assert_eq!(files["invoice"]["type"], "application/pdf", "{files}");
    assert_eq!(files["page"]["type"], "image/png", "{files}");
    assert!(files["page"]["size"].as_u64().unwrap() > 500, "{files}");
    assert_eq!(files["printed"]["type"], "application/pdf", "{files}");
    assert!(files["printed"]["size"].as_u64().unwrap() > 500, "{files}");
    assert!(portal["pages"].as_u64().unwrap() >= 2, "{portal}");
    // The site was signed in to with what was typed - the secret from the credential - and the file was fetched
    // signed in as the page was.
    let log = seen.lock().unwrap().clone();
    assert!(
        log.iter().any(|l| l.starts_with("POST /login")
            && l.ends_with(&format!("email=ada%40example.com&password={PASS}"))),
        "{log:?}"
    );
    assert!(
        log.iter()
            .any(|l| l.starts_with("GET /files/invoice-1042.pdf | session=abc")),
        "{log:?}"
    );
    // The secret is in no record.
    assert!(!record.to_json().to_string().contains(PASS));

    // A profile of its own each time: the next step is not signed in, and is sent to the sign-in page.
    let again = "name: again\nsteps:\n  - name: page\n    browser: { url: '{{ value.site }}/invoices', actions: [ { text: all } ] }\n";
    let record = go(again, &json!({ "site": site }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let page = result(&record, "page");
    assert_eq!(page["url"], format!("{site}/login"), "{page}");
    assert!(page["read"]["all"].as_str().unwrap().contains("Portal"));

    // A dialog is dismissed and said; an element that is not there, and one that does not come, fail plainly.
    let dialog = "name: d\nsteps:\n  - name: page\n    browser: { url: '{{ value.site }}/dialog', actions: [ { read: { name: after, selector: '#after' } } ] }\n";
    let page = result(&go(dialog, &json!({ "site": site }), &effects), "page");
    assert_eq!(page["dialogs"], json!(["Read this first"]), "{page}");
    assert_eq!(page["read"]["after"], "After the dialog");
    let missing = "name: m\nsteps:\n  - browser: { url: '{{ value.site }}/login', actions: [ { click: '#nothing' } ] }\n";
    let said = error(&go(missing, &json!({ "site": site }), &effects));
    assert!(
        said.contains("actions[0] (click): there is no element #nothing on the page"),
        "{said}"
    );
    let never = "name: n\nsteps:\n  - browser: { url: '{{ value.site }}/login', actions: [ { wait_for: { selector: '.invoices', timeout: 1s } } ] }\n";
    let said = error(&go(never, &json!({ "site": site }), &effects));
    assert!(
        said.contains("\".invoices\" did not come onto the page in 1s"),
        "{said}"
    );

    // This machine's own network is refused unless the installation allows it; so is what is not a web address.
    let guarded = live(Some(&chrome.address), false, None);
    let before = seen.lock().unwrap().len();
    let said = error(&go(again, &json!({ "site": site }), &guarded));
    assert!(said.contains("127.0.0.1 is on a private network"), "{said}");
    assert!(said.contains("--allow-private-network"), "{said}");
    assert_eq!(
        seen.lock().unwrap().len(),
        before,
        "nothing was asked of the site"
    );
    let file = "name: f\nsteps:\n  - browser: { url: 'file:///etc/hosts' }\n";
    let said = error(&go(file, &json!({}), &effects));
    assert!(
        said.contains("a page is opened by http or https, not file"),
        "{said}"
    );
}

/// A real browser, with a scripted model: each request to the model answered by the next answer given.
struct WithModel {
    live: Live,
    answers: Mutex<VecDeque<Json>>,
    asked: Mutex<Vec<Json>>,
}

impl Effects for WithModel {
    fn http<'a>(&'a self, r: HttpRequest) -> Pending<'a> {
        Box::pin(async move {
            let body: Json = r
                .body
                .as_ref()
                .and_then(|(_, b)| serde_json::from_slice(b).ok())
                .unwrap_or(Json::Null);
            self.asked.lock().unwrap().push(body);
            let next = self.answers.lock().unwrap().pop_front().unwrap();
            Ok(Value::from_json(
                &json!({ "status": 200, "headers": {}, "body": next }),
            ))
        })
    }

    fn write<'a>(&'a self, _: &'a str, _: Option<String>, _: String) -> Pending<'a> {
        Box::pin(async { Err("no topics here".to_owned()) })
    }

    fn file<'a>(&'a self, _: &'a str) -> Pending<'a> {
        Box::pin(async { Err("no files here".to_owned()) })
    }

    fn credential(&self, name: &str) -> Result<Credential, String> {
        if name == "model" {
            return Ok(Credential {
                kind: "ai".to_owned(),
                fields: BTreeMap::from([
                    ("base_url".to_owned(), "https://models.example.com/v1".to_owned()),
                    ("api_key".to_owned(), "stand-in-key".to_owned()),
                    ("model".to_owned(), "small-1".to_owned()),
                ]),
            });
        }
        self.live.credential(name)
    }

    fn browser(&self) -> Reach<'_> {
        self.live.browser()
    }

    fn approve<'a>(&'a self, ask: Ask) -> Pending<'a> {
        self.live.approve(ask)
    }
}

fn calls(id: &str, arguments: &Json) -> Json {
    json!({ "choices": [{ "message": { "role": "assistant", "content": null, "tool_calls": [
        { "id": id, "type": "function", "function": { "name": "portal", "arguments": arguments.to_string() } }
    ] } }], "usage": { "prompt_tokens": 10, "completion_tokens": 5 } })
}

fn says(text: &str) -> Json {
    json!({ "choices": [{ "message": { "role": "assistant", "content": text } }],
            "usage": { "prompt_tokens": 10, "completion_tokens": 5 } })
}

fn agent(settings: &str) -> String {
    format!(
        "name: Reader\nsteps:\n  - name: helper\n    agent:\n      credential: model\n      input: \"{{{{ value.text }}}}\"\n      \
         tools:\n        - name: portal\n          description: The customer portal, in a browser.\n          browse: {settings}\n"
    )
}

#[test]
fn an_agent_reads_the_page_as_numbered_elements_and_acts_by_number_a_person_approving_what_sends_a_form() {
    let Some(chrome) = chrome() else {
        println!("passed by: no Chrome or Chromium on this machine");
        return;
    };
    let (site, seen) = site();
    let people = Arc::new(People::default());
    let with = |answers: Vec<Json>| WithModel {
        live: live(Some(&chrome.address), true, Some(&people)),
        answers: Mutex::new(answers.into()),
        asked: Mutex::new(Vec::new()),
    };
    let signs_in = vec![
        calls("c1", &json!({ "action": "read" })),
        calls(
            "c2",
            &json!({ "action": "type", "element": 1, "text": "ada@example.com" }),
        ),
        calls(
            "c3",
            &json!({ "action": "type", "element": 2, "secret": "password" }),
        ),
        calls("c4", &json!({ "action": "click", "element": 3 })),
        calls("c5", &json!({ "action": "click", "element": 3 })),
        says("The total due is 1,250.00."),
    ];
    // A person refuses the first click that would send the form, and approves the second.
    people.answers.lock().unwrap().extend([false, true]);
    let effects = with(signs_in);
    let workflow = agent(&format!(
        "{{ start: \"{site}/login\", approve: submit, secrets: {{ password: portal.password }} }}"
    ));
    let record = go(&workflow, &json!({ "text": "What is the total due?" }), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let helper = result(&record, "helper");
    let made = helper["calls"].as_array().unwrap_or_else(|| panic!("{helper}"));
    assert_eq!(made.len(), 5, "{helper}");
    // What the model was shown: the page's text, and what can be acted on, numbered.
    let sent = effects.asked.lock().unwrap().clone();
    let first_view = sent[1].to_string();
    for shown in [
        "Sign in",
        "[1] email field",
        "[2] password field",
        "[3] button",
        "actions_left",
    ] {
        assert!(first_view.contains(shown), "{shown}: {first_view}");
    }
    // The form was sent once, after the approval, with the secret the model never read.
    let asked = people.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 2, "only what sends a form is asked about: {asked:?}");
    assert_eq!(asked[0].what, "click [3] button \"Sign in\"");
    assert_eq!(asked[0].place, format!("{site}/login"));
    assert_eq!(
        (asked[0].kind.as_str(), asked[0].tool.as_str()),
        ("browse", "portal")
    );
    assert!(
        made[3]["error"]
            .as_str()
            .unwrap()
            .contains("a person refused this action"),
        "{helper}"
    );
    let log = seen.lock().unwrap().clone();
    assert_eq!(
        log.iter().filter(|l| l.starts_with("POST /login")).count(),
        1,
        "{log:?}"
    );
    assert!(
        log.iter()
            .any(|l| l.ends_with(&format!("email=ada%40example.com&password={PASS}"))),
        "{log:?}"
    );
    assert!(
        !sent.iter().any(|s| s.to_string().contains(PASS)),
        "the model never reads the secret"
    );
    assert!(
        !record.to_json().to_string().contains(PASS),
        "nor does the record hold it"
    );
    let last_view = sent[5].to_string();
    assert!(
        last_view.contains("Total due: 1,250.00") && last_view.contains("Latest invoice"),
        "{last_view}"
    );

    // Its count of actions is its own; the hosts it names are the only ones it opens.
    let effects = with(vec![
        calls("c1", &json!({ "action": "read" })),
        calls("c2", &json!({ "action": "scroll", "direction": "down" })),
        calls("c3", &json!({ "action": "read" })),
        says("Done."),
    ]);
    let workflow = agent(&format!("{{ start: \"{site}/login\", max_actions: 2 }}"));
    let record = go(&workflow, &json!({ "text": "Look" }), &effects);
    let helper = result(&record, "helper");
    assert!(
        helper["calls"][2]["error"]
            .as_str()
            .unwrap()
            .contains("has done its 2 actions"),
        "{helper}"
    );
    let effects = with(vec![
        calls("c1", &json!({ "action": "read" })),
        says("Could not."),
    ]);
    let workflow = agent(&format!(
        "{{ start: \"{site}/login\", hosts: [portal.example.com] }}"
    ));
    let record = go(&workflow, &json!({ "text": "Look" }), &effects);
    let helper = result(&record, "helper");
    assert!(
        helper["calls"][0]["error"]
            .as_str()
            .unwrap()
            .contains("127.0.0.1 is not one of the hosts this browser may open"),
        "{helper}"
    );
}

const PAGE: &str = "name: page\nsteps:\n  - name: page\n    browser:\n      url: http://93.184.215.14/prices\n      timeout: 3s\n      actions:\n        - read: { name: price, selector: '.price' }\n        - screenshot: shot\n";

#[test]
fn the_step_speaks_devtools_holds_back_private_addresses_and_throws_its_profile_away() {
    let (port, stand) = browser_support::browser();
    stand
        .lock()
        .unwrap()
        .scripts
        .push(("const pick".to_owned(), json!("42.00")));
    stand.lock().unwrap().page_requests = vec![
        "http://93.184.215.14/logo.png".to_owned(),
        "http://169.254.169.254/latest/meta-data".to_owned(),
    ];
    // The admin gave the browser's address alone: the browser is asked where its connection is.
    let effects = live(Some(&format!("ws://127.0.0.1:{port}")), false, None);
    let record = go(PAGE, &json!({}), &effects);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let page = result(&record, "page");
    assert_eq!(page["read"]["price"], "42.00");
    assert_eq!(page["url"], "http://93.184.215.14/prices");
    assert_eq!(page["files"]["shot"]["type"], "image/png", "{page}");
    assert_eq!(
        page["blocked_requests"], 1,
        "the request to a link-local address was held back: {page}"
    );
    {
        let s = stand.lock().unwrap();
        // A profile of its own, thrown away at the end; every request asked leave.
        assert_eq!(s.sent("Target.createBrowserContext")[0]["disposeOnDetach"], true);
        assert_eq!(s.sent("Target.createTarget")[0]["browserContextId"], "context-1");
        assert_eq!(
            s.sent("Target.disposeBrowserContext")[0]["browserContextId"],
            "context-1"
        );
        assert_eq!(s.sent("Fetch.enable").len(), 1);
        assert_eq!(s.sent("Fetch.continueRequest").len(), 2);
        assert_eq!(s.sent("Fetch.failRequest").len(), 1);
        // A value is given to a fixed script as JSON, never written into it.
        let script = s
            .sent("Runtime.evaluate")
            .iter()
            .map(|p| p["expression"].as_str().unwrap().to_owned())
            .find(|e| e.contains("const pick"))
            .unwrap();
        assert!(
            script.ends_with("\"selector\":\".price\"})") || script.contains("\"selector\":\".price\""),
            "{script}"
        );
    }

    // A page whose answer came from a private address, whatever its name looked like here: refused.
    stand.lock().unwrap().answered_from = "10.0.0.5".to_owned();
    stand.lock().unwrap().commands.clear();
    let said = error(&go(PAGE, &json!({}), &effects));
    assert!(said.contains("was answered from a private network"), "{said}");
    assert_eq!(
        stand.lock().unwrap().sent("Target.disposeBrowserContext").len(),
        1,
        "thrown away after a failure too"
    );
    stand.lock().unwrap().answered_from = "93.184.215.14".to_owned();

    // A page on a private address is never asked for; with the installation's leave it is.
    let local = PAGE.replace("93.184.215.14", "192.168.1.10");
    stand.lock().unwrap().commands.clear();
    let said = error(&go(&local, &json!({}), &effects));
    assert!(said.contains("192.168.1.10 is on a private network"), "{said}");
    assert!(stand.lock().unwrap().sent("Page.navigate").is_empty());
    let allowed = live(Some(&format!("ws://127.0.0.1:{port}")), true, None);
    stand.lock().unwrap().answered_from = "192.168.1.10".to_owned();
    let record = go(&local, &json!({}), &allowed);
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    assert_eq!(result(&record, "page")["blocked_requests"], 0);

    // A page that hangs ends at the step's time; a wrong address and no browser are said plainly.
    stand.lock().unwrap().hang = true;
    let started = std::time::Instant::now();
    let said = error(&go(PAGE, &json!({}), &allowed));
    assert!(said.contains("the browser step's time ran out"), "{said}");
    assert!(
        started.elapsed() < Duration::from_secs(8),
        "{:?}",
        started.elapsed()
    );
    let closed = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let said = error(&go(
        PAGE,
        &json!({}),
        &live(Some(&format!("ws://127.0.0.1:{closed}")), true, None),
    ));
    assert!(
        said.contains(&format!(
            "the browser at ws://127.0.0.1:{closed} cannot be reached"
        )),
        "{said}"
    );
    let said = error(&go(PAGE, &json!({}), &live(None, true, None)));
    assert!(
        said.contains("no browser is set up on this installation"),
        "{said}"
    );
    assert!(said.contains("--browser ws://"), "{said}");
}

#[test]
fn a_test_run_opens_nothing_and_the_settings_are_checked_when_the_workflow_is_read() {
    let workflow = "name: t\nsteps:\n  - name: shown\n    browser: { url: 'https://portal.example.com/{{ value.id }}', actions: [ { click: '#go' }, { text: all } ] }\n  - name: sampled\n    browser: { url: 'https://portal.example.com', sample: { read: { total: '12.00' } } }\n";
    let record = go(workflow, &json!({ "id": 7 }), &DryRun::default());
    assert_eq!(record.outcome, Outcome::Done, "{}", record.to_json());
    let shown = result(&record, "shown");
    assert_eq!(shown["test"], "not opened");
    assert_eq!(shown["url"], "https://portal.example.com/7");
    assert_eq!(shown["actions"], json!(["click", "text"]));
    assert_eq!(result(&record, "sampled")["read"]["total"], "12.00");
    for (step, why) in [
        ("browser: { actions: [ { click: '#a' } ] }", "the page to open"),
        (
            "browser: { url: 'https://a.example', actions: [ { hover: '#a' } ] }",
            "not an action",
        ),
        (
            "browser: { url: 'https://a.example', actions: [ { click: '#a', text: all } ] }",
            "one action",
        ),
        (
            "browser: { url: 'https://a.example', actions: [ { type: { into: '#a' } } ] }",
            "text (what is typed) or secret",
        ),
        (
            "browser: { url: 'https://a.example', actions: [ { type: { into: '#a', text: x, secret: p.q } } ] }",
            "one of them",
        ),
        (
            "browser: { url: 'https://a.example', actions: [ { press: F13 } ] }",
            "a key - Enter",
        ),
        (
            "browser: { url: 'https://a.example', actions: [ { text: a }, { pdf: a } ] }",
            "two actions keep their result as \"a\"",
        ),
        (
            "browser: { url: 'https://a.example', actions: [ { wait: 5m } ] }",
            "at most 30s",
        ),
        (
            "browser: { url: 'https://a.example', timeout: 1h }",
            "at most 600s",
        ),
        (
            "browser: { url: 'https://a.example', max_pages: 1000 }",
            "1 to 100",
        ),
        (
            "browser: { url: 'https://a.example', script: 'alert(1)' }",
            "not a setting here",
        ),
        (
            "agent: { credential: m, input: x, tools: [ { name: b, description: d, browse: { approve: maybe } } ] }",
            "none, submit",
        ),
        (
            "agent: { credential: m, input: x, tools: [ { name: b, description: d, browse: { hosts: ['a b'] } } ] }",
            "host names",
        ),
        (
            "agent: { credential: m, input: x, tools: [ { name: b, description: d, browse: {}, parameters: {} } ] }",
            "has its own",
        ),
    ] {
        let said = Workflow::parse(&format!("name: w\nsteps:\n  - {step}\n"))
            .err()
            .unwrap_or_else(|| panic!("read: {step}"));
        assert!(said.contains(why), "{step}: {said}");
    }
}
