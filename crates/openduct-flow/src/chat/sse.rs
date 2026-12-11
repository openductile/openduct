// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A model's answer as it is made: server-sent events, read part by part as they come, in either shape the AI step
//! speaks - the chat completions API's (`choices[0].delta.content`, then `data: [DONE]`) or the messages API's
//! (`message_start`, `content_block_delta`, `message_delta`). What has been read is then given back as the answer
//! the same request would have had without streaming, so the AI step reads it as it always does - an agent's tool
//! calls too, put together from their pieces (`delta.tool_calls`; a `tool_use` block and its `input_json_delta`s), and
//! a model's thinking blocks (`thinking_delta`s and its `signature_delta`), which an agent gives back with its turn.

use serde_json::{Value as Json, json};

/// The longest line of events kept while it is not ended.
const MAX_LINE: usize = 1024 * 1024;
/// The most text kept from an answer.
const MAX_TEXT: usize = crate::effects::MAX_ANSWER;
/// The most tool calls kept from one answer.
const MAX_CALLS: usize = 128;
/// The most thinking blocks kept from one answer.
const MAX_THINKING: usize = 64;

/// A tool call as it comes in pieces: its id, its tool's name, and its arguments' JSON so far.
#[derive(Debug, Default, Clone)]
struct CallSoFar {
    id: String,
    name: String,
    arguments: String,
    /// The messages API's content block it is.
    block: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Reader {
    /// The messages API's events, not the chat completions API's.
    messages: bool,
    /// What has come of a line not yet ended.
    line: Vec<u8>,
    /// The event being read: its data lines.
    data: String,
    pub(crate) text: String,
    model: Option<Json>,
    finish: Option<String>,
    prompt_tokens: Option<u64>,
    completion_tokens: Option<u64>,
    /// Of the tokens in, what the service read from its cache and what it wrote to it ([`crate::ai::cache_tokens`]).
    cache: (u64, u64),
    pub(crate) error: Option<String>,
    calls: Vec<CallSoFar>,
    /// The bytes of the calls' arguments, all together.
    arguments: usize,
    /// The messages API's thinking blocks as they come, by their content block: given back whole, as they came.
    thinking: Vec<(u64, Json)>,
    /// The bytes of the thinking blocks, all together.
    thought: usize,
    /// How many events were read: none means the answer was not events at all.
    pub(crate) events: usize,
    /// How many bytes were read.
    pub(crate) fed: usize,
}

impl Reader {
    pub(crate) fn new(messages: bool) -> Self {
        Self {
            messages,
            ..Self::default()
        }
    }

    /// Reads more of the answer; the text it added.
    pub(crate) fn feed(&mut self, bytes: &[u8]) -> String {
        self.fed += bytes.len();
        let mut added = String::new();
        for &b in bytes {
            if b != b'\n' {
                if self.line.len() < MAX_LINE {
                    self.line.push(b);
                }
                continue;
            }
            let line = std::mem::take(&mut self.line);
            let line = String::from_utf8_lossy(line.strip_suffix(b"\r").unwrap_or(&line)).into_owned();
            self.line_read(&line, &mut added);
        }
        added
    }

    /// The end of the answer: an event not followed by a blank line is read too.
    pub(crate) fn finish(&mut self) -> String {
        let mut added = String::new();
        if !self.line.is_empty() {
            let line = String::from_utf8_lossy(&std::mem::take(&mut self.line)).into_owned();
            self.line_read(line.trim_end_matches('\r'), &mut added);
        }
        self.dispatch(&mut added);
        added
    }

    fn line_read(&mut self, line: &str, added: &mut String) {
        if line.is_empty() {
            self.dispatch(added);
        } else if let Some(data) = line.strip_prefix("data:") {
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
        }
        // `event:`, `id:`, `retry:` and comments (`: ping`): what an event is, is in its data.
    }

