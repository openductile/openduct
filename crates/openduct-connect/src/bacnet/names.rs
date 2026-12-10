// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The names BACnet gives its object types, properties, errors, rejections and aborts (ASHRAE 135, clause 21), so
//! settings can name them as people write them and errors can say them in words.

/// Object types by number, as written in settings (`analog-input`).
const OBJECT_TYPES: &[(u16, &str)] = &[
    (0, "analog-input"),
    (1, "analog-output"),
    (2, "analog-value"),
    (3, "binary-input"),
    (4, "binary-output"),
    (5, "binary-value"),
    (6, "calendar"),
    (7, "command"),
    (8, "device"),
    (9, "event-enrollment"),
    (10, "file"),
    (11, "group"),
    (12, "loop"),
    (13, "multi-state-input"),
    (14, "multi-state-output"),
    (15, "notification-class"),
    (16, "program"),
    (17, "schedule"),
    (18, "averaging"),
    (19, "multi-state-value"),
    (20, "trend-log"),
    (21, "life-safety-point"),
    (22, "life-safety-zone"),
    (23, "accumulator"),
    (24, "pulse-converter"),
    (25, "event-log"),
    (26, "global-group"),
    (27, "trend-log-multiple"),
    (28, "load-control"),
    (29, "structured-view"),
    (30, "access-door"),
    (31, "timer"),
    (32, "access-credential"),
    (33, "access-point"),
    (34, "access-rights"),
    (35, "access-user"),
    (36, "access-zone"),
    (37, "credential-data-input"),
    (39, "bitstring-value"),
    (40, "characterstring-value"),
    (41, "date-pattern-value"),
    (42, "date-value"),
    (43, "datetime-pattern-value"),
    (44, "datetime-value"),
    (45, "integer-value"),
    (46, "large-analog-value"),
    (47, "octetstring-value"),
    (48, "positive-integer-value"),
    (49, "time-pattern-value"),
    (50, "time-value"),
    (51, "notification-forwarder"),
    (52, "alert-enrollment"),
    (53, "channel"),
    (54, "lighting-output"),
    (55, "binary-lighting-output"),
    (56, "network-port"),
];

/// Properties by number: the ones read most often. Any other is given by its number.
const PROPERTIES: &[(u32, &str)] = &[
    (4, "active-text"),
    (12, "application-software-version"),
    (15, "change-of-state-count"),
    (16, "change-of-state-time"),
    (17, "notification-class"),
    (22, "cov-increment"),
    (24, "daylight-savings-status"),
    (25, "deadband"),
    (28, "description"),
    (33, "elapsed-active-time"),
    (35, "event-enable"),
    (36, "event-state"),
    (40, "feedback-value"),
    (44, "firmware-revision"),
    (45, "high-limit"),
    (46, "inactive-text"),
    (52, "limit-enable"),
    (56, "local-date"),
    (57, "local-time"),
    (58, "location"),
    (59, "low-limit"),
    (62, "max-apdu-length-accepted"),
    (65, "max-pres-value"),
    (69, "min-pres-value"),
    (70, "model-name"),
    (74, "number-of-states"),
    (75, "object-identifier"),
    (76, "object-list"),
    (77, "object-name"),
    (79, "object-type"),
    (81, "out-of-service"),
    (84, "polarity"),
    (85, "present-value"),
    (87, "priority-array"),
    (98, "protocol-version"),
    (103, "reliability"),
    (104, "relinquish-default"),
    (106, "resolution"),
    (107, "segmentation-supported"),
    (110, "state-text"),
    (111, "status-flags"),
    (112, "system-status"),
    (113, "time-delay"),
    (117, "units"),
    (118, "update-interval"),
    (119, "utc-offset"),
    (120, "vendor-identifier"),
    (121, "vendor-name"),
    (139, "protocol-revision"),
    (141, "record-count"),
    (145, "total-record-count"),
];

/// The properties that name several at once (all, required, optional): ReadPropertyMultiple's shorthands, which
/// answer with many values where one is asked for.
const SHORTHANDS: &[u32] = &[8, 80, 105];

const ERROR_CLASSES: &[&str] = &[
    "device",
    "object",
    "property",
    "resources",
    "security",
    "services",
    "vt",
    "communication",
];

const ERROR_CODES: &[(u32, &str)] = &[
    (0, "other"),
    (1, "authentication failed"),
    (2, "configuration in progress"),
    (3, "device busy"),
    (4, "dynamic creation not supported"),
    (5, "file access denied"),
    (6, "incompatible security levels"),
    (7, "inconsistent parameters"),
    (8, "inconsistent selection criterion"),
    (9, "invalid data type"),
    (10, "invalid file access method"),
    (11, "invalid file start position"),
    (12, "invalid operator name"),
    (13, "invalid parameter data type"),
    (14, "invalid time stamp"),
    (15, "key generation error"),
    (16, "missing required parameter"),
    (17, "no objects of specified type"),
    (18, "no space for object"),
    (19, "no space to add list element"),
    (20, "no space to write property"),
    (21, "no VT sessions available"),
    (22, "property is not a list"),
    (23, "object deletion not permitted"),
    (24, "object identifier already exists"),
    (25, "operational problem"),
    (26, "password failure"),
    (27, "read access denied"),
    (28, "security not supported"),
    (29, "service request denied"),
    (30, "timeout"),
    (31, "unknown object"),
    (32, "unknown property"),
    (34, "unknown VT class"),
    (35, "unknown VT session"),
    (36, "unsupported object type"),
    (37, "value out of range"),
    (38, "VT session already closed"),
    (39, "VT session termination failure"),
    (40, "write access denied"),
    (41, "character set not supported"),
    (42, "invalid array index"),
    (43, "COV subscription failed"),
    (44, "not a COV property"),
    (45, "optional functionality not supported"),
    (46, "invalid configuration data"),
    (47, "datatype not supported"),
    (48, "duplicate name"),
    (49, "duplicate object id"),
    (50, "property is not an array"),
];

