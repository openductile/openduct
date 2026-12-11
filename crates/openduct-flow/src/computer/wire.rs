// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! How a model that works a computer is asked and answered, in each provider's own form - written from the
//! providers' published API descriptions, and read into one set of actions ([`Action`]):
//!
//! - **Anthropic's Messages API, the computer toolset** (`computer_toolset_20260801`): the tools list holds the
//!   toolset alone; the model answers with `tool_use` blocks named for the action (`left_click`, `type`, ...) with
//!   `toolset_name: "computer"`; each gets a `tool_result` that names the toolset too, a picture for `screenshot`
//!   and `zoom`.
//! - **Anthropic's earlier computer tools** (`computer_20251124`, `computer_20250124`): one tool named `computer`
//!   with the display's size, the action in `input.action`, and a beta header.
//! - **OpenAI's Responses API** (`{"type": "computer"}`): the model answers with `computer_call` items holding
//!   actions; each call gets a `computer_call_output` with a picture, the next request naming the last response.
//!
//! A place the model names is in the picture it was sent; the caller turns it into the desktop's.

use base64::Engine as _;
use serde_json::{Value as Json, json};

use crate::apps::Credential;
use crate::run::HttpRequest;

/// The form a model is spoken to in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Anthropic's computer toolset.
    Toolset,
    /// One of Anthropic's earlier computer tools: its type, and the beta header it needs.
    Tool(&'static str, &'static str),
    /// OpenAI's Responses API.
    Responses,
}

pub(crate) const TOOLSET: &str = "computer_toolset_20260801";
const EARLIER: &[(&str, &str)] = &[
    ("computer_20251124", "computer-use-2025-11-24"),
    ("computer_20250124", "computer-use-2025-01-24"),
];

impl Format {
    /// The form for a credential (its `api`) and the tool the step names (`tool`); none named: the newest.
    pub(crate) fn of(messages_api: bool, tool: Option<&str>) -> Result<Self, String> {
        match (messages_api, tool) {
            (false, None | Some("computer")) => Ok(Self::Responses),
            (true, None) => Ok(Self::Toolset),
            (true, Some(t)) if t == TOOLSET => Ok(Self::Toolset),
            (true, Some(t)) => EARLIER
                .iter()
                .find(|(name, _)| *name == t)
                .map(|(name, beta)| Self::Tool(name, beta))
                .ok_or_else(|| {
                    format!("tool: {TOOLSET}, computer_20251124 or computer_20250124 - whichever the model takes")
                }),
            (false, Some(_)) => Err(
                "tool: the credential's API takes the tool called computer (a messages API credential takes the \
                 others)"
                    .to_owned(),
            ),
        }
    }
}

/// One thing the model asks to be done. Places are in the picture the model was sent.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Screenshot,
    /// A click: where (none: where the pointer is), which button, how many times, and keys held meanwhile.
    Click {
        at: Option<(i64, i64)>,
        button: u8,
        times: u8,
        held: Vec<String>,
    },
    Move((i64, i64)),
    /// The left button held along a path.
    Drag(Vec<(i64, i64)>),
    /// The left button pressed, or let go.
    Button(bool),
    Type(String),
    /// A key or a combination (`ctrl+s`), so many times.
    Key(String, u32),
    /// A combination held for so many seconds.
    Hold(String, f64),
    /// The wheel: where, and how many clicks right and down (left and up below 0).
    Scroll {
        at: Option<(i64, i64)>,
        right: i64,
        down: i64,
    },
    Wait(f64),
    /// Where the pointer is: answered in words.
    Cursor,
    /// A part of the picture, larger: its corners.
    Zoom([i64; 4]),
    /// An action this side does not have: the model is told so.
    Unknown(String),
}

impl Action {
    /// Whether it changes anything on the desktop (the others only look or wait).
    pub(crate) fn acts(&self) -> bool {
        !matches!(
            self,
            Self::Screenshot | Self::Wait(_) | Self::Cursor | Self::Zoom(_) | Self::Unknown(_)
        )
    }