    fn dispatch(&mut self, added: &mut String) {
        let data = std::mem::take(&mut self.data);
        if data.trim().is_empty() {
            return;
        }
        self.events += 1;
        if data.trim() == "[DONE]" {
            return;
        }
        let Ok(event) = serde_json::from_str::<Json>(&data) else {
            return;
        };
        if let Some(error) = event.get("error").filter(|e| !e.is_null()) {
            let said = error
                .get("message")
                .and_then(Json::as_str)
                .map_or_else(|| error.to_string(), str::to_owned);
            self.error = Some(said);
            return;
        }
        let piece = if self.messages {
            self.messages_event(&event)
        } else {
            self.completions_event(&event)
        };
        if let Some(piece) = piece.filter(|p| !p.is_empty())
            && self.text.len() + piece.len() <= MAX_TEXT
        {
            self.text.push_str(&piece);
            added.push_str(&piece);
        }
    }

    fn completions_event(&mut self, event: &Json) -> Option<String> {
        if let Some(model) = event.get("model").filter(|m| m.is_string()) {
            self.model = Some(model.clone());
        }
        if let Some(usage) = event.get("usage").filter(|u| u.is_object()) {
            self.cache = crate::ai::cache_tokens(usage);
            self.prompt_tokens = usage
                .get("prompt_tokens")
                .and_then(Json::as_u64)
                .or(self.prompt_tokens);
            self.completion_tokens = usage
                .get("completion_tokens")
                .and_then(Json::as_u64)
                .or(self.completion_tokens);
        }
        let choice = event.pointer("/choices/0")?;
        if let Some(finish) = choice.get("finish_reason").and_then(Json::as_str) {
            self.finish = Some(finish.to_owned());
        }
        for piece in choice
            .pointer("/delta/tool_calls")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            let at = piece
                .get("index")
                .and_then(Json::as_u64)
                .and_then(|i| usize::try_from(i).ok())
                .unwrap_or(self.calls.len().saturating_sub(1));
            if at >= MAX_CALLS {
                continue;
            }
            while self.calls.len() <= at {
                self.calls.push(CallSoFar::default());
            }
            let said = |name: &str| piece.pointer(name).and_then(Json::as_str).unwrap_or_default();
            let arguments = said("/function/arguments");
            let room = self.arguments + arguments.len() <= MAX_TEXT;
            if let Some(call) = self.calls.get_mut(at) {
                call.id.push_str(said("/id"));
                call.name.push_str(said("/function/name"));
                if room {
                    call.arguments.push_str(arguments);
                    self.arguments += arguments.len();
                }
            }
        }
        choice
            .pointer("/delta/content")
            .and_then(Json::as_str)
            .map(str::to_owned)
    }

    /// The usage of a `messages` answer put together: what was read afresh, and from and to the cache, apart.
    fn messages_usage(&self) -> Json {
        let (read, written) = self.cache;
        let afresh = self
            .prompt_tokens
            .map(|p| p.saturating_sub(read.saturating_add(written)));
        let mut usage = json!({ "input_tokens": afresh, "output_tokens": self.completion_tokens });
        if read > 0 {
            crate::apps::put(&mut usage, "cache_read_input_tokens", json!(read));
        }
        if written > 0 {
            crate::apps::put(&mut usage, "cache_creation_input_tokens", json!(written));
        }
        usage
    }

    /// The usage of a chat completions answer put together, with what of its tokens in the service read from its cache.
    fn completions_usage(&self, total: Option<u64>) -> Json {
        let mut usage = json!({
            "prompt_tokens": self.prompt_tokens, "completion_tokens": self.completion_tokens, "total_tokens": total,
        });
        if self.cache.0 > 0 {
            crate::apps::put(
                &mut usage,
                "prompt_tokens_details",
                json!({ "cached_tokens": self.cache.0 }),
            );
        }
        usage
    }

