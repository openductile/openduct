// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Fuzzing datagrams from a BACnet/IP device and the values in its answers (`openduct_hostile::bacnet`).

#![no_main]

libfuzzer_sys::fuzz_target!(|data: &[u8]| openduct_hostile::bacnet(data));
