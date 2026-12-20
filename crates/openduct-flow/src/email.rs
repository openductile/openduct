// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An `email` step: a message sent through the mail server a credential names (host, port, security, who signs in,
//! from), as plain text, HTML, or both. TLS is required unless the credential says `none`, and a password is never
//! sent without it. The server's name is checked, as an HTTP step's is: one that leads to this machine's own network
//! is refused unless the operator allows it, and the address checked is the one connected to (the certificate still
//! checked against the name).

use std::net::SocketAddr;
use std::time::Duration;

use lettre::Message;
use lettre::message::header::ContentType;
use lettre::message::{Mailbox, MultiPart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{AsyncSmtpConnection, Tls, TlsParameters};
use openduct_expr::Value;
use serde_json::json;

use crate::effects::private;
use crate::run::EmailRequest;

/// The most addresses one message goes to, in all.
pub(crate) const MAX_RECIPIENTS: usize = 50;
/// The largest body, text and HTML together.
pub(crate) const MAX_BODY: usize = 1024 * 1024;
/// How long the mail server has to take the message.
const WAIT: Duration = Duration::from_secs(30);

fn mailbox(address: &str, what: &str) -> Result<Mailbox, String> {
    address
        .trim()
        .parse()
        .map_err(|e| format!("{what}: {address:?} is not an e-mail address ({e})"))
}

/// The message as a test run or a preview shows it, not sent.
pub(crate) fn shown(test: &str, r: &EmailRequest) -> Value {
    Value::from_json(&json!({
        "test": test,
        "email": {
            "from": r.credential.fields.get("from"),
            "to": r.to, "cc": r.cc, "bcc": r.bcc, "reply_to": r.reply_to,
            "subject": r.subject, "text": r.text, "html": r.html,
            // files: what it carries, by name, type and size.
            "attachments": r.attachments.iter()
                .map(|a| json!({ "name": a.name, "type": a.media_type, "size": a.bytes.len() }))
                .collect::<Vec<_>>(),
        },
    }))
}

/// The most a message's attachments hold, in all: most mail servers take messages of up to 25 MB.
pub(crate) const MAX_ATTACHED: usize = 20 * 1024 * 1024;

/// Checks what every message needs, before one is sent or shown.
pub(crate) fn check(r: &EmailRequest) -> Result<(), String> {
    if r.to.is_empty() {
        return Err("to: no address to send it to".to_owned());
    }
    if r.to.len() + r.cc.len() + r.bcc.len() > MAX_RECIPIENTS {
        return Err(format!("at most {MAX_RECIPIENTS} addresses in all"));
    }
    let size = r.text.as_ref().map_or(0, String::len) + r.html.as_ref().map_or(0, String::len);
    if size > MAX_BODY {
        return Err(format!("a body of at most {} KiB", MAX_BODY / 1024));
    }
    // files
    if r.attachments.iter().map(|a| a.bytes.len()).sum::<usize>() > MAX_ATTACHED {
        let most = MAX_ATTACHED / 1024 / 1024;
        return Err(format!("attachments of at most {most} MiB in all"));
    }
    if r.subject.contains(['\r', '\n']) {
        return Err("subject: one line".to_owned());
    }
    for (list, what) in [(&r.to, "to"), (&r.cc, "cc"), (&r.bcc, "bcc")] {
        for address in list {
            mailbox(address, what)?;
        }
    }
    if let Some(reply) = &r.reply_to {
        mailbox(reply, "reply_to")?;
    }
    Ok(())
}

/// A message's body and its files, as one mixed message.
fn attached(
    text: Option<String>,
    html: Option<String>,
    files: &[crate::files::FileData],
) -> Result<MultiPart, String> {
    use lettre::message::{Attachment, SinglePart};
    let builder = MultiPart::mixed();
    let mut message = match (text, html) {
        (Some(text), Some(html)) => builder.multipart(MultiPart::alternative_plain_html(text, html)),
        (Some(text), None) => builder.singlepart(SinglePart::plain(text)),
        (None, Some(html)) => builder.singlepart(SinglePart::html(html)),
        (None, None) => return Err("text, html or both".to_owned()),
    };
    for file in files {
        let kind = ContentType::parse(&file.media_type)
            .or_else(|_| ContentType::parse("application/octet-stream"))
            .map_err(|e| format!("{}: {e}", file.name))?;
        message = message.singlepart(Attachment::new(file.name.clone()).body(file.bytes.to_vec(), kind));
    }
    Ok(message)
}

/// A `Message-ID` of OpenDuct's own for a message the step gives none: `od-` and 32 hexadecimal digits, at the
/// sender's domain.
fn own_id(from: &Mailbox) -> String {
    use ring::rand::SecureRandom as _;
    let mut random = [0u8; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut random);
    let hex: String = random.iter().map(|b| format!("{b:02x}")).collect();
    format!("od-{hex}@{}", from.email.domain())
}

/// The message it answers, when it says: a reminder or a word that a question was decided is shown in the
/// question's conversation.
fn threaded(builder: lettre::message::MessageBuilder, r: &EmailRequest) -> lettre::message::MessageBuilder {
    match &r.in_reply_to {
        Some(answers) => builder
            .in_reply_to(bracketed(answers))
            .references(bracketed(answers)),
        None => builder,
    }
}

/// A message id without its `<>`, given with them or without.
fn bare(id: &str) -> &str {
    id.trim().trim_start_matches('<').trim_end_matches('>')
}

/// A message id as a header writes it, in `<>`.
fn bracketed(id: &str) -> String {
    format!("<{}>", bare(id))
}

/// Sends the message, phase by phase, so what came of it is known ([`crate::delivery`]): a failure before its words
/// went (connecting, signing in, the sender and recipients refused) sent nothing; the server refusing them once they
/// had gone sent nothing either; no answer once they had gone - a timeout, the connection lost after `DATA` - may have
/// been sent, and the step is not tried again on its own.
pub(crate) async fn send(r: EmailRequest, allow_private: bool) -> Result<Value, String> {
    use crate::delivery::{Delivery, Sent, note};
    check(&r)?;
    let field = |name: &str| {
        r.credential
            .fields
            .get(name)
            .filter(|v| !v.trim().is_empty())
            .cloned()
    };
    let host = field("host").ok_or("the credential has no host")?;
    let security = field("security").unwrap_or_else(|| "starttls".to_owned());
    let port = match field("port") {
        Some(p) => p
            .trim()
            .parse::<u16>()
            .map_err(|_| format!("port: {p:?} is not a port"))?,
        None => match security.as_str() {
            "tls" => 465,
            "none" => 25,
            _ => 587,
        },
    };
    let from = mailbox(
        &field("from").ok_or("the credential has no from address")?,
        "from",
    )?;
    let username = field("username");
    if security == "none" && username.is_some() {
        return Err("a password is sent only over TLS: set security to starttls or tls".to_owned());
    }
    let found: Vec<SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("cannot find the mail server {host}: {e}"))?
        .collect();
    if !allow_private && found.iter().any(|a| private(a.ip())) {
        return Err(format!(
            "{host} is on this machine's own network: start OpenDuct with --allow-private-network to let workflows \
             reach it"
        ));
    }
    let address = *found
        .first()
        .ok_or_else(|| format!("cannot find the mail server {host}"))?;

    let message_id = r
        .message_id
        .as_deref()
        .map_or_else(|| own_id(&from), |m| bare(m).to_owned());
    let mut builder = Message::builder()
        .from(from)
        .subject(r.subject.clone())
        .message_id(Some(bracketed(&message_id)));
    for address in &r.to {
        builder = builder.to(mailbox(address, "to")?);
    }
    for address in &r.cc {
        builder = builder.cc(mailbox(address, "cc")?);
    }
    for address in &r.bcc {
        builder = builder.bcc(mailbox(address, "bcc")?);
    }
    if let Some(reply) = &r.reply_to {
        builder = builder.reply_to(mailbox(reply, "reply_to")?);
    }
    builder = threaded(builder, &r);
    let message = match (r.text.clone(), r.html.clone()) {
        // files: with attachments, the body and each file as parts of a mixed message.
        (text, html) if !r.attachments.is_empty() => builder.multipart(attached(text, html, &r.attachments)?),
        (Some(text), Some(html)) => builder.multipart(MultiPart::alternative_plain_html(text, html)),
        (Some(text), None) => builder.header(ContentType::TEXT_PLAIN).body(text),
        (None, Some(html)) => builder.header(ContentType::TEXT_HTML).body(html),
        (None, None) => return Err("text, html or both".to_owned()),
    }
    .map_err(|e| format!("cannot write the message: {e}"))?;

    let parameters = || TlsParameters::new(host.clone()).map_err(|e| format!("cannot set up TLS: {e}"));
    let tls = match security.as_str() {
        "starttls" => Tls::Required(parameters()?),
        "tls" => Tls::Wrapper(parameters()?),
        "none" => Tls::None,
        other => return Err(format!("security: starttls, tls or none, not {other:?}")),
    };
    let credentials = username.map(|u| Credentials::new(u, field("password").unwrap_or_default()));
    let not_taken = |e: String| {
        note(Sent {
            delivery: Delivery::NotSent,
            repeatable: false,
        });
        format!("the mail server {host} did not take it: {e}")
    };
    // Up to DATA: nothing of the message has gone.
    let mut connection = tokio::time::timeout(WAIT, ready(address, &tls, credentials.as_ref(), &message))
        .await
        .map_err(|_| not_taken("no answer in time".to_owned()))?
        .map_err(not_taken)?;
    // The message's words, and the server's answer to them.
    let answer = tokio::time::timeout(WAIT, connection.message(&message.formatted())).await;
    connection.abort().await;
    let answer = match answer {
        Ok(Ok(answer)) => answer,
        // Refused, with a code: the server said it did not take it.
        Ok(Err(e)) if e.is_transient() || e.is_permanent() => return Err(not_taken(e.to_string())),
        unclear => {
            note(Sent {
                delivery: Delivery::MayHaveArrived(None),
                repeatable: false,
            });
            let why = match unclear {
                Ok(Err(e)) => e.to_string(),
                _ => "no answer in time".to_owned(),
            };
            return Err(format!(
                "the mail server {host} was given the message and did not confirm it took it: {why}"
            ));
        }
    };
    note(Sent {
        delivery: Delivery::Answered(200),
        repeatable: false,
    });
    Ok(Value::from_json(&json!({
        "sent": true,
        "to": r.to,
        "server": answer.message().collect::<Vec<_>>().join(" "),
        "message_id": message_id,
    })))
}