    fn messages_event(&mut self, event: &Json) -> Option<String> {
        match event.get("type").and_then(Json::as_str)? {
            "message_start" => {
                let message = event.get("message")?;
                if let Some(model) = message.get("model").filter(|m| m.is_string()) {
                    self.model = Some(model.clone());
                }
                // With what the service read from its cache and wrote to it, said beside them as the service said.
                self.prompt_tokens = message.get("usage").and_then(crate::ai::messages_tokens_in);
                self.cache = message
                    .get("usage")
                    .map(crate::ai::cache_tokens)
                    .unwrap_or_default();
                None
            }
            "content_block_start" => {
                let block = event.get("content_block")?;
                let index = event.get("index").and_then(Json::as_u64).unwrap_or(u64::MAX);
                if matches!(
                    block.get("type").and_then(Json::as_str),
                    Some("thinking" | "redacted_thinking")
                ) && self.thinking.len() < MAX_THINKING
                {
                    self.thought += block.to_string().len();
                    self.thinking.push((index, block.clone()));
                    return None;
                }
                if block.get("type").and_then(Json::as_str) == Some("tool_use")
                    && self.calls.len() < MAX_CALLS
                {
                    let said = |name: &str| {
                        block
                            .get(name)
                            .and_then(Json::as_str)
                            .unwrap_or_default()
                            .to_owned()
                    };
                    self.calls.push(CallSoFar {
                        id: said("id"),
                        name: said("name"),
                        arguments: String::new(),
                        block: event.get("index").and_then(Json::as_u64).unwrap_or(u64::MAX),
                    });
                }
                None
            }
            "content_block_delta" => {
                let delta = event.get("delta")?;
                match delta.get("type").and_then(Json::as_str)? {
                    "text_delta" => delta.get("text").and_then(Json::as_str).map(str::to_owned),
                    "input_json_delta" => {
                        let piece = delta
                            .get("partial_json")
                            .and_then(Json::as_str)
                            .unwrap_or_default();
                        let block = event.get("index").and_then(Json::as_u64).unwrap_or(u64::MAX);
                        let room = self.arguments + piece.len() <= MAX_TEXT;
                        if let Some(call) = self.calls.iter_mut().find(|c| c.block == block)
                            && room
                        {
                            call.arguments.push_str(piece);
                            self.arguments += piece.len();
                        }
                        None
                    }
                    // A thinking block's words and its signature, each added to the block they belong to.
                    kind @ ("thinking_delta" | "signature_delta") => {
                        let field = if kind == "thinking_delta" {
                            "thinking"
                        } else {
                            "signature"
                        };
                        let piece = delta.get(field).and_then(Json::as_str).unwrap_or_default();
                        let block = event.get("index").and_then(Json::as_u64).unwrap_or(u64::MAX);
                        if self.thought + piece.len() <= MAX_TEXT
                            && let Some((_, thinking)) = self.thinking.iter_mut().find(|(b, _)| *b == block)
                        {
                            let so_far = thinking.get(field).and_then(Json::as_str).unwrap_or_default();
                            let whole = format!("{so_far}{piece}");
                            crate::apps::put(thinking, field, Json::String(whole));
                            self.thought += piece.len();
                        }
                        None
                    }
                    _ => None,
                }
            }
            "message_delta" => {
                if let Some(reason) = event.pointer("/delta/stop_reason").and_then(Json::as_str) {
                    self.finish = Some(reason.to_owned());
                }
                if let Some(n) = event.pointer("/usage/output_tokens").and_then(Json::as_u64) {
                    self.completion_tokens = Some(n);
                }
                None
            }
            _ => None,
        }
    }

