// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Doors for the hostile-input tests (`crates/openduct-hostile` and `fuzz/`), not an API: each reads bytes as a
//! protocol a connector reads from the other side - the systems a pipeline connects to are not to be trusted any
//! more than its clients - by the same code the connector uses, without the network. Each must return for any bytes,
//! without a panic and without taking more memory than the bytes justify.

use bytes::Bytes;

/// Packets from an MQTT broker, as the `mqtt` connector's session takes them (MQTT 3.1.1).
pub fn mqtt(bytes: &[u8]) {
    crate::mqtt::replay(bytes, crate::mqtt::LARGEST_PACKET, false);
}

/// Packets from an MQTT 5 broker (`mqtt` with `version: 5`): properties and reason codes as well.
pub fn mqtt5(bytes: &[u8]) {
    crate::mqtt::replay(bytes, crate::mqtt::LARGEST_PACKET, true);
}

/// Bytes from a serial line (`serial`), cut into frames by each framing: lines, fixed lengths and quiet gaps.
pub fn serial(bytes: &[u8]) {
    crate::serial::replay(bytes);
}

/// Answers from a Modbus device (`modbus`), as Modbus RTU frames on a serial line and as Modbus TCP PDUs.
pub fn modbus(bytes: &[u8]) {
    crate::modbus::replay(bytes);
}

/// Datagrams from a BACnet/IP device (`bacnet`): the BVLC and NPDU, answers, and the values in them.
pub fn bacnet(bytes: &[u8]) {
    crate::bacnet::replay(bytes);
}

/// A CAN frame's data with signals decoded from it, and messages to write as frames (`can`).
pub fn can(bytes: &[u8]) {
    crate::can::replay(bytes);
}

/// What rosbridge sends (`ros2`): WebSocket frames, and the rosbridge messages in them.
pub fn ros2(bytes: &[u8]) {
    crate::ros2::replay(bytes);
}

/// Replication messages from PostgreSQL (`postgres_cdc`): frames, changes, and the messages they become.
pub fn postgres_replication(chunks: Vec<Bytes>) {
    crate::postgres::replay(chunks);
}

/// Binary log events from MySQL (`mysql_cdc`), with or without their CRC32: events, tables, rows and messages.
pub fn mysql_binlog(checksum: bool, chunks: Vec<Bytes>) {
    crate::mysql::replay(checksum, chunks);
}

/// What a NATS server sends (`device_connect`): its protocol's lines and messages, in pieces of every size.
pub fn nats(bytes: &[u8]) {
    crate::nats::replay(bytes);
}
