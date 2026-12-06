// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! What is done with a page: opened, its elements found (by a CSS selector, by the text a person sees, or by the
//! number an agent was shown), clicked and typed into as a person would (the browser's own input events, so the
//! page's scripts see real ones), read, pictured, printed, and a file fetched as the page itself would fetch it.
//! A value never becomes script: every script here is fixed text, given its values as JSON.

use std::time::{Duration, Instant};

use base64::Engine as _;
use serde_json::{Value as Json, json};

use super::cdp::Cdp;

/// How long a page may take to load, and how often it is looked at while waited for.
const LOAD_TIME: Duration = Duration::from_secs(30);
const LOOK_EVERY: Duration = Duration::from_millis(150);
/// How much of a page's text is read, in characters; and the most elements one read gives.
pub(crate) const MAX_TEXT: usize = 200_000;
pub(crate) const MAX_READ: usize = 1_000;
/// The largest picture, PDF or fetched file, in bytes.
pub(crate) const MAX_FILE: usize = 20 * 1024 * 1024;

/// Finds one element: by the number it was shown under, a selector, or its text (the whole of it first, then a part).
const FIND: &str = r#"
const find = (q) => {
  if (q.number) return document.querySelector('[data-openduct-n="' + q.number + '"]');
  if (q.selector) return document.querySelector(q.selector);
  if (q.text) {
    const want = q.text.trim().toLowerCase();
    const all = document.querySelectorAll('a,button,input[type=submit],input[type=button],[role=button],[role=link],[role=tab],[role=menuitem],label,summary,option');
    let part = null;
    for (const e of all) {
      const t = (e.innerText || e.value || e.getAttribute('aria-label') || '').trim().toLowerCase();
      if (t === want) return e;
      if (!part && t.includes(want)) part = e;
    }
    return part;
  }
  return null;
};
const said = (e) => (e.getAttribute('aria-label') || e.innerText || (e.type !== 'password' && e.value) || e.placeholder || e.name || e.title || '').trim().replace(/\s+/g, ' ').slice(0, 80);
"#;

const POINT: &str = r#"
const e = find(q);
if (!e) return null;
e.scrollIntoView({ block: 'center', inline: 'center' });
const r = e.getBoundingClientRect();
const tag = e.tagName.toLowerCase();
return { x: r.left + r.width / 2, y: r.top + r.height / 2, tag, type: e.type || '', label: said(e),
  submits: !!(e.form || e.closest('form')) && (tag === 'button' ? e.type !== 'button' && e.type !== 'reset' : tag === 'input' && (e.type === 'submit' || e.type === 'image')),
  in_form: !!(e.form || e.closest('form')) };
"#;

const FOCUS: &str = r#"
const e = find(q);
if (!e) return null;
e.scrollIntoView({ block: 'center', inline: 'center' });
e.focus();
if (q.clear && e.select) e.select();
return { tag: e.tagName.toLowerCase(), type: e.type || '', label: said(e), in_form: !!(e.form || e.closest('form')) };
"#;

const SELECT: &str = r#"
const e = find(q);
if (!e || e.tagName !== 'SELECT') return 'none';
const o = [...e.options].find((o) => o.value === q.value || o.text.trim() === q.value);
if (!o) return 'option';
e.value = o.value;
e.dispatchEvent(new Event('input', { bubbles: true }));
e.dispatchEvent(new Event('change', { bubbles: true }));
return 'ok';
"#;

const READ: &str = r#"
const pick = (e) => {
  if (q.attribute) return e.getAttribute(q.attribute);
  if (e.type === 'password') return null;
  if (e.type === 'checkbox' || e.type === 'radio') return e.checked;
  if (e.tagName === 'INPUT' || e.tagName === 'SELECT' || e.tagName === 'TEXTAREA') return e.value;
  return (e.innerText || e.textContent || '').trim().slice(0, q.most);
};
if (q.all) return [...document.querySelectorAll(q.selector)].slice(0, q.limit).map(pick);
const e = document.querySelector(q.selector);
return e ? pick(e) : null;
"#;