    /// The answer the request would have had whole, in its API's shape; `None` if no event was read.
    pub(crate) fn body(&self) -> Option<Json> {
        if self.events == 0 {
            return None;
        }
        let model = self.model.clone().unwrap_or(Json::Null);
        let calling = !self.calls.is_empty();
        Some(if self.messages {
            let mut content = Vec::with_capacity(self.thinking.len() + self.calls.len() + 1);
            // The model's thinking first, as the answer gave it.
            content.extend(self.thinking.iter().map(|(_, block)| block.clone()));
            if !self.text.is_empty() || !calling {
                content.push(json!({ "type": "text", "text": self.text }));
            }
            content.extend(self.calls.iter().map(|c| {
                let input = serde_json::from_str::<Json>(&c.arguments)
                    .ok()
                    .filter(Json::is_object)
                    .unwrap_or_else(|| json!({}));
                json!({ "type": "tool_use", "id": c.id, "name": c.name, "input": input })
            }));
            let stop = if calling { "tool_use" } else { "end_turn" };
            json!({
                "type": "message", "role": "assistant", "model": model,
                "content": content,
                "stop_reason": self.finish.clone().unwrap_or_else(|| stop.to_owned()),
                "usage": self.messages_usage(),
            })
        } else {
            let total = self.prompt_tokens.zip(self.completion_tokens).map(|(p, c)| p + c);
            let mut message = json!({ "role": "assistant", "content": self.text });
            if calling {
                let calls: Vec<Json> = self
                    .calls
                    .iter()
                    .map(|c| json!({ "id": c.id, "type": "function", "function": { "name": c.name, "arguments": c.arguments } }))
                    .collect();
                let content = if self.text.is_empty() {
                    Json::Null
                } else {
                    json!(self.text)
                };
                message = json!({ "role": "assistant", "content": content, "tool_calls": calls });
            }
            let finish = if calling { "tool_calls" } else { "stop" };
            json!({
                "object": "chat.completion", "model": model,
                "choices": [{
                    "index": 0,
                    "message": message,
                    "finish_reason": self.finish.clone().unwrap_or_else(|| finish.to_owned()),
                }],
                "usage": self.completions_usage(total),
            })
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn chat_completions_events_read_in_any_pieces_make_the_whole_answer() {
        let events = concat!(
            "data: {\"model\":\"m-1\",\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
            ": a comment\n\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"Hel\"}}]}\r\n\r\n",
            "data: {\"choices\":[{\"delta\":{\"content\":\"lo, Ada\"},\"finish_reason\":\"stop\"}]}\n\n",
            "data: {\"choices\":[],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":3}}\n\n",
            "data: [DONE]\n\n",
        );
        for size in [1, 3, 17, events.len()] {
            let mut reader = Reader::new(false);
            let mut said = String::new();
            for piece in events.as_bytes().chunks(size) {
                said.push_str(&reader.feed(piece));
            }
            said.push_str(&reader.finish());
            assert_eq!(said, "Hello, Ada", "in pieces of {size}");
            let body = reader.body().unwrap();
            assert_eq!(body["choices"][0]["message"]["content"], "Hello, Ada");
            assert_eq!(body["choices"][0]["finish_reason"], "stop");
            assert_eq!(body["usage"]["total_tokens"], 10);
            assert_eq!(body["model"], "m-1");
        }
    }

    #[test]
    fn messages_events_make_the_messages_answer_and_an_error_is_kept() {
        let events = concat!(
            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"model\":\"m-2\",\"usage\":{\"input_tokens\":12}}}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\"Yes\"}}\n\n",
            "event: ping\ndata: {\"type\":\"ping\"}\n\n",
            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"delta\":{\"type\":\"text_delta\",\"text\":\", we do.\"}}\n\n",
            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"max_tokens\"},\"usage\":{\"output_tokens\":4}}\n\n",
            "event: message_stop\ndata: {\"type\":\"message_stop\"}",
        );
        let mut reader = Reader::new(true);
        let mut said = reader.feed(events.as_bytes());
        said.push_str(&reader.finish());
        assert_eq!(said, "Yes, we do.");
        let body = reader.body().unwrap();
        assert_eq!(body["content"][0]["text"], "Yes, we do.");
        assert_eq!(body["stop_reason"], "max_tokens");
        assert_eq!(body["usage"]["input_tokens"], 12);
        assert_eq!(body["usage"]["output_tokens"], 4);
        // What the service read from its cache and wrote to it is read too: the answer's tokens in are all of them.
        let mut cached = Reader::new(true);
        cached.feed(
            b"data: {\"type\":\"message_start\",\"message\":{\"usage\":{\"input_tokens\":12,\"cache_read_input_tokens\":300,\"cache_creation_input_tokens\":8}}}\n\n",
        );
        let usage = cached.body().unwrap()["usage"].clone();
        assert_eq!(crate::ai::messages_tokens_in(&usage), Some(320));
        assert_eq!(crate::ai::cache_tokens(&usage), (300, 8));

        let mut failed = Reader::new(true);
        failed.feed(b"event: error\ndata: {\"type\":\"error\",\"error\":{\"message\":\"overloaded\"}}\n\n");
        assert_eq!(failed.error.as_deref(), Some("overloaded"));
        assert!(
            Reader::new(false).body().is_none(),
            "no events: not an answer of events"
        );
    }

    #[test]
    fn tool_calls_come_together_from_their_pieces_in_either_shape() {
        let events = concat!(
            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"tool_calls\":[{\"index\":0,\"id\":\"c1\",\"type\":\"function\",\"function\":{\"name\":\"order_status\",\"arguments\":\"\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"{\\\"id\\\":\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"function\":{\"arguments\":\"\\\"A-1\\\"}\"}},{\"index\":1,\"id\":\"c2\",\"function\":{\"name\":\"think\",\"arguments\":\"{}\"}}]}}]}\n\n",
            "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"tool_calls\"}]}\n\n",
            "data: [DONE]\n\n",
        );
        for size in [1, 7, events.len()] {
            let mut reader = Reader::new(false);
            let mut said = String::new();
            for piece in events.as_bytes().chunks(size) {
                said.push_str(&reader.feed(piece));
            }
            said.push_str(&reader.finish());
            assert_eq!(said, "", "a call is not told to the chat");
            let body = reader.body().unwrap();
            let message = &body["choices"][0]["message"];
            assert_eq!(message["content"], Json::Null);
            assert_eq!(
                message["tool_calls"][0],
                json!({ "id": "c1", "type": "function", "function": { "name": "order_status", "arguments": "{\"id\":\"A-1\"}" } })
            );
            assert_eq!(message["tool_calls"][1]["function"]["name"], "think");
            assert_eq!(body["choices"][0]["finish_reason"], "tool_calls");
        }

        let events = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"m-2\",\"usage\":{\"input_tokens\":9}}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Looking.\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"order_status\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"id\\\": \"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"A-1\\\"}\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":1}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":20}}\n\n",
        );
        let mut reader = Reader::new(true);
        let mut said = reader.feed(events.as_bytes());
        said.push_str(&reader.finish());
        assert_eq!(said, "Looking.");
        let body = reader.body().unwrap();
        assert_eq!(body["content"][0], json!({ "type": "text", "text": "Looking." }));
        assert_eq!(
            body["content"][1],
            json!({ "type": "tool_use", "id": "t1", "name": "order_status", "input": { "id": "A-1" } })
        );
        assert_eq!(body["stop_reason"], "tool_use");
    }

