// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Asking in the same chat: an approval whose `via` says `answer: in_chat` is answered by a press of its message's
//! buttons, with no page in between - in the messengers whose buttons call back rather than open a link: Telegram
//! (`callback_data`), Slack (interactive buttons), Discord (a bot's buttons) and WhatsApp (reply buttons). A link
//! preview or a mail filter cannot press such a button, so the page's one more press guards nothing there.
//!
//! Each button carries a press: the waiting approval's token, the choice, and a seal made with the runs that wait's own
//! key - a press cannot be made up, nor turned into another choice. It comes back to the studio at the address the
//! messenger sends the bot's news to (a workflow's trigger on that bot, the chat assistant's own), signed as the
//! messenger signs it, and is taken there before any trigger sees it; other presses go to the triggers as before. The
//! first answer is the one, as on the page: a second press is told it was answered already. Who may press is the
//! approval's `approvers`, as the messenger names them (`telegram:12345`), or `requester`: the person whose message
//! started the run.
//!
//! E-mail, Teams and Google Chat keep the page: their buttons open links (Teams' and Google Chat's would call back only
//! to an app of the messenger's own, which a credential signed in to post messages is not).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::hmac;
use serde_json::{Value as Json, json};

use super::{Button, Messenger};

/// What a press is marked with: it is the runs that wait's own.
const MARK: &str = "od1";
/// How much of the seal a press carries: 12 bytes, 16 characters. A press is at most 45 characters - Telegram takes
/// 64 bytes of `callback_data`, Discord 100 characters of a `custom_id`.
const SEAL_BYTES: usize = 12;
/// What the Change button says it wants, as the approval's comment: the model is told, and asks what.
pub const CHANGE: &str = "Change it: ask me what to change.";
/// The Change button's label.
const CHANGE_LABEL: &str = "Change";

/// What a press chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Approve,
    Reject,
    /// Rejected, with a comment that asks for a change.
    Change,
}

impl Choice {
    fn letter(self) -> &'static str {
        match self {
            Self::Approve => "a",
            Self::Reject => "r",
            Self::Change => "c",
        }
    }

    fn of(letter: &str) -> Option<Self> {
        Some(match letter {
            "a" => Self::Approve,
            "r" => Self::Reject,
            "c" => Self::Change,
            _ => return None,
        })
    }

    /// The approval's result for this press, by `by` - as a page's answer is.
    pub fn result(self, by: &str) -> Json {
        let (approved, comment) = match self {
            Self::Approve => (true, ""),
            Self::Reject => (false, ""),
            Self::Change => (false, CHANGE),
        };
        json!({
            "approved": approved,
            "decision": if approved { "approved" } else { "rejected" },
            "comment": comment,
            "answered_by": by,
            "edited": [],
        })
    }

    /// What the presser is told it did.
    pub fn said(self) -> &'static str {
        match self {
            Self::Approve => "Approved",
            Self::Reject => "Rejected",
            Self::Change => "Asked for a change",
        }
    }
}

/// The presses of an approval's buttons: each choice's, signed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Presses {
    pub approve: String,
    pub reject: String,
    pub change: Option<String>,
}

fn sealed(key: &hmac::Key, token: &str, choice: Choice) -> Vec<u8> {
    let tag = hmac::sign(
        key,
        format!("openduct-press\n{token}\n{}", choice.letter()).as_bytes(),
    );
    tag.as_ref().get(..SEAL_BYTES).unwrap_or_default().to_vec()
}

/// A press of `choice` for the approval waiting at `token`, sealed with `key`.
pub(crate) fn data(key: &hmac::Key, token: &str, choice: Choice) -> String {
    format!(
        "{MARK}.{token}.{}.{}",
        choice.letter(),
        URL_SAFE_NO_PAD.encode(sealed(key, token, choice))
    )
}