    /// The action in a few words, for a record and for a person asked to approve it.
    pub(crate) fn shown(&self) -> String {
        let place = |at: &Option<(i64, i64)>| at.map_or_else(String::new, |(x, y)| format!(" at {x},{y}"));
        match self {
            Self::Screenshot => "look at the screen".to_owned(),
            Self::Click {
                at,
                button,
                times,
                held,
            } => format!(
                "{}{}click{}{}",
                match times {
                    2 => "double ",
                    3 => "triple ",
                    _ => "",
                },
                match *button {
                    super::rfb::RIGHT => "right ",
                    super::rfb::MIDDLE => "middle ",
                    _ => "",
                },
                place(at),
                if held.is_empty() {
                    String::new()
                } else {
                    format!(" holding {}", held.join("+"))
                }
            ),
            Self::Move((x, y)) => format!("move the pointer to {x},{y}"),
            Self::Drag(path) => match (path.first(), path.last()) {
                (Some(a), Some(b)) => format!("drag from {},{} to {},{}", a.0, a.1, b.0, b.1),
                _ => "drag".to_owned(),
            },
            Self::Button(true) => "press the left button".to_owned(),
            Self::Button(false) => "let go of the left button".to_owned(),
            Self::Type(text) => format!("type {:?}", text.chars().take(200).collect::<String>()),
            Self::Key(keys, 1) => format!("press {keys}"),
            Self::Key(keys, times) => format!("press {keys} {times} times"),
            Self::Hold(keys, seconds) => format!("hold {keys} for {seconds}s"),
            Self::Scroll { at, right, down } => format!("scroll {right} right, {down} down{}", place(at)),
            Self::Wait(seconds) => format!("wait {seconds}s"),
            Self::Cursor => "ask where the pointer is".to_owned(),
            Self::Zoom(_) => "look closer at a part of the screen".to_owned(),
            Self::Unknown(name) => format!("{name} (not an action OpenDuct has)"),
        }
    }
}

/// One call of the model's: its id, and what it asks (several things, in OpenAI's form).
#[derive(Debug, Clone)]
pub struct Call {
    pub id: String,
    pub actions: Vec<Action>,
    /// Checks the provider wants a person to acknowledge before the call is done (OpenAI's).
    pub safety: Vec<Json>,
}

/// One answer of the model's.
#[derive(Debug, Clone, Default)]
pub struct Turn {
    pub text: String,
    pub calls: Vec<Call>,
    pub tokens_in: u64,
    pub tokens_out: u64,
}

/// What a call is answered with.
#[derive(Debug, Clone)]
pub enum Outcome {
    /// A picture (PNG) of the desktop after it.
    Picture(Vec<u8>),
    Text(String),
    Failed(String),
}

/// The conversation with the model, kept in the provider's form.
#[derive(Debug)]
pub struct Talk {
    pub format: Format,
    model: String,
    instructions: String,
    max_tokens: u64,
    /// The size of the pictures sent.
    shown: (u32, u32),
    /// Anthropic's: every message so far.
    messages: Vec<Json>,
    /// OpenAI's: what the next request holds, and the response it follows.
    input: Vec<Json>,
    previous: Option<String>,
}

fn pair(v: Option<&Json>) -> Option<(i64, i64)> {
    let list = v?.as_array()?;
    Some((list.first()?.as_f64()? as i64, list.get(1)?.as_f64()? as i64))
}

fn xy(v: &Json) -> Option<(i64, i64)> {
    Some((v.get("x")?.as_f64()? as i64, v.get("y")?.as_f64()? as i64))
}

