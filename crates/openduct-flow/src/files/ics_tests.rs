// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

use super::*;

/// A calendar as a calendar program exports it: a zone defined, lines folded, an event in a named zone with
/// people and a reminder, an all-day one, one that repeats in UTC with a length instead of an end.
const EXPORTED: &str = "BEGIN:VCALENDAR\r\nPRODID:-//Example Corp//Calendar 1.0//EN\r\nVERSION:2.0\r\n\
X-WR-CALNAME:Team\\, shared\r\nBEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\n\
TZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\n\
DTSTART;TZID=Europe/Berlin:20261204T090000\r\nDTEND;TZID=Europe/Berlin:20261204T103000\r\n\
UID:abc-123@calendar.example\r\nSUMMARY:Planning\\; Q1\r\nDESCRIPTION:Agenda:\\n1. Budget\\, people\\n2. Road \r\n \
map with a long line that goes on \r\n\tand on\r\nLOCATION:Room 4\r\n\
ORGANIZER;CN=Ada Example:mailto:ada@example.com\r\nATTENDEE;CN=\"Lee, Grace\";PARTSTAT=ACCEPTED;ROLE=REQ-PARTICIPANT:\r\n \
mailto:grace@example.com\r\nATTENDEE;PARTSTAT=NEEDS-ACTION:MAILTO:bob@example.com\r\nCATEGORIES:Work,Planning\r\n\
STATUS:confirmed\r\nCREATED:20261101T120000Z\r\nLAST-MODIFIED:20261102T080000Z\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\n\
DESCRIPTION:Reminder\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:day@calendar.example\r\n\
DTSTART;VALUE=DATE:20261224\r\nSUMMARY:Office closed\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:weekly@calendar.example\r\n\
DTSTART:20261207T080000Z\r\nDURATION:PT45M\r\nRRULE:FREQ=WEEKLY;BYDAY=MO;COUNT=10\r\nSUMMARY:Stand-up\r\n\
URL:https://meet.example.com/standup\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:elsewhere@calendar.example\r\n\
DTSTART;TZID=\"W. Europe Standard Time\":20261205T140000\r\nDTEND;TZID=/example.org/20050126_1/America/New_York:\r\n \
20261205T150000\r\nSUMMARY:Call\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

#[test]
fn a_calendar_s_events_read_as_a_calendar_program_shows_them() {
    let read = read(EXPORTED).unwrap();
    assert_eq!(read["count"], 4);
    assert_eq!(read["calendar"], "Team, shared");
    let events = read["events"].as_array().unwrap();
    assert_eq!(
        events[0],
        json!({
            "uid": "abc-123@calendar.example", "summary": "Planning; Q1",
            "description": "Agenda:\n1. Budget, people\n2. Road map with a long line that goes on and on",
            "location": "Room 4", "start": "2026-12-04T09:00:00+01:00", "end": "2026-12-04T10:30:00+01:00",
            "all_day": false, "timezone": "Europe/Berlin", "status": "CONFIRMED",
            "organizer": "ada@example.com", "organizer_name": "Ada Example",
            "attendees": [
                { "email": "grace@example.com", "name": "Lee, Grace", "response": "accepted" },
                { "email": "bob@example.com", "name": null, "response": "needs-action" },
            ],
            "categories": ["Work", "Planning"], "url": null, "recurrence": null,
            "created": "2026-11-01T12:00:00Z", "updated": "2026-11-02T08:00:00Z",
        })
    );
    // An all-day event lasts its day.
    assert_eq!(events[1]["start"], "2026-12-24");
    assert_eq!(events[1]["end"], "2026-12-25");
    assert_eq!(events[1]["all_day"], true);
    // A length instead of an end; how it repeats, as written.
    assert_eq!(events[2]["start"], "2026-12-07T08:00:00Z");
    assert_eq!(events[2]["end"], "2026-12-07T08:45:00Z");
    assert_eq!(events[2]["recurrence"], "FREQ=WEEKLY;BYDAY=MO;COUNT=10");
    assert_eq!(events[2]["url"], "https://meet.example.com/standup");
    // A zone not known by its name stays the time written, with the name; one with a path before it is known.
    assert_eq!(events[3]["start"], "2026-12-05T14:00:00");
    assert_eq!(events[3]["timezone"], "W. Europe Standard Time");
    assert_eq!(events[3]["end"], "2026-12-05T15:00:00-05:00");
    // Lines ended by a line feed alone read the same.
    assert_eq!(super::read(&EXPORTED.replace("\r\n", "\n")).unwrap(), read);
}

