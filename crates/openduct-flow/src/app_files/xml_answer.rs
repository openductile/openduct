// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An app's answer in XML, read into records - so `result`, `items`, `error` and `output` read it as they read
//! JSON. The answer is a record of one field, its root element by its name; an element that holds only text is that
//! text (null when it holds none); one with attributes or elements in it is a record of them, by their names (without
//! a namespace's prefix), an element repeated being a list of them in order, and its own text the field `text`. Every
//! value is text, as XML's are: `double(value.total)` for a number.

use serde_json::{Map, Value as Json};

use crate::files::xml::{Event, Reader};

/// The deepest an answer's elements are read, as deep as a JSON answer is.
const DEEPEST: usize = 128;

/// Whether an answer's content type says it is XML: `application/xml` or `text/xml` (RFC 7303). A type that is XML
/// underneath (`image/svg+xml`, `application/atom+xml`) is read so only when the action says `response: xml`.
pub(super) fn is_xml(content_type: &str) -> bool {
    let media = content_type.split(';').next().unwrap_or_default().trim();
    media.eq_ignore_ascii_case("application/xml") || media.eq_ignore_ascii_case("text/xml")
}

/// An element being read: its name, attributes, the elements in it (by name, in order) and its text.
struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<(String, Json)>,
    text: String,
}

impl Element {
    fn new(name: &str, attributes: Vec<(&str, String)>) -> Self {
        Self {
            name: name.to_owned(),
            attributes: attributes.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
            children: Vec::new(),
            text: String::new(),
        }
    }

    /// The element as a value: its text alone, or a record of its attributes, its elements and its text.
    fn value(self) -> Json {
        if self.attributes.is_empty() && self.children.is_empty() {
            return if self.text.trim().is_empty() {
                Json::Null
            } else {
                Json::String(self.text)
            };
        }
        // Elements by name, in the order each first came: one alone is itself, more a list.
        let mut grouped: Vec<(String, Vec<Json>)> = Vec::new();
        for (name, value) in self.children {
            match grouped.iter_mut().find(|(n, _)| *n == name) {
                Some((_, values)) => values.push(value),
                None => grouped.push((name, vec![value])),
            }
        }
        let mut record = Map::new();
        for (name, mut values) in grouped {
            let value = if values.len() == 1 {
                values.pop().unwrap_or(Json::Null)
            } else {
                Json::Array(values)
            };
            record.insert(name, value);
        }
        // An attribute of an element's name is `@name`; text, when `text` is taken, `#text`.
        for (name, value) in self.attributes {
            let key = if record.contains_key(&name) {
                format!("@{name}")
            } else {
                name
            };
            record.insert(key, Json::String(value));
        }
        let text = self.text.trim();
        if !text.is_empty() {
            let key = if record.contains_key("text") {
                "#text"
            } else {
                "text"
            };
            record.insert(key.to_owned(), Json::String(text.to_owned()));
        }
        Json::Object(record)
    }
}

/// The records `text` holds, read as XML; why not, when it is not XML (an element left open or closed by another, no
/// element at all, or more than one at the top).
pub(super) fn records(text: &str) -> Result<Json, String> {
    let mut reader = Reader::new(text);
    let mut open: Vec<Element> = Vec::new();
    let mut root: Option<(String, Json)> = None;
    while let Some(event) = reader.next_event() {
        match event {
            Event::Open {
                name,
                attributes,
                empty,
            } => {
                if open.is_empty() && root.is_some() {
                    return Err(format!(
                        "the answer is not XML: <{name}> after its one top element"
                    ));
                }
                if open.len() >= DEEPEST {
                    return Err(format!("the answer is more than {DEEPEST} elements deep"));
                }
                open.push(Element::new(name, attributes));
                if empty {
                    close(&mut open, &mut root, name)?;
                }
            }
            Event::Close(name) => close(&mut open, &mut root, name)?,
            Event::Text(t) => {
                if let Some(element) = open.last_mut() {
                    element.text.push_str(&t);
                }
            }
        }
    }
    if let Some(left) = open.last() {
        return Err(format!("the answer is not XML: <{}> is never closed", left.name));
    }
    let (name, value) = root.ok_or("the answer is not XML: it has no element")?;
    Ok(Json::Object(Map::from_iter([(name, value)])))
}