const THERE: &str = r#"
if (q.selector) return !!document.querySelector(q.selector);
return (document.body ? document.body.innerText : '').includes(q.text);
"#;

const TEXT: &str = r#"
return { url: location.href, title: document.title, text: (document.body ? document.body.innerText : '').slice(0, q.most) };
"#;

const FIELDS: &str = r#"
return [...document.querySelectorAll('input,select,textarea')].filter((e) => e.type !== 'hidden').slice(0, q.limit).map((e) => ({
  name: e.name || e.id || '', type: e.type || e.tagName.toLowerCase(),
  label: (e.labels && e.labels[0] ? e.labels[0].innerText : e.getAttribute('aria-label') || e.placeholder || '').trim().slice(0, 80),
  value: e.type === 'password' ? null : (e.type === 'checkbox' || e.type === 'radio' ? e.checked : String(e.value).slice(0, 2000)),
}));
"#;

/// The page as an agent reads it: its text, and what can be acted on, each numbered.
const VIEW: &str = r#"
document.querySelectorAll('[data-openduct-n]').forEach((e) => e.removeAttribute('data-openduct-n'));
const seen = (e) => { const r = e.getBoundingClientRect(); const s = getComputedStyle(e); return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none'; };
const out = [];
let n = 0;
for (const e of document.querySelectorAll('a[href],button,input,select,textarea,[role=button],[role=link],[role=tab],[role=menuitem],summary')) {
  if (n >= q.limit) break;
  if (e.disabled || e.type === 'hidden' || !seen(e)) continue;
  n += 1;
  e.setAttribute('data-openduct-n', String(n));
  const tag = e.tagName.toLowerCase();
  const kind = tag === 'a' ? 'link' : tag === 'input' ? ((e.type || 'text') + ' field') : tag === 'select' ? 'choice' : tag === 'textarea' ? 'text area' : 'button';
  let line = '[' + n + '] ' + kind + ' "' + said(e) + '"';
  if (tag === 'select') line += ' options: ' + [...e.options].slice(0, 20).map((o) => o.text.trim().slice(0, 30)).join(' | ');
  if ((tag === 'input' || tag === 'textarea') && e.type !== 'password' && e.value && e.type !== 'submit' && e.type !== 'button') line += ' holds "' + String(e.value).slice(0, 40) + '"';
  if (e.type === 'checkbox' || e.type === 'radio') line += e.checked ? ' (checked)' : ' (not checked)';
  out.push(line);
}
return { url: location.href, title: document.title, text: (document.body ? document.body.innerText : '').replace(/\n{3,}/g, '\n\n').slice(0, q.most), elements: out };
"#;

const FETCH: &str = r#"
const e = q.selector ? document.querySelector(q.selector) : null;
const url = q.url || (e && (e.href || e.src));
if (!url) return { error: 'none' };
const r = await fetch(url, { credentials: 'include' });
if (Number(r.headers.get('content-length') || 0) > q.most) return { error: 'big' };
const b = new Uint8Array(await r.arrayBuffer());
if (b.length > q.most) return { error: 'big' };
let s = '';
for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
return { status: r.status, type: r.headers.get('content-type') || '', url: r.url, disposition: r.headers.get('content-disposition') || '', base64: btoa(s) };
"#;

/// How an element is found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Find {
    Selector(String),
    Text(String),
    Number(u64),
}

impl Find {
    fn json(&self) -> Json {
        match self {
            Self::Selector(s) => json!({ "selector": s }),
            Self::Text(t) => json!({ "text": t }),
            Self::Number(n) => json!({ "number": n }),
        }
    }

    pub(crate) fn shown(&self) -> String {
        match self {
            Self::Selector(s) => s.clone(),
            Self::Text(t) => format!("the one that says {t:?}"),
            Self::Number(n) => format!("[{n}]"),
        }
    }
}

/// An element found, as far as what it is matters before acting on it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Found {
    pub label: String,
    pub tag: String,
    /// Clicking it sends its form.
    pub submits: bool,
    x: f64,
    y: f64,
}

