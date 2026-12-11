// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Fuzzing what rosbridge sends: WebSocket frames, and the rosbridge messages in them (`openduct_hostile::ros2`).

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| openduct_hostile::ros2(data));