/// Closes the element open last, which must be `name`: its value goes into the element it is in, or is the root.
fn close(open: &mut Vec<Element>, root: &mut Option<(String, Json)>, name: &str) -> Result<(), String> {
    let element = open
        .pop()
        .ok_or_else(|| format!("the answer is not XML: </{name}> closes nothing"))?;
    if element.name != name {
        return Err(format!(
            "the answer is not XML: <{}> is closed by </{name}>",
            element.name
        ));
    }
    let element_name = element.name.clone();
    let value = element.value();
    match open.last_mut() {
        Some(parent) => parent.children.push((element_name, value)),
        None => *root = Some((element_name, value)),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use serde_json::json;

    #[test]
    fn elements_attributes_repeated_elements_and_text_become_fields() {
        let text = r#"<?xml version="1.0" encoding="UTF-8"?>
<response xmlns:x="urn:example">
  <returncode>SUCCESS</returncode>
  <meetings>
    <meeting id="m1" running="true"><name>Weekly &amp; plans</name><attendees/></meeting>
    <meeting id="m2"><x:name><![CDATA[Board <2026>]]></x:name></meeting>
  </meetings>
  <price currency="EUR">12.50</price>
  <total>3</total>
  <note> </note>
</response>"#;
        assert_eq!(
            records(text).unwrap(),
            json!({ "response": {
                "returncode": "SUCCESS",
                "meetings": { "meeting": [
                    { "id": "m1", "running": "true", "name": "Weekly & plans", "attendees": null },
                    { "id": "m2", "name": "Board <2026>" }
                ] },
                "price": { "currency": "EUR", "text": "12.50" },
                "total": "3",
                "note": null
            } })
        );
        // One element alone is not a list; a name taken twice keeps both.
        assert_eq!(
            records("<list><item id='1' text='t'><id>9</id>hello</item></list>").unwrap(),
            json!({ "list": { "item": { "id": "9", "@id": "1", "text": "t", "#text": "hello" } } })
        );
    }

    #[test]
    fn what_is_not_xml_is_said() {
        let deep = "<a>".repeat(200);
        for (text, said) in [
            ("<a><b></a>", "<b> is closed by </a>"),
            ("<a>", "<a> is never closed"),
            ("</a>", "</a> closes nothing"),
            ("just text", "it has no element"),
            ("<a/><b/>", "<b> after its one top element"),
            (deep.as_str(), "more than 128 elements deep"),
        ] {
            let e = records(text).unwrap_err();
            assert!(e.contains(said), "{text}: {e}");
        }
        assert!(is_xml("text/xml; charset=utf-8") && is_xml("Application/XML"));
        assert!(!is_xml("image/svg+xml") && !is_xml("application/json"));
    }
}

#[cfg(test)]
mod app_tests {
    #![allow(clippy::unwrap_used)]
    use crate::app_files::{AppDef, recorded};

    /// A conferencing service that answers in XML: its meetings, and a refusal in its own words.
    const MEET: &str = r#"
app: meet_test
name: Meet
hosts: [meet.example]
base_url: https://meet.example/api
sign_in:
  - id: meet_test
    label: A shared secret
    fields:
      - { name: secret, label: The secret, secret: true }
    query: { key: "{{ credential.secret }}" }
error: "has(value.response) && value.response.returncode == 'FAILED' ? value.response.message : null"
actions:
  meetings:
    label: Meetings
    method: GET
    path: /getMeetings
    items: value.response.meetings.meeting
  meeting:
    label: A meeting
    method: GET
    path: /getMeetingInfo
    query: { meetingID: "{{ input.id }}" }
    inputs:
      - { name: id, label: Its id, required: true }
    response: xml
    result: "{'id': value.response.meetingID, 'running': value.response.running == 'true', 'people': int(value.response.participantCount)}"
"#;

    const LISTED: &str = r#"
action: meetings
credential: { secret: made-up-secret }
exchanges:
  - sent: { method: GET, url: "https://meet.example/api/getMeetings", query: { key: made-up-secret } }
    answer:
      headers: { content-type: text/xml;charset=utf-8 }
      body: |
        <response><returncode>SUCCESS</returncode><meetings>
          <meeting><meetingID>m1</meetingID><running>true</running></meeting>
          <meeting><meetingID>m2</meetingID><running>false</running></meeting>
        </meetings></response>
result: [{ meetingID: m1, running: "true" }, { meetingID: m2, running: "false" }]
"#;

    #[test]
    fn an_xml_answer_is_read_as_records_by_its_type_or_as_the_action_says() {
        let app = AppDef::parse(MEET, "meet.yaml").unwrap();
        // By its content type: a list's items.
        recorded::check(&app, LISTED, "listed.yaml").unwrap();
        // One meeting alone is one item, not a list of one to unwrap.
        let one = LISTED.replace(
            "          <meeting><meetingID>m2</meetingID><running>false</running></meeting>\n",
            "",
        );
        let one = one.replace(", { meetingID: m2, running: \"false\" }", "");
        recorded::check(&app, &one, "one.yaml").unwrap();
        // As the action says, whatever the type: a result made of its fields.
        let info = r#"
action: meeting
credential: { secret: made-up-secret }
input: { id: m1 }
exchanges:
  - sent: { method: GET }
    answer:
      headers: { content-type: text/plain }
      body: "<response><returncode>SUCCESS</returncode><meetingID>m1</meetingID><running>true</running><participantCount>4</participantCount></response>"
result: { id: m1, running: true, people: 4 }
"#;
        recorded::check(&app, info, "info.yaml").unwrap();
        // A refusal in XML, in the service's words.
        let refused = info
            .replace(
                "<returncode>SUCCESS</returncode><meetingID>m1</meetingID><running>true</running><participantCount>4</participantCount>",
                "<returncode>FAILED</returncode><messageKey>notFound</messageKey><message>We could not find a meeting with that meeting ID</message>",
            )
            .replace("result: { id: m1, running: true, people: 4 }", "error: could not find a meeting");
        recorded::check(&app, &refused, "refused.yaml").unwrap();
        // An answer the action says is XML and is not: said.
        let garbled = info.replace("<response>", "<response><oops>");
        let e = recorded::check(&app, &garbled, "garbled.yaml").unwrap_err();
        assert!(e.contains("is not XML"), "{e}");
        // `response: text` keeps an XML answer as its text.
        let text = AppDef::parse(
            &MEET.replace(
                "    items: value.response.meetings.meeting\n",
                "    response: text\n",
            ),
            "meet.yaml",
        )
        .unwrap();
        let kept = LISTED.replace(
            "result: [{ meetingID: m1, running: \"true\" }, { meetingID: m2, running: \"false\" }]",
            "result: \"<response><returncode>SUCCESS</returncode><meetings>\\n  <meeting><meetingID>m1</meetingID><running>true</running></meeting>\\n  <meeting><meetingID>m2</meetingID><running>false</running></meeting>\\n</meetings></response>\\n\"",
        );
        recorded::check(&text, &kept, "kept.yaml").unwrap();
    }
}
