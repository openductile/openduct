// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The browser in the studio: whether the installation has one for browser steps, and where (`GET /api/browser`) -
//! its host and port, never what else its address holds (a service's token).

use hyper::StatusCode;
use serde_json::json;

use crate::State;
use crate::api::signed_in;
use crate::http::{Answer, Call, json};

pub(crate) async fn set_up(state: &State, call: &Call) -> Answer {
    if let Err(answer) = signed_in(state, call).await {
        return answer;
    }
    json(
        StatusCode::OK,
        &json!({
            "set_up": state.browser.is_some(),
            "address": state.browser.as_ref().map(openduct_flow::browser::Address::shown),
            "allow_private_network": state.allow_private_network,
        }),
    )
}