    #[test]
    fn a_models_thinking_comes_together_with_its_signature_and_is_not_said_in_the_chat() {
        let events = concat!(
            "data: {\"type\":\"message_start\",\"message\":{\"model\":\"m-2\",\"usage\":{\"input_tokens\":9}}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"thinking\",\"thinking\":\"\",\"signature\":\"\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"Look the order \"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"thinking_delta\",\"thinking\":\"up first.\"}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"signature_delta\",\"signature\":\"EqQB\"}}\n\n",
            "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"redacted_thinking\",\"data\":\"opaque\"}}\n\n",
            "data: {\"type\":\"content_block_start\",\"index\":2,\"content_block\":{\"type\":\"tool_use\",\"id\":\"t1\",\"name\":\"order_status\",\"input\":{}}}\n\n",
            "data: {\"type\":\"content_block_delta\",\"index\":2,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{}\"}}\n\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"tool_use\"},\"usage\":{\"output_tokens\":30}}\n\n",
        );
        let mut reader = Reader::new(true);
        let mut said = reader.feed(events.as_bytes());
        said.push_str(&reader.finish());
        assert_eq!(said, "", "the model's thinking is not the chat's to read");
        let body = reader.body().unwrap();
        assert_eq!(
            body["content"][0],
            json!({ "type": "thinking", "thinking": "Look the order up first.", "signature": "EqQB" })
        );
        assert_eq!(
            body["content"][1],
            json!({ "type": "redacted_thinking", "data": "opaque" })
        );
        assert_eq!(body["content"][2]["type"], "tool_use");
    }

    #[test]
    fn a_line_that_never_ends_is_kept_short() {
        let mut reader = Reader::new(false);
        reader.feed(&vec![b'x'; MAX_LINE * 2]);
        assert!(reader.line.len() <= MAX_LINE);
        assert_eq!(reader.finish(), "");
    }
}