/// A connection to the mail server at `address`, signed in, that has said who the message is from and to and is
/// waiting for its words (after `DATA`).
async fn ready(
    address: SocketAddr,
    tls: &Tls,
    credentials: Option<&Credentials>,
    message: &Message,
) -> Result<AsyncSmtpConnection, String> {
    use lettre::transport::smtp::authentication::DEFAULT_MECHANISMS;
    use lettre::transport::smtp::commands::{Data, Mail, Rcpt};
    use lettre::transport::smtp::extension::{ClientId, Extension, MailBodyParameter, MailParameter};
    let hello = ClientId::default();
    let wrapped = match tls {
        Tls::Wrapper(p) => Some(p.clone()),
        _ => None,
    };
    let e = |e: lettre::transport::smtp::Error| e.to_string();
    let mut c = AsyncSmtpConnection::connect_tokio1(address, Some(WAIT), &hello, wrapped, None)
        .await
        .map_err(e)?;
    if let Tls::Required(p) = tls {
        c.starttls(p.clone(), &hello).await.map_err(e)?;
    }
    if let Some(credentials) = credentials {
        c.auth(DEFAULT_MECHANISMS, credentials).await.map_err(e)?;
    }
    let envelope = message.envelope();
    // As the mail transport does: an address or words that are not ASCII need the server to take them.
    let mut options = Vec::new();
    let utf8 = |a: &lettre::Address| !a.to_string().is_ascii();
    if envelope.from().is_some_and(utf8) || envelope.to().iter().any(utf8) {
        if !c.server_info().supports_feature(Extension::SmtpUtfEight) {
            return Err("the mail server takes no address that is not ASCII (SMTPUTF8)".to_owned());
        }
        options.push(MailParameter::SmtpUtfEight);
    }
    if !message.formatted().is_ascii() {
        if !c.server_info().supports_feature(Extension::EightBitMime) {
            return Err("the mail server takes no message that is not ASCII (8BITMIME)".to_owned());
        }
        options.push(MailParameter::Body(MailBodyParameter::EightBitMime));
    }
    c.command(Mail::new(envelope.from().cloned(), options))
        .await
        .map_err(e)?;
    for to in envelope.to() {
        c.command(Rcpt::new(to.clone(), Vec::new())).await.map_err(e)?;
    }
    c.command(Data).await.map_err(e)?;
    Ok(c)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_follow_up_names_the_message_it_answers() {
        let r = EmailRequest {
            credential: crate::Credential::default(),
            to: vec!["boss@example.com".to_owned()],
            cc: Vec::new(),
            bcc: Vec::new(),
            reply_to: None,
            subject: "Re: Refund 40?".to_owned(),
            text: Some("Approved".to_owned()),
            html: None,
            attachments: Vec::new(),
            message_id: None,
            in_reply_to: Some("openduct.abc@example.com".to_owned()),
        };
        let builder = Message::builder()
            .from(mailbox("shop@example.com", "from").unwrap())
            .to(mailbox("boss@example.com", "to").unwrap())
            .subject(r.subject.clone());
        let written = threaded(builder, &r)
            .body("Approved".to_owned())
            .unwrap()
            .formatted();
        let text = String::from_utf8_lossy(&written);
        assert!(text.contains("In-Reply-To: <openduct.abc@example.com>"), "{text}");
        assert!(text.contains("References: <openduct.abc@example.com>"), "{text}");
        assert!(text.contains("Subject: Re: Refund 40?"), "{text}");
        // An id given in its `<>` is written the same, never twice.
        assert_eq!(
            bracketed("<openduct.abc@example.com>"),
            "<openduct.abc@example.com>"
        );
        assert_eq!(bare("<openduct.abc@example.com>"), "openduct.abc@example.com");
    }
}