fn held(text: Option<&Json>) -> Vec<String> {
    text.and_then(Json::as_str)
        .map(|t| {
            t.split('+')
                .map(|k| k.trim().to_owned())
                .filter(|k| !k.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// An action as Anthropic's tools name it, with its input.
fn anthropic_action(name: &str, input: &Json) -> Action {
    let text = |field: &str| {
        input
            .get(field)
            .and_then(Json::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let click = |button: u8, times: u8| Action::Click {
        at: pair(input.get("coordinate")),
        button,
        times,
        held: held(input.get("text")),
    };
    match name {
        "screenshot" => Action::Screenshot,
        "left_click" => click(super::rfb::LEFT, 1),
        "right_click" => click(super::rfb::RIGHT, 1),
        "middle_click" => click(super::rfb::MIDDLE, 1),
        "double_click" => click(super::rfb::LEFT, 2),
        "triple_click" => click(super::rfb::LEFT, 3),
        "mouse_move" => pair(input.get("coordinate")).map_or(
            Action::Unknown("mouse_move without a place".to_owned()),
            Action::Move,
        ),
        "left_click_drag" => match (pair(input.get("start_coordinate")), pair(input.get("coordinate"))) {
            (Some(from), Some(to)) => Action::Drag(vec![from, to]),
            _ => Action::Unknown("left_click_drag without its places".to_owned()),
        },
        "left_mouse_down" => Action::Button(true),
        "left_mouse_up" => Action::Button(false),
        "type" => Action::Type(text("text")),
        "key" => Action::Key(
            text("text"),
            u32::try_from(
                input
                    .get("repeat")
                    .and_then(Json::as_u64)
                    .unwrap_or(1)
                    .clamp(1, 100),
            )
            .unwrap_or(1),
        ),
        "hold_key" => Action::Hold(
            text("text"),
            input.get("duration").and_then(Json::as_f64).unwrap_or(1.0),
        ),
        "scroll" => {
            let amount = input.get("scroll_amount").and_then(Json::as_f64).unwrap_or(3.0) as i64;
            let (right, down) = match input.get("scroll_direction").and_then(Json::as_str) {
                Some("up") => (0, -amount),
                Some("left") => (-amount, 0),
                Some("right") => (amount, 0),
                _ => (0, amount),
            };
            Action::Scroll {
                at: pair(input.get("coordinate")),
                right,
                down,
            }
        }
        "wait" => Action::Wait(input.get("duration").and_then(Json::as_f64).unwrap_or(1.0)),
        "cursor_position" => Action::Cursor,
        "zoom" => match input.get("region").and_then(Json::as_array).map(Vec::as_slice) {
            Some([a, b, c, d]) => Action::Zoom([
                a.as_f64().unwrap_or(0.0) as i64,
                b.as_f64().unwrap_or(0.0) as i64,
                c.as_f64().unwrap_or(0.0) as i64,
                d.as_f64().unwrap_or(0.0) as i64,
            ]),
            _ => Action::Unknown("zoom without a region".to_owned()),
        },
        other => Action::Unknown(other.chars().take(60).collect()),
    }
}

/// An action as OpenAI's computer calls name it.
fn responses_action(action: &Json) -> Action {
    let kind = action.get("type").and_then(Json::as_str).unwrap_or_default();
    let keys = |field: &str| -> Vec<String> {
        action
            .get(field)
            .and_then(Json::as_array)
            .map(|k| k.iter().filter_map(Json::as_str).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    match kind {
        "screenshot" => Action::Screenshot,
        "click" | "double_click" => Action::Click {
            at: xy(action),
            button: match action.get("button").and_then(Json::as_str) {
                Some("right") => super::rfb::RIGHT,
                Some("wheel" | "middle") => super::rfb::MIDDLE,
                _ => super::rfb::LEFT,
            },
            times: if kind == "double_click" { 2 } else { 1 },
            held: keys("keys"),
        },
        "move" => xy(action).map_or(Action::Unknown("move without a place".to_owned()), Action::Move),
        "drag" => {
            let path: Vec<(i64, i64)> = action
                .get("path")
                .and_then(Json::as_array)
                .map(|p| p.iter().filter_map(xy).take(200).collect())
                .unwrap_or_default();
            if path.len() < 2 {
                Action::Unknown("drag without a path".to_owned())
            } else {
                Action::Drag(path)
            }
        }
        "type" => Action::Type(
            action
                .get("text")
                .and_then(Json::as_str)
                .unwrap_or_default()
                .to_owned(),
        ),
        "keypress" => Action::Key(keys("keys").join("+"), 1),
        "scroll" => Action::Scroll {
            at: xy(action),
            // Pixels, in this form: a wheel's click is taken as 100 of them.
            right: (action.get("scroll_x").and_then(Json::as_f64).unwrap_or(0.0) / 100.0).round() as i64,
            down: (action.get("scroll_y").and_then(Json::as_f64).unwrap_or(0.0) / 100.0).round() as i64,
        },
        "wait" => Action::Wait(1.0),
        other => Action::Unknown(other.chars().take(60).collect()),
    }
}

fn image(png: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(png)
}

impl Talk {
    /// A conversation that starts with the task.
    pub(crate) fn new(
        format: Format,
        model: &str,
        instructions: &str,
        task: &str,
        max_tokens: u64,
        shown: (u32, u32),
    ) -> Self {
        let mut talk = Self {
            format,
            model: model.to_owned(),
            instructions: instructions.to_owned(),
            max_tokens,
            shown,
            messages: Vec::new(),
            input: Vec::new(),
            previous: None,
        };
        match format {
            Format::Responses => talk
                .input
                .push(json!({ "role": "user", "content": [{ "type": "input_text", "text": task }] })),
            _ => talk
                .messages
                .push(json!({ "role": "user", "content": [{ "type": "text", "text": task }] })),
        }
        talk
    }

    /// The next request to the model.
    pub(crate) fn request(
        &self,
        credential: &Credential,
        timeout: std::time::Duration,
    ) -> Result<HttpRequest, String> {
        let base = crate::ai::base(credential)?;
        let mut headers = crate::ai::headers(credential)?;
        let (path, body) = match self.format {
            Format::Responses => {
                let mut body = json!({
                    "model": self.model, "tools": [{ "type": "computer" }], "input": self.input,
                    "max_output_tokens": self.max_tokens,
                });
                if let Some(fields) = body.as_object_mut() {
                    if let Some(previous) = &self.previous {
                        fields.insert("previous_response_id".to_owned(), json!(previous));
                    }
                    if !self.instructions.trim().is_empty() {
                        fields.insert("instructions".to_owned(), json!(self.instructions));
                    }
                }
                ("/responses", body)
            }
            Format::Toolset | Format::Tool(..) => {
                let tool = match self.format {
                    Format::Tool(kind, beta) => {
                        headers.push(("anthropic-beta".to_owned(), beta.to_owned()));
                        json!({ "type": kind, "name": "computer", "display_width_px": self.shown.0,
                                "display_height_px": self.shown.1 })
                    }
                    _ => json!({ "type": TOOLSET }),
                };
                let mut body = json!({
                    "model": self.model, "max_tokens": self.max_tokens, "tools": [tool], "messages": self.messages,
                });
                if let (false, Some(fields)) = (self.instructions.trim().is_empty(), body.as_object_mut()) {
                    fields.insert("system".to_owned(), json!(self.instructions));
                }
                ("/messages", body)
            }
        };
        Ok(HttpRequest {
            read: true,
            method: "POST".to_owned(),
            url: format!("{base}{path}"),
            headers,
            query: Vec::new(),
            body: Some(("application/json".to_owned(), body.to_string().into_bytes())),
            timeout,
        })
    }

    /// Reads the model's answer (the body of its API's), and keeps it as the conversation goes on.
    pub(crate) fn answer(&mut self, body: &Json) -> Result<Turn, String> {
        if let Some(error) = body.get("error").filter(|e| !e.is_null()) {
            let said = error.get("message").and_then(Json::as_str).unwrap_or("it failed");
            return Err(format!(
                "the model's API refused: {}",
                said.chars().take(400).collect::<String>()
            ));
        }
        let usage = |field: &str| {
            body.pointer(&format!("/usage/{field}"))
                .and_then(Json::as_u64)
                .unwrap_or(0)
        };
        // The messages shape reports what it read from its cache beside `input_tokens`; the responses shape within.
        let tokens_in = match self.format {
            Format::Responses => usage("input_tokens"),
            Format::Toolset | Format::Tool(..) => body
                .get("usage")
                .and_then(crate::ai::messages_tokens_in)
                .unwrap_or(0),
        };
        let mut turn = Turn {
            tokens_in,
            tokens_out: usage("output_tokens"),
            ..Turn::default()
        };
        match self.format {
            Format::Responses => {
                let items = body
                    .get("output")
                    .and_then(Json::as_array)
                    .ok_or("the model's answer has no output")?;
                for item in items {
                    match item.get("type").and_then(Json::as_str) {
                        Some("message") => {
                            for part in item.get("content").and_then(Json::as_array).into_iter().flatten() {
                                if let Some(text) = part.get("text").and_then(Json::as_str) {
                                    turn.text.push_str(text);
                                }
                            }
                        }
                        Some("computer_call") => {
                            let listed = item.get("actions").and_then(Json::as_array).cloned();
                            let actions =
                                listed.unwrap_or_else(|| item.get("action").cloned().into_iter().collect());
                            turn.calls.push(Call {
                                id: item
                                    .get("call_id")
                                    .and_then(Json::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                actions: actions.iter().take(50).map(responses_action).collect(),
                                safety: item
                                    .get("pending_safety_checks")
                                    .and_then(Json::as_array)
                                    .cloned()
                                    .unwrap_or_default(),
                            });
                        }
                        _ => {}
                    }
                }
                self.previous = body.get("id").and_then(Json::as_str).map(str::to_owned);
                self.input.clear();
            }
            Format::Toolset | Format::Tool(..) => {
                let blocks = body
                    .get("content")
                    .and_then(Json::as_array)
                    .ok_or("the model's answer has no content")?;
                for block in blocks {
                    match block.get("type").and_then(Json::as_str) {
                        Some("text") => turn
                            .text
                            .push_str(block.get("text").and_then(Json::as_str).unwrap_or_default()),
                        Some("tool_use") => {
                            let input = block.get("input").cloned().unwrap_or(Json::Null);
                            let name = block.get("name").and_then(Json::as_str).unwrap_or_default();
                            let action =
                                if block.get("toolset_name").and_then(Json::as_str) == Some("computer") {
                                    anthropic_action(name, &input)
                                } else if name == "computer" {
                                    anthropic_action(
                                        input.get("action").and_then(Json::as_str).unwrap_or_default(),
                                        &input,
                                    )
                                } else {
                                    Action::Unknown(name.chars().take(60).collect())
                                };
                            turn.calls.push(Call {
                                id: block
                                    .get("id")
                                    .and_then(Json::as_str)
                                    .unwrap_or_default()
                                    .to_owned(),
                                actions: vec![action],
                                safety: Vec::new(),
                            });
                        }
                        _ => {}
                    }
                }
                self.messages
                    .push(json!({ "role": "assistant", "content": blocks }));
            }
        }
        Ok(turn)
    }

    /// Gives the model what its calls came to: each call's outcome, in order.
    pub(crate) fn results(&mut self, outcomes: &[(Call, Outcome)]) {
        match self.format {
            Format::Responses => {
                for (call, outcome) in outcomes {
                    let output = match outcome {
                        Outcome::Picture(png) => json!({ "type": "computer_screenshot",
                            "image_url": format!("data:image/png;base64,{}", image(png)), "detail": "original" }),
                        Outcome::Text(text) | Outcome::Failed(text) => {
                            json!({ "type": "input_text", "text": text })
                        }
                    };
                    let mut item =
                        json!({ "type": "computer_call_output", "call_id": call.id, "output": output });
                    if let (false, Some(fields)) = (call.safety.is_empty(), item.as_object_mut()) {
                        fields.insert("acknowledged_safety_checks".to_owned(), json!(call.safety));
                    }
                    self.input.push(item);
                }
            }
            Format::Toolset | Format::Tool(..) => {
                let blocks: Vec<Json> = outcomes
                    .iter()
                    .map(|(call, outcome)| {
                        let mut block = match outcome {
                            Outcome::Picture(png) => json!({ "type": "tool_result", "tool_use_id": call.id,
                                "content": [{ "type": "image", "source": { "type": "base64", "media_type": "image/png",
                                              "data": image(png) } }] }),
                            Outcome::Text(text) => json!({ "type": "tool_result", "tool_use_id": call.id,
                                "content": [{ "type": "text", "text": text }] }),
                            Outcome::Failed(why) => json!({ "type": "tool_result", "tool_use_id": call.id,
                                "content": format!("Error: {why}"), "is_error": true }),
                        };
                        if let (Format::Toolset, Some(fields)) = (self.format, block.as_object_mut()) {
                            fields.insert("toolset_name".to_owned(), json!("computer"));
                        }
                        block
                    })
                    .collect();
                self.messages.push(json!({ "role": "user", "content": blocks }));
                self.forget_old_pictures();
            }
        }
    }

    /// Only the newest pictures stay in what is sent again each turn: older ones are said to have been there.
    fn forget_old_pictures(&mut self) {
        const KEPT: usize = 3;
        let mut seen = 0;
        for message in self.messages.iter_mut().rev() {
            let Some(blocks) = message.get_mut("content").and_then(Json::as_array_mut) else {
                continue;
            };
            for block in blocks.iter_mut().rev() {
                let Some(content) = block.get_mut("content") else {
                    continue;
                };
                let pictured = content.as_array().is_some_and(|parts| {
                    parts
                        .iter()
                        .any(|p| p.get("type").and_then(Json::as_str) == Some("image"))
                });
                if pictured {
                    seen += 1;
                    if seen > KEPT {
                        *content = json!([{ "type": "text", "text": "(an earlier picture of the screen, no longer kept)" }]);
                    }
                }
            }
        }
    }
}