#[test]
fn events_written_read_back_and_fold_as_the_format_says() {
    let events = Value::parse_json(
        r#"[
          { "summary": "Planning; Q1, all", "start": "2026-12-04T09:00:00", "end": "2026-12-04T10:30",
            "timezone": "Europe/Berlin", "description": "Agenda:\n1. Budget\n2. A very long line that has to be folded because it is longer than seventy five bytes ✓✓✓",
            "location": "Room 4", "status": "confirmed", "uid": "fixed@shop.example",
            "organizer": { "email": "ada@example.com", "name": "Ada \"the\" Example" },
            "attendees": ["mailto:grace@example.com", { "email": "bob@example.com" }, null],
            "categories": "Work, Planning", "recurrence": "FREQ=WEEKLY;BYDAY=MO", "ignored": "extra field" },
          { "summary": "Office closed", "start": "2026-12-24", "end": "2026-12-25" },
          { "summary": "In UTC", "start": "2026-12-07T08:00:00+01:00", "url": "https://meet.example.com/a" }
        ]"#,
    )
    .unwrap();
    let now = Utc.with_ymd_and_hms(2026, 12, 4, 7, 0, 0).unwrap();
    let written = String::from_utf8(write(&events, now).unwrap()).unwrap();
    for line in written.split("\r\n") {
        assert!(line.len() <= FOLD, "{line}");
    }
    assert!(written.starts_with("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//OpenDuct//Calendar//EN\r\n"));
    assert!(
        written.contains("DTSTART:20261204T080000Z\r\nDTEND:20261204T093000Z\r\n"),
        "{written}"
    );
    assert!(written.contains("DTSTAMP:20261204T070000Z"));
    assert!(written.contains("ORGANIZER;CN=\"Ada the Example\":mailto:ada@example.com"));
    assert!(written.contains("DTSTART;VALUE=DATE:20261224\r\nDTEND;VALUE=DATE:20261225"));
    assert!(written.ends_with("END:VEVENT\r\nEND:VCALENDAR\r\n"));
    let read = read(&written).unwrap();
    let back = read["events"].as_array().unwrap();
    assert_eq!(back.len(), 3);
    assert_eq!(back[0]["summary"], "Planning; Q1, all");
    assert_eq!(back[0]["start"], "2026-12-04T08:00:00Z");
    assert_eq!(back[0]["uid"], "fixed@shop.example");
    assert_eq!(
        back[0]["description"],
        "Agenda:\n1. Budget\n2. A very long line that has to be folded because it is longer than seventy five bytes ✓✓✓"
    );
    assert_eq!(back[0]["attendees"][1]["email"], "bob@example.com");
    assert_eq!(back[0]["categories"], json!(["Work", "Planning"]));
    assert_eq!(back[0]["recurrence"], "FREQ=WEEKLY;BYDAY=MO");
    assert_eq!(back[1]["all_day"], true);
    assert_eq!(back[2]["start"], "2026-12-07T07:00:00Z");
    // Without a uid, one made from the event: the same event, the same uid, so a calendar updates it.
    let again = String::from_utf8(write(&events, now).unwrap()).unwrap();
    assert_eq!(super::read(&again).unwrap()["events"][1]["uid"], back[1]["uid"]);
    assert!(back[1]["uid"].as_str().unwrap().ends_with("@openduct"));
}

#[test]
fn what_is_not_a_calendar_or_an_event_is_refused_saying_why() {
    assert!(read("hello").unwrap_err().contains("not a calendar"));
    let deep = format!("BEGIN:VCALENDAR\n{}", "BEGIN:X\n".repeat(30));
    assert!(read(&deep).unwrap_err().contains("nested more than 20 deep"));
    let now = Utc::now();
    let one = |json: &str| {
        write(&Value::parse_json(json).unwrap(), now)
            .map(|_| ())
            .unwrap_err()
    };
    assert!(one(r#"[{"summary": "no start"}]"#).contains("rows[0].start: when the event starts"));
    assert!(one(r#"[{"start": "next tuesday"}]"#).contains("not \"next tuesday\""));
    assert!(
        one(r#"[{"start": "2026-12-04T09:00", "timezone": "Mars/Olympus"}]"#).contains("not a time zone")
    );
    assert!(
        one(r#"[{"start": "2026-12-04", "end": "2026-12-04T10:00:00Z"}]"#)
            .contains("a day when start is a day")
    );
    assert!(
        one(r#"[{"start": "2026-12-04", "status": "maybe"}]"#).contains("tentative, confirmed or cancelled")
    );
    assert!(one(r#"[{"start": "2026-12-04", "recurrence": "FREQ=DAILY\r\nX-EVIL:1"}]"#).contains("a rule"));
    assert!(one(r#"[{"start": "2026-12-04", "recurrence": "every day"}]"#).contains("a rule"));
    assert!(one(r#"["just text"]"#).contains("rows[0]: an event"));
    assert!(one(r#"{"start": "2026-12-04"}"#).contains("rows: a list of events"));
    // Text that would start a new line in the file stays inside its field.
    let sneaky =
        Value::parse_json(r#"[{"start": "2026-12-04", "summary": "a\r\nATTENDEE:mailto:x@evil.example"}]"#)
            .unwrap();
    let written = String::from_utf8(write(&sneaky, now).unwrap()).unwrap();
    assert!(!written.contains("\r\nATTENDEE"), "{written}");
    assert!(written.contains("SUMMARY:a\\nATTENDEE:mailto:x@evil.example"));
    assert_eq!(duration("-PT15M"), Some(Duration::minutes(-15)));
    assert_eq!(duration("P1W2DT3H"), Some(Duration::hours(7 * 24 + 48 + 3)));
    assert_eq!(duration("PT"), Some(Duration::zero()));
    assert_eq!(duration("P1H"), None);
    assert_eq!(duration("P9999999999D"), None);
}
