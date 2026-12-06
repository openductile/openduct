// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A request an app answered "too many requests" (429) is sent again after the wait the app asks for - by a run, and
//! by a recording's replay, which then expects the same request again.

use std::time::Duration;

use openduct_expr::Value;

/// How many times such a request is sent again, the waits before each when the app gives none (long enough for one
/// that shuts its door for 30 seconds, as Airtable does), and the longest wait.
pub(crate) const MOST_TRIES: u32 = 3;
const WAITS: [u64; MOST_TRIES as usize] = [5, 15, 40];
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// How long to wait before sending again a request the app answered 429, after `tries` tries again: the seconds its
/// `Retry-After` gives, else 5, 15, then 40 - at most a minute. None for any other answer, and after the last try.
pub(crate) fn wait_before_again(answer: &Value, tries: u32) -> Option<Duration> {
    let Value::Record(r) = answer else {
        return None;
    };
    let status = r
        .get("status")
        .and_then(|s| crate::template::as_text(s).parse::<u64>().ok());
    if status != Some(429) || tries >= MOST_TRIES {
        return None;
    }
    let given = match r.get("headers") {
        Some(Value::Record(h)) => h
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("retry-after"))
            .and_then(|(_, v)| crate::template::as_text(v).trim().parse::<u64>().ok()),
        _ => None,
    };
    let default = WAITS.get(tries as usize).copied().unwrap_or(0);
    Some(Duration::from_secs(given.unwrap_or(default)).min(LONGEST_WAIT))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(json: serde_json::Value) -> Value {
        Value::from_json(&json)
    }

    #[test]
    fn too_many_requests_waits_as_the_app_asks() {
        let asked =
            answer(serde_json::json!({ "status": 429, "headers": { "retry-after": "5" }, "body": {} }));
        assert_eq!(wait_before_again(&asked, 0), Some(Duration::from_secs(5)));
        let shouted = answer(serde_json::json!({ "status": 429, "headers": { "Retry-After": "7" } }));
        assert_eq!(wait_before_again(&shouted, 1), Some(Duration::from_secs(7)));
    }

    #[test]
    fn too_many_requests_without_a_wait_given_waits_longer_each_time() {
        let bare = answer(serde_json::json!({ "status": 429, "headers": {} }));
        let waits: Vec<_> = (0..3).map(|t| wait_before_again(&bare, t)).collect();
        assert_eq!(
            waits,
            vec![
                Some(Duration::from_secs(5)),
                Some(Duration::from_secs(15)),
                Some(Duration::from_secs(40))
            ]
        );
        // A date, which is not a number of seconds, is the same as none.
        let dated = answer(
            serde_json::json!({ "status": 429, "headers": { "retry-after": "Wed, 03 Dec 2026 10:00:00 GMT" } }),
        );
        assert_eq!(wait_before_again(&dated, 0), Some(Duration::from_secs(5)));
    }

    #[test]
    fn too_many_requests_waits_a_minute_at_most_and_three_times_at_most() {
        let long = answer(serde_json::json!({ "status": 429, "headers": { "retry-after": "3600" } }));
        assert_eq!(wait_before_again(&long, 0), Some(LONGEST_WAIT));
        assert_eq!(wait_before_again(&long, MOST_TRIES), None);
    }

    #[test]
    fn other_answers_are_not_sent_again() {
        for status in [200, 401, 500, 503] {
            let a = answer(serde_json::json!({ "status": status, "headers": { "retry-after": "1" } }));
            assert_eq!(wait_before_again(&a, 0), None);
        }
        assert_eq!(wait_before_again(&Value::Null, 0), None);
    }
}
