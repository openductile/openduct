// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use std::sync::Arc;
use std::time::Duration;

use super::fake::{FakeNats, matches};
use super::*;

fn options(port: u16, auth: Auth) -> Options {
    Options {
        host: "127.0.0.1".to_owned(),
        port,
        tls: None,
        auth: Arc::new(auth),
        name: "test".to_owned(),
        wait: Duration::from_secs(5),
    }
}

async fn client(server: &FakeNats) -> Client {
    Client::connect(&options(server.port, Auth::None)).await.unwrap()
}

#[test]
fn the_fake_server_matches_as_nats_does() {
    assert!(matches("a.*.c", "a.b.c"));
    assert!(matches("a.>", "a.b.c"));
    assert!(!matches("a.>", "a"));
    assert!(!matches("a.*", "a.b.c"));
    assert!(matches("a.b", "a.b"));
}

#[tokio::test]
async fn messages_reach_matching_subscriptions() {
    let server = FakeNats::start(None).await;
    let (a, b) = (client(&server).await, client(&server).await);
    let mut events = b.subscribe("device-connect.lab.*.event.>").await.unwrap();
    b.flush(Duration::from_secs(5)).await.unwrap();
    a.publish("device-connect.lab.s1.event.hot", b"{\"c\":40}")
        .await
        .unwrap();
    a.publish("device-connect.other.s1.event.hot", b"{}")
        .await
        .unwrap();
    a.publish("device-connect.lab.s2.event.cold", b"{\"c\":2}")
        .await
        .unwrap();
    let first = events.recv().await.unwrap();
    assert_eq!(first.subject, "device-connect.lab.s1.event.hot");
    assert_eq!(first.payload, b"{\"c\":40}");
    assert_eq!(
        events.recv().await.unwrap().subject,
        "device-connect.lab.s2.event.cold"
    );
}

#[tokio::test]
async fn a_request_is_answered_or_told_no_one_listens_or_times_out() {
    let server = FakeNats::start(None).await;
    let (caller, device) = (client(&server).await, client(&server).await);
    let mut calls = device.subscribe("device-connect.lab.arm.cmd").await.unwrap();
    device.flush(Duration::from_secs(5)).await.unwrap();
    let answering = tokio::spawn(async move {
        let call = calls.recv().await.unwrap();
        assert_eq!(call.payload, b"ping");
        device
            .publish(call.reply.as_deref().unwrap(), b"pong")
            .await
            .unwrap();
        // Hold the subscription, unanswered, for the late call below.
        let _late = calls.recv().await;
    });
    let answer = caller
        .request("device-connect.lab.arm.cmd", b"ping", Duration::from_secs(5))
        .await;
    assert_eq!(answer.unwrap(), b"pong");
    let none = caller
        .request("device-connect.lab.nobody.cmd", b"x", Duration::from_secs(5))
        .await;
    assert_eq!(none, Err(NoAnswer::NoOne));
    let late = caller
        .request("device-connect.lab.arm.cmd", b"x", Duration::from_millis(200))
        .await;
    assert_eq!(late, Err(NoAnswer::Late));
    answering.abort();
}

#[tokio::test]
async fn a_token_is_given_and_a_wrong_one_refused_for_good() {
    let server = FakeNats::start(Some("s3cret")).await;
    assert!(
        Client::connect(&options(server.port, Auth::Token("s3cret".into())))
            .await
            .is_ok()
    );
    let (lasting, why) = Client::connect(&options(server.port, Auth::Token("wrong".into())))
        .await
        .unwrap_err();
    assert!(lasting);
    assert_eq!(
        why,
        "the NATS server refused the connection: Authorization Violation"
    );
}

#[tokio::test]
async fn a_refused_subscription_is_told_at_the_next_flush() {
    let server = FakeNats::start(None).await;
    let c = client(&server).await;
    let _rx = c.subscribe("forbidden.things").await.unwrap();
    let refused = c.flush(Duration::from_secs(5)).await.unwrap();
    assert_eq!(refused.len(), 1);
    assert!(
        refused[0].starts_with("Permissions Violation for Subscription"),
        "{refused:?}"
    );
    assert!(
        c.flush(Duration::from_secs(5)).await.unwrap().is_empty(),
        "told once"
    );
}

#[tokio::test]
async fn a_server_that_goes_away_ends_the_connection_with_why() {
    let server = FakeNats::start(None).await;
    let port = server.port;
    let c = client(&server).await;
    let mut rx = c.subscribe("a.b").await.unwrap();
    c.flush(Duration::from_secs(5)).await.unwrap();
    drop(server);
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while c.ended().is_none() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(ended.is_ok(), "the connection ends with the server");
    assert!(rx.recv().await.is_none(), "and the subscription with it");
    assert!(matches!(
        c.request("a.b", b"", Duration::from_secs(1)).await,
        Err(NoAnswer::Lost(_))
    ));
    let refused = Client::connect(&options(port, Auth::None)).await.unwrap_err();
    assert!(!refused.0, "a server not there may come back: {refused:?}");
}

#[tokio::test]
async fn what_is_not_a_subject_is_refused_before_sending() {
    let server = FakeNats::start(None).await;
    let c = client(&server).await;
    assert!(
        c.publish("a b", b"")
            .await
            .unwrap_err()
            .contains("not a NATS subject")
    );
    assert!(
        c.publish("a.*", b"").await.is_err(),
        "no wildcard in a published subject"
    );
    assert!(c.subscribe("a..b").await.is_err());
    let big = vec![0u8; c.max_payload() + 1];
    assert!(
        c.publish("a", &big)
            .await
            .unwrap_err()
            .contains("more than the 65536")
    );
}