/// A key a step may press: its name, its code, what it types.
pub(crate) const KEYS: &[(&str, u32, &str)] = &[
    ("Enter", 13, "\r"),
    ("Tab", 9, ""),
    ("Escape", 27, ""),
    ("Backspace", 8, ""),
    ("Delete", 46, ""),
    ("Space", 32, " "),
    ("ArrowUp", 38, ""),
    ("ArrowDown", 40, ""),
    ("ArrowLeft", 37, ""),
    ("ArrowRight", 39, ""),
    ("PageUp", 33, ""),
    ("PageDown", 34, ""),
    ("Home", 36, ""),
    ("End", 35, ""),
];

impl Cdp {
    /// Runs one of this module's scripts on the page, `q` its values; a script's own failure is said.
    pub(crate) async fn script(&mut self, body: &str, q: &Json) -> Result<Json, String> {
        let expression = format!("(async (q) => {{ {FIND} {body} }})({q})");
        let answer = self
            .call(
                "Runtime.evaluate",
                json!({ "expression": expression, "awaitPromise": true, "returnByValue": true, "userGesture": true }),
            )
            .await?;
        if let Some(thrown) = answer.get("exceptionDetails") {
            let said: String = thrown
                .pointer("/exception/description")
                .or_else(|| thrown.get("text"))
                .and_then(Json::as_str)
                .unwrap_or("it failed")
                .lines()
                .next()
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect();
            return Err(format!("the page could not be read: {said}"));
        }
        Ok(answer.pointer("/result/value").cloned().unwrap_or(Json::Null))
    }

    /// Waits until the page is loaded (a page that changes while looked at is looked at again).
    pub(crate) async fn loaded(&mut self) -> Result<(), String> {
        let until = Instant::now() + LOAD_TIME;
        loop {
            self.idle(LOOK_EVERY).await?;
            let state = self
                .call(
                    "Runtime.evaluate",
                    json!({ "expression": "document.readyState", "returnByValue": true }),
                )
                .await;
            match state {
                Ok(answer) if answer.pointer("/result/value").and_then(Json::as_str) == Some("complete") => {
                    return Ok(());
                }
                // Between two pages there is nothing to ask: looked at again.
                Ok(_) => {}
                Err(why) if why.starts_with("the browser could not do") => {}
                Err(why) => return Err(why),
            }
            if Instant::now() >= until {
                return Err(format!(
                    "the page did not finish loading in {}s",
                    LOAD_TIME.as_secs()
                ));
            }
        }
    }

    /// Opens `url` in the page.
    pub(crate) async fn open_page(&mut self, url: &str) -> Result<(), String> {
        self.guard.allows(url, true).await?;
        let answer = self.call("Page.navigate", json!({ "url": url })).await?;
        if let Some(why) = answer
            .get("errorText")
            .and_then(Json::as_str)
            .filter(|w| !w.is_empty())
        {
            // A page that is a download, or one the browser gave up on.
            self.idle(Duration::from_millis(50)).await?;
            let shown: String = url.chars().take(200).collect();
            return Err(format!("{shown} could not be opened: {why}"));
        }
        self.loaded().await
    }

    async fn found(&mut self, body: &str, find: &Find, more: Json) -> Result<Json, String> {
        let mut q = find.json();
        if let (Some(q), Some(more)) = (q.as_object_mut(), more.as_object()) {
            q.extend(more.clone());
        }
        let found = self.script(body, &q).await?;
        if found.is_null() {
            return Err(format!("there is no element {} on the page", find.shown()));
        }
        Ok(found)
    }

    /// The element, brought into view: where it is and what it is.
    pub(crate) async fn point(&mut self, find: &Find) -> Result<Found, String> {
        let at = self.found(POINT, find, json!({})).await?;
        Ok(Found {
            label: at
                .get("label")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            tag: at
                .get("tag")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            submits: at.get("submits").and_then(Json::as_bool).unwrap_or(false),
            x: at.get("x").and_then(Json::as_f64).unwrap_or(0.0),
            y: at.get("y").and_then(Json::as_f64).unwrap_or(0.0),
        })
    }