/// What a press says, when it is one sealed with `key`: the token it answers and its choice. Anything else - another
/// button's data, a press made up or changed - is none.
pub(crate) fn read(key: &hmac::Key, data: &str) -> Option<(String, Choice)> {
    let mut parts = data.split('.');
    let (mark, token, letter, seal) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || mark != MARK || !crate::waits::is_token(token) {
        return None;
    }
    let choice = Choice::of(letter)?;
    let given = URL_SAFE_NO_PAD.decode(seal).ok()?;
    let expected = sealed(key, token, choice);
    let same = given.len() == expected.len()
        && given.iter().zip(&expected).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0;
    same.then(|| (token.to_owned(), choice))
}

/// Whether a button's data looks like a press of the runs that wait's (it may still not be sealed right).
pub fn looks_like_press(data: &str) -> bool {
    data.starts_with(MARK) && data.get(MARK.len()..MARK.len() + 1) == Some(".")
}

/// Whether a messenger's buttons call back, so an approval may be answered there.
pub(crate) fn calls_back(messenger: Messenger) -> bool {
    matches!(
        messenger,
        Messenger::Telegram | Messenger::Slack | Messenger::Discord | Messenger::WhatsApp
    )
}

/// An approval's buttons that answer in the chat: Approve and Reject (and Change), each with its press.
pub(crate) fn buttons(approval: &crate::forms::Approval, presses: &Presses) -> Vec<Button> {
    let button = |label: &str, data: &str, style: &str| Button {
        label: super::cut(label, super::MAX_LABEL),
        url: String::new(),
        style: style.to_owned(),
        data: data.to_owned(),
    };
    let mut out = vec![
        button(&approval.approve, &presses.approve, "primary"),
        button(&approval.reject, &presses.reject, "danger"),
    ];
    if let Some(change) = &presses.change {
        out.push(button(CHANGE_LABEL, change, ""));
    }
    out
}

/// A press of a button, as a messenger's delivery says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Press {
    /// The messenger's app.
    pub app: &'static str,
    /// The button's data.
    pub data: String,
    /// Who pressed, as `approvers` names them: `telegram:12345`.
    pub by: String,
    /// Their name as the messenger shows it, when it gives one.
    pub name: String,
    /// Telegram's id of the press, answered with `answerCallbackQuery`.
    pub callback: String,
}

impl Press {
    /// Who answered, as the approval's result says it: their name and their id.
    pub fn answered_by(&self) -> String {
        if self.name.is_empty() {
            self.by.clone()
        } else {
            format!("{} ({})", self.name, self.by)
        }
    }
}