const REJECT_REASONS: &[&str] = &[
    "other",
    "buffer overflow",
    "inconsistent parameters",
    "invalid parameter data type",
    "invalid tag",
    "missing required parameter",
    "parameter out of range",
    "too many arguments",
    "undefined enumeration",
    "unrecognized service",
];

const ABORT_REASONS: &[&str] = &[
    "other",
    "buffer overflow",
    "invalid APDU in this state",
    "preempted by a higher priority task",
    "segmentation not supported",
    "security error",
    "insufficient security",
    "window size out of range",
    "application exceeded reply time",
    "out of resources",
    "TSM timeout",
    "APDU too long",
];

/// `analog-input`, `analog_input`, `Analog-Input` and `0` all name type 0. Proprietary types are 128 to 1023.
pub(crate) fn object_type(text: &str) -> Option<u16> {
    let wanted = text.trim().to_ascii_lowercase().replace('_', "-");
    if let Ok(n) = wanted.parse::<u16>() {
        return (n < 1024).then_some(n);
    }
    OBJECT_TYPES
        .iter()
        .find(|(_, name)| *name == wanted)
        .map(|(n, _)| *n)
}

pub(crate) fn object_type_name(kind: u16) -> String {
    OBJECT_TYPES
        .iter()
        .find(|(n, _)| *n == kind)
        .map_or_else(|| kind.to_string(), |(_, name)| (*name).to_owned())
}

/// A property by name (`present-value`, `present_value`) or number, up to 4194303. The shorthands that name
/// several properties are refused: each value is one property.
pub(crate) fn property(text: &str) -> Option<u32> {
    let wanted = text.trim().to_ascii_lowercase().replace('_', "-");
    let n = match wanted.parse::<u32>() {
        Ok(n) => n,
        Err(_) => PROPERTIES
            .iter()
            .find(|(_, name)| *name == wanted)
            .map(|(n, _)| *n)?,
    };
    (n <= 4_194_303 && !SHORTHANDS.contains(&n)).then_some(n)
}

pub(crate) fn property_name(property: u32) -> String {
    PROPERTIES
        .iter()
        .find(|(n, _)| *n == property)
        .map_or_else(|| format!("property {property}"), |(_, name)| (*name).to_owned())
}

/// An Error PDU in words: `unknown object (object error)`.
pub(crate) fn error(class: u32, code: u32) -> String {
    let class_name = usize::try_from(class)
        .ok()
        .and_then(|c| ERROR_CLASSES.get(c))
        .map_or_else(|| format!("class {class}"), |c| (*c).to_owned());
    let code_name = ERROR_CODES
        .iter()
        .find(|(n, _)| *n == code)
        .map_or_else(|| format!("error code {code}"), |(_, name)| (*name).to_owned());
    format!("{code_name} ({class_name} error)")
}

pub(crate) fn reject(reason: u8) -> String {
    REJECT_REASONS
        .get(usize::from(reason))
        .map_or_else(|| format!("reason {reason}"), |r| (*r).to_owned())
}

pub(crate) fn abort(reason: u8) -> String {
    ABORT_REASONS
        .get(usize::from(reason))
        .map_or_else(|| format!("reason {reason}"), |r| (*r).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_as_people_write_them() {
        assert_eq!(object_type("analog-input"), Some(0));
        assert_eq!(object_type("Binary_Output"), Some(4));
        assert_eq!(object_type("130"), Some(130));
        assert_eq!(object_type("1024"), None);
        assert_eq!(object_type("analog-inptu"), None);
        assert_eq!(property("present_value"), Some(85));
        assert_eq!(property("Status-Flags"), Some(111));
        assert_eq!(property("512"), Some(512));
        assert_eq!(property("8"), None);
        assert_eq!(object_type_name(19), "multi-state-value");
        assert_eq!(object_type_name(600), "600");
        assert_eq!(property_name(85), "present-value");
        assert_eq!(property_name(9999), "property 9999");
        assert_eq!(error(1, 31), "unknown object (object error)");
        assert_eq!(error(9, 99), "error code 99 (class 9 error)");
        assert_eq!(reject(9), "unrecognized service");
        assert_eq!(abort(4), "segmentation not supported");
        assert_eq!(abort(200), "reason 200");
    }
}