    /// Clicks where `found` is, as a mouse does, and waits for what the click loads.
    pub(crate) async fn click(&mut self, found: &Found) -> Result<(), String> {
        for (kind, buttons) in [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)] {
            self.call(
                "Input.dispatchMouseEvent",
                json!({ "type": kind, "x": found.x, "y": found.y, "button": if kind == "mouseMoved" { "none" } else { "left" },
                        "buttons": buttons, "clickCount": 1 }),
            )
            .await?;
        }
        self.loaded().await
    }

    /// Puts the cursor into the element (its text selected when `clear`), and types `text` as a keyboard does.
    pub(crate) async fn type_into(&mut self, find: &Find, text: &str, clear: bool) -> Result<Found, String> {
        let at = self.found(FOCUS, find, json!({ "clear": clear })).await?;
        if clear && text.is_empty() {
            self.press("Backspace").await?;
        } else {
            self.call("Input.insertText", json!({ "text": text })).await?;
        }
        Ok(Found {
            label: at
                .get("label")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            tag: at
                .get("tag")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
            ..Found::default()
        })
    }

    /// Chooses the option of a choice whose value or text is `value`.
    pub(crate) async fn choose(&mut self, find: &Find, value: &str) -> Result<(), String> {
        let mut q = find.json();
        if let Some(q) = q.as_object_mut() {
            q.insert("value".to_owned(), json!(value));
        }
        match self.script(SELECT, &q).await?.as_str() {
            Some("ok") => Ok(()),
            Some("option") => Err(format!("{} has no option {value:?}", find.shown())),
            _ => Err(format!("there is no choice {} on the page", find.shown())),
        }
    }

    /// Presses one of [`KEYS`], and waits for what it loads.
    pub(crate) async fn press(&mut self, key: &str) -> Result<(), String> {
        let (name, code, text) = KEYS
            .iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(key))
            .ok_or_else(|| format!("{key:?} is not a key a step presses"))?;
        let shown = if *name == "Space" { " " } else { name };
        for kind in ["keyDown", "keyUp"] {
            let mut event = json!({ "type": kind, "key": shown, "code": name, "windowsVirtualKeyCode": code,
                                    "nativeVirtualKeyCode": code });
            if let (true, false, Some(fields)) = (kind == "keyDown", text.is_empty(), event.as_object_mut()) {
                fields.insert("text".to_owned(), json!(text));
            }
            self.call("Input.dispatchKeyEvent", event).await?;
        }
        self.loaded().await
    }

    /// Scrolls to an element, or down (up, when less than 0) by so many pixels.
    pub(crate) async fn scroll(&mut self, to: Option<&Find>, by: i64) -> Result<(), String> {
        match to {
            Some(find) => self.point(find).await.map(drop),
            None => self
                .script("window.scrollBy(0, q.by); return true;", &json!({ "by": by }))
                .await
                .map(drop),
        }
    }

    /// Waits until an element (`selector`) or a text is on the page.
    pub(crate) async fn wait_for(&mut self, q: &Json, wait: Duration) -> Result<(), String> {
        let until = Instant::now() + wait;
        loop {
            // A page between two pages cannot be asked: looked at again.
            if let Ok(there) = self.script(THERE, q).await
                && there.as_bool() == Some(true)
            {
                return Ok(());
            }
            if Instant::now() >= until {
                let what = q
                    .get("selector")
                    .or_else(|| q.get("text"))
                    .and_then(Json::as_str)
                    .unwrap_or_default();
                return Err(format!(
                    "{what:?} did not come onto the page in {}s",
                    wait.as_secs()
                ));
            }
            self.idle(LOOK_EVERY).await?;
        }
    }

    pub(crate) async fn read(
        &mut self,
        selector: &str,
        attribute: Option<&str>,
        all: bool,
    ) -> Result<Json, String> {
        self.script(
            READ,
            &json!({ "selector": selector, "attribute": attribute, "all": all, "limit": MAX_READ, "most": MAX_TEXT }),
        )
        .await
    }

    /// The page's address, title and text.
    pub(crate) async fn text(&mut self, most: usize) -> Result<Json, String> {
        self.script(TEXT, &json!({ "most": most })).await
    }

    pub(crate) async fn fields(&mut self) -> Result<Json, String> {
        self.script(FIELDS, &json!({ "limit": 200 })).await
    }

    /// The page as an agent reads it.
    pub(crate) async fn view(&mut self, most: usize, limit: usize) -> Result<Json, String> {
        self.script(VIEW, &json!({ "most": most, "limit": limit })).await
    }

    fn bytes(what: &str, answer: &Json, field: &str) -> Result<Vec<u8>, String> {
        let data = answer.get(field).and_then(Json::as_str).unwrap_or_default();
        if data.len() / 4 * 3 > MAX_FILE {
            return Err(format!("{what} is more than {} MB", MAX_FILE / (1024 * 1024)));
        }
        base64::engine::general_purpose::STANDARD
            .decode(data)
            .map_err(|_| format!("the browser gave {what} in a form that does not read"))
    }

    /// A picture of the page (PNG): what shows, or the whole of it.
    pub(crate) async fn screenshot(&mut self, full: bool) -> Result<Vec<u8>, String> {
        let answer = self
            .call(
                "Page.captureScreenshot",
                json!({ "format": "png", "captureBeyondViewport": full }),
            )
            .await?;
        Self::bytes("the picture", &answer, "data")
    }

    /// The page as a PDF, as the browser prints it.
    pub(crate) async fn pdf(&mut self) -> Result<Vec<u8>, String> {
        let answer = self
            .call("Page.printToPDF", json!({ "printBackground": true }))
            .await
            .map_err(|e| format!("{e} (a PDF is made by a browser run headless)"))?;
        Self::bytes("the PDF", &answer, "data")
    }

    /// A file fetched as the page would fetch it, signed in as the page is: the link's (or the address's) bytes,
    /// their type, and a name for them.
    pub(crate) async fn fetch(
        &mut self,
        selector: Option<&str>,
        url: Option<&str>,
    ) -> Result<(Vec<u8>, String, String), String> {
        if let Some(url) = url {
            self.guard.allows(url, false).await?;
        }
        let answer = self
            .script(
                FETCH,
                &json!({ "selector": selector, "url": url, "most": MAX_FILE }),
            )
            .await
            .map_err(|e| {
                format!("the file could not be fetched ({e}): a link to another site may not allow it")
            })?;
        match answer.get("error").and_then(Json::as_str) {
            Some("none") => return Err("there is no link to fetch on the page".to_owned()),
            Some(_) => return Err(format!("the file is more than {} MB", MAX_FILE / (1024 * 1024))),
            None => {}
        }
        let status = answer.get("status").and_then(Json::as_u64).unwrap_or(0);
        if !(200..300).contains(&status) {
            return Err(format!("the file's address answered {status}"));
        }
        let bytes = Self::bytes("the file", &answer, "base64")?;
        let kind = answer.get("type").and_then(Json::as_str).unwrap_or_default();
        let kind = kind.split(';').next().unwrap_or_default().trim().to_owned();
        let disposition = answer
            .get("disposition")
            .and_then(Json::as_str)
            .unwrap_or_default();
        let named = disposition
            .split(';')
            .filter_map(|p| p.trim().strip_prefix("filename="))
            .map(|n| n.trim_matches('"').to_owned())
            .next();
        let from_url = answer
            .get("url")
            .and_then(Json::as_str)
            .and_then(|u| u.split(['?', '#']).next())
            .and_then(|u| u.rsplit('/').next())
            .filter(|n| !n.is_empty())
            .map(str::to_owned);
        Ok((
            bytes,
            kind,
            named.or(from_url).unwrap_or_else(|| "download".to_owned()),
        ))
    }

    /// One page back.
    pub(crate) async fn back(&mut self) -> Result<(), String> {
        self.script("history.back(); return true;", &json!({})).await?;
        self.loaded().await
    }
}