fn text(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// The press a delivery from `app` holds, when it holds one of the runs that wait's: Telegram's callback query, Slack's
/// interactive payload (a form field `payload`), Discord's component interaction, WhatsApp's reply button.
pub fn press_of(app: &str, body: &Json) -> Option<Press> {
    let (app, data, user, name, callback) = match app {
        "telegram" => {
            let q = body.get("callback_query")?;
            let from = q.get("from")?;
            let name = match from.get("username").map(text).filter(|u| !u.is_empty()) {
                Some(u) => format!("@{u}"),
                None => from.get("first_name").map(text).unwrap_or_default(),
            };
            (
                "telegram",
                text(q.get("data")?),
                text(from.get("id")?),
                name,
                text(q.get("id")?),
            )
        }
        "slack" => {
            let payload: Json = serde_json::from_str(body.get("payload")?.as_str()?).ok()?;
            if payload.get("type")?.as_str()? != "block_actions" {
                return None;
            }
            let user = payload.get("user")?;
            let name = user
                .get("username")
                .or_else(|| user.get("name"))
                .map(text)
                .unwrap_or_default();
            let action = payload.get("actions")?.get(0)?;
            (
                "slack",
                text(action.get("value")?),
                text(user.get("id")?),
                name,
                String::new(),
            )
        }
        "discord" => {
            if body.get("type")?.as_i64()? != 3 {
                return None;
            }
            let user = body.pointer("/member/user").or_else(|| body.get("user"))?;
            let name = user
                .get("global_name")
                .map(text)
                .filter(|n| !n.is_empty())
                .or_else(|| user.get("username").map(text))
                .unwrap_or_default();
            (
                "discord",
                text(body.pointer("/data/custom_id")?),
                text(user.get("id")?),
                name,
                String::new(),
            )
        }
        "whatsapp" => {
            let value = body.pointer("/entry/0/changes/0/value")?;
            let message = value.pointer("/messages/0")?;
            let reply = message.pointer("/interactive/button_reply")?;
            let name = value
                .pointer("/contacts/0/profile/name")
                .map(text)
                .unwrap_or_default();
            (
                "whatsapp",
                text(reply.get("id")?),
                text(message.get("from")?),
                name,
                String::new(),
            )
        }
        _ => return None,
    };
    (looks_like_press(&data) && !user.is_empty()).then(|| Press {
        app,
        data,
        by: format!("{app}:{user}"),
        name,
        callback,
    })
}

/// Who sent the message a run started with, as `approvers` names them (`telegram:12345`), and the chat it came from -
/// as a messenger's trigger gives them in the run's `value`.
pub(crate) fn sender_of(app: &str, value: &Json) -> Option<(String, String)> {
    let first = |paths: &[&str]| {
        paths
            .iter()
            .filter_map(|p| value.pointer(p).map(text))
            .find(|t| !t.is_empty())
    };
    let (user, chat) = match app {
        "telegram" => (first(&["/from/id"])?, first(&["/chat_id", "/chat/id"])?),
        "slack" => (first(&["/user"])?, first(&["/channel"])?),
        "discord" => (first(&["/user/id", "/author/id"])?, first(&["/channel_id"])?),
        "whatsapp" => (first(&["/from"])?, first(&["/from"])?),
        _ => return None,
    };
    Some((format!("{app}:{user}"), chat))
}

/// Whose message started the run (`telegram:12345`), when the approval answers in the chat of the same messenger the
/// run came from; and, when it is asked in that very chat and names nobody, only that person may answer
/// (`approvers: requester`). `value` and `details` are the run's.
pub(crate) fn requester(
    via: &super::Via,
    to: &str,
    (value, details): (&Json, &Json),
    approval: Option<&mut crate::forms::Approval>,
) -> Option<String> {
    let app = via.messenger.app();
    if !via.in_chat || details.get("app").and_then(Json::as_str) != Some(app) {
        return None;
    }
    let (sender, chat) = sender_of(app, value)?;
    if let Some(a) = approval
        && a.approvers.is_empty()
        && chat == to.trim()
    {
        a.approvers = vec!["requester".to_owned()];
    }
    Some(sender)
}

/// Whether the person who pressed (`by`, as `telegram:12345`) may answer an approval that names `approvers` - the
/// rendered list, which may say `requester` (the person whose message started the run: `requester`).
pub fn may_press(approvers: &[String], by: &str, requester: Option<&str>) -> bool {
    approvers.is_empty()
        || approvers.iter().any(|a| {
            a.eq_ignore_ascii_case(by)
                || (a == "requester" && requester.is_some_and(|r| r.eq_ignore_ascii_case(by)))
        })
}

/// The answer to the messenger's delivery of a press, which tells the presser what it did (`said`) - a word only they
/// see: Telegram's `answerCallbackQuery`, made as the answer to its delivery (an alert when it was `refused`);
/// Discord's, the message to be changed (it is, once the run goes on) or a word to the presser alone. Slack and
/// WhatsApp take any answer: the message changes when the run goes on.
pub fn reply(press: &Press, said: &str, refused: bool) -> Json {
    match press.app {
        "telegram" => json!({
            "method": "answerCallbackQuery",
            "callback_query_id": press.callback,
            "text": super::cut(said, 200),
            "show_alert": refused,
        }),
        "discord" if !refused => json!({ "type": 6 }),
        "discord" => json!({ "type": 4, "data": { "content": said, "flags": 64 } }),
        _ => json!({ "answered": !refused, "said": said }),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn key() -> hmac::Key {
        hmac::Key::new(hmac::HMAC_SHA256, b"a key of the store's own")
    }

    const TOKEN: &str = "abcdefghijklmnopqrstuv";

    #[test]
    fn a_press_is_signed_fits_a_telegram_button_and_cannot_be_made_up_or_changed() {
        let yes = data(&key(), TOKEN, Choice::Approve);
        assert!(yes.len() <= 64, "{} bytes", yes.len());
        assert_eq!(read(&key(), &yes), Some((TOKEN.to_owned(), Choice::Approve)));
        let change = data(&key(), TOKEN, Choice::Change);
        assert_eq!(read(&key(), &change).unwrap().1, Choice::Change);
        // Another choice with the same seal: refused.
        let turned = yes.replacen(".a.", ".r.", 1);
        assert_eq!(read(&key(), &turned), None);
        // Sealed with another key, or not sealed at all: refused.
        let other = hmac::Key::new(hmac::HMAC_SHA256, b"another key");
        assert_eq!(read(&other, &yes), None);
        assert_eq!(read(&key(), &format!("od1.{TOKEN}.a.AAAAAAAAAAAAAAAA")), None);
        assert_eq!(read(&key(), "book:42"), None);
        assert!(looks_like_press(&yes) && !looks_like_press("book:42"));
    }

    #[test]
    fn presses_are_read_from_each_messenger_and_other_buttons_left_to_the_triggers() {
        let yes = data(&key(), TOKEN, Choice::Approve);
        let telegram = json!({ "update_id": 7, "callback_query": { "id": "q1", "data": yes,
            "from": { "id": 4242, "first_name": "Ana", "username": "ana_r" }, "message": { "message_id": 101, "chat": { "id": 42 } } } });
        let p = press_of("telegram", &telegram).unwrap();
        assert_eq!(
            (p.by.as_str(), p.name.as_str(), p.callback.as_str()),
            ("telegram:4242", "@ana_r", "q1")
        );
        assert_eq!(p.answered_by(), "@ana_r (telegram:4242)");
        let other = json!({ "callback_query": { "id": "q2", "data": "book:42", "from": { "id": 4242 } } });
        assert_eq!(press_of("telegram", &other), None, "a trigger's own button");
        assert_eq!(
            press_of("telegram", &json!({ "message": { "text": "hi" } })),
            None
        );

        let payload = json!({ "type": "block_actions", "user": { "id": "U024", "username": "ana" },
            "actions": [{ "action_id": "openduct-0", "value": yes }] });
        let slack = json!({ "payload": payload.to_string() });
        assert_eq!(press_of("slack", &slack).unwrap().by, "slack:U024");

        let discord = json!({ "type": 3, "data": { "custom_id": yes }, "member": { "user": { "id": "803", "username": "ana" } } });
        assert_eq!(press_of("discord", &discord).unwrap().by, "discord:803");
        assert_eq!(
            press_of("discord", &json!({ "type": 2, "data": { "name": "book" } })),
            None
        );

        let whatsapp = json!({ "entry": [{ "changes": [{ "value": { "contacts": [{ "profile": { "name": "Ana" } }],
            "messages": [{ "from": "34600000000", "type": "interactive", "interactive": { "type": "button_reply", "button_reply": { "id": yes, "title": "Approve" } } }] } }] }] });
        let p = press_of("whatsapp", &whatsapp).unwrap();
        assert_eq!((p.by.as_str(), p.name.as_str()), ("whatsapp:34600000000", "Ana"));
    }

    #[test]
    fn approvers_requester_lets_only_the_person_who_asked_answer() {
        let requester = Some("telegram:4242");
        let only = vec!["requester".to_owned()];
        assert!(may_press(&only, "telegram:4242", requester));
        assert!(
            !may_press(&only, "telegram:9999", requester),
            "another user's press"
        );
        assert!(!may_press(&only, "telegram:4242", None), "no requester known");
        assert!(
            may_press(&[], "telegram:9999", requester),
            "nobody named: anyone in the chat"
        );
        let named = vec!["lead@example.com".to_owned(), "telegram:7".to_owned()];
        assert!(may_press(&named, "telegram:7", None) && !may_press(&named, "telegram:8", None));
        assert_eq!(
            sender_of(
                "telegram",
                &json!({ "kind": "message", "from": { "id": 4242 }, "chat_id": 42 })
            ),
            Some(("telegram:4242".to_owned(), "42".to_owned()))
        );
        assert_eq!(
            sender_of("slack", &json!({ "user": "U024", "channel": "C1" })),
            Some(("slack:U024".to_owned(), "C1".to_owned()))
        );
    }

    #[test]
    fn a_press_answers_as_the_page_would_and_change_is_a_rejection_that_asks_for_one() {
        assert_eq!(Choice::Approve.result("x")["approved"], true);
        let change = Choice::Change.result("x");
        assert_eq!(
            (change["approved"].as_bool(), change["decision"].as_str()),
            (Some(false), Some("rejected"))
        );
        assert_eq!(change["comment"], CHANGE);
        let press = |app: &'static str| Press {
            app,
            data: String::new(),
            by: format!("{app}:1"),
            name: String::new(),
            callback: "q1".to_owned(),
        };
        assert_eq!(
            reply(&press("telegram"), "Approved", false),
            json!({ "method": "answerCallbackQuery", "callback_query_id": "q1", "text": "Approved", "show_alert": false })
        );
        assert_eq!(
            reply(&press("telegram"), "Already answered", true)["show_alert"],
            true
        );
        assert_eq!(reply(&press("discord"), "Approved", false), json!({ "type": 6 }));
        assert_eq!(
            reply(&press("discord"), "Already answered", true)["data"]["flags"],
            64
        );
    }

    #[test]
    fn in_chat_is_for_an_approval_in_a_messenger_whose_buttons_call_back() {
        let wrong = |yaml: &str| crate::model::Workflow::parse(yaml).unwrap_err();
        let approval = |via: &str| {
            format!(
                "name: a\nformat: 2\nsteps:\n  - name: ok\n    approval:\n      title: Send?\n      via: {via}\n"
            )
        };
        assert!(
            crate::model::Workflow::parse(&approval(
                "{ app: telegram, credential: bot, to: '42', answer: in_chat, change: true }"
            ))
            .is_ok()
        );
        assert!(
            wrong(&approval(
                "{ app: email, credential: m, to: a@example.com, answer: in_chat }"
            ))
            .contains("in_chat is for telegram, slack, discord and whatsapp")
        );
        assert!(
            wrong(&approval("{ app: teams, credential: t, to: c, answer: in_chat }"))
                .contains("open the page")
        );
        assert!(
            wrong(&approval(
                "{ app: telegram, credential: bot, to: '42', change: true }"
            ))
            .contains("answer: in_chat")
        );
        let form = "name: a\nsteps:\n  - name: ask\n    form:\n      title: Size?\n      fields: [{ name: size }]\n      via: { app: telegram, credential: bot, to: '42', answer: in_chat }\n";
        assert!(wrong(form).contains("in_chat answers an approval"));
        let edited = "name: a\nsteps:\n  - name: ok\n    approval:\n      title: Send?\n      fields: [{ name: reply, default: hi }]\n      via: { app: telegram, credential: bot, to: '42', answer: in_chat }\n";
        assert!(wrong(edited).contains("answered on its page"));
        let named = approval("{ app: telegram, credential: bot, to: '42', answer: in_chat }")
            + "      approvers: [requester, telegram:4242, lead@example.com]\n";
        assert!(crate::model::Workflow::parse(&named).is_ok());
    }
}
