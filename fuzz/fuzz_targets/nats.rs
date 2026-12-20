// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Fuzzing what a NATS server sends: its protocol's lines and messages, in pieces of every size
//! (`openduct_hostile::nats`).

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| openduct_hostile::nats(data));
