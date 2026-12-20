// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An e-invoice's XML read into a tree, as hostile input. Nothing outside the text is ever read: a DTD (`<!DOCTYPE`)
//! or an entity declaration is refused, not passed over, so no entity can reach a file, an address or grow the
//! document; only XML's five named entities and numbered characters are understood, and any other is refused. The
//! text is at most [`MAX_XML`] bytes, [`MAX_DEPTH`] levels deep and [`MAX_ELEMENTS`] elements. Names are kept
//! without their prefix (`cbc:ID` is `ID`); the namespaces an element declares are kept beside it, so the root's own
//! is known.

/// The most bytes of XML read.
pub(crate) const MAX_XML: usize = 10 * 1024 * 1024;
/// The deepest elements nest: an e-invoice's go about a dozen levels down.
pub(crate) const MAX_DEPTH: usize = 64;
/// The most elements read.
pub(crate) const MAX_ELEMENTS: usize = 200_000;
/// The most attributes one element has.
const MAX_ATTRIBUTES: usize = 64;
/// The longest name of an element or an attribute.
const MAX_NAME: usize = 256;

/// An element: its name without a prefix, its prefix, its attributes (namespace declarations apart), the
/// namespaces it declares, its text and its elements.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) prefix: String,
    pub(crate) attributes: Vec<(String, String)>,
    pub(crate) namespaces: Vec<(String, String)>,
    pub(crate) text: String,
    pub(crate) children: Vec<Element>,
}

impl Element {
    /// Its first element of this name.
    pub(crate) fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Its elements of this name.
    pub(crate) fn all<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Element> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }

    /// The element down a path of names, the first of each name.
    pub(crate) fn at(&self, path: &[&str]) -> Option<&Element> {
        path.iter().try_fold(self, |here, name| here.child(name))
    }

    /// Every element down a path: each of each name.
    pub(crate) fn every<'a>(&'a self, path: &[&str]) -> Vec<&'a Element> {
        let mut here = vec![self];
        for name in path {
            here = here
                .into_iter()
                .flat_map(|e| e.children.iter().filter(|c| c.name == *name))
                .collect();
        }
        here
    }

    /// The text of the element down a path, trimmed; `None` when it is not there or empty.
    pub(crate) fn text_at(&self, path: &[&str]) -> Option<String> {
        self.at(path).and_then(Element::own_text)
    }

    /// Its own text, trimmed; `None` when empty.
    pub(crate) fn own_text(&self) -> Option<String> {
        let t = self.text.trim();
        (!t.is_empty()).then(|| t.to_owned())
    }

    /// An attribute's value, by its name without a prefix.
    pub(crate) fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// The namespace its name is in, when it declares it itself (as an e-invoice's root does).
    pub(crate) fn namespace(&self) -> Option<&str> {
        self.namespaces
            .iter()
            .find(|(p, _)| *p == self.prefix)
            .map(|(_, uri)| uri.as_str())
    }
}

/// Bytes as text: UTF-8 (with or without its mark), UTF-16 with its mark, or the encoding the declaration names.
pub(crate) fn decode(bytes: &[u8]) -> Result<String, String> {
    if bytes.len() > MAX_XML {
        return Err(format!("refused: XML of more than {MAX_XML} bytes"));
    }
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _, broken) = encoding.decode(bytes);
        return if broken {
            Err(format!("the XML is not {} text", encoding.name()))
        } else {
            Ok(text.into_owned())
        };
    }
    // The declaration is ASCII in every encoding an e-invoice may be in.
    let head = String::from_utf8_lossy(bytes.get(..200).unwrap_or(bytes)).into_owned();
    let declared = head
        .strip_prefix("<?xml")
        .and_then(|d| d.split("?>").next())
        .and_then(|d| d.split_once("encoding"))
        .and_then(|(_, rest)| {
            let rest = rest.trim_start().strip_prefix('=')?.trim_start();
            let quote = rest.chars().next().filter(|q| *q == '"' || *q == '\'')?;
            rest.get(1..)?.split(quote).next().map(str::to_owned)
        });
    let encoding = declared
        .as_deref()
        .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    let (text, broken) = encoding.decode_without_bom_handling(bytes);
    if broken {
        return Err(format!("the XML is not {} text", encoding.name()));
    }
    Ok(text.into_owned())
}

/// Text with XML's own entities decoded; any other entity is refused.
fn entities(raw: &str) -> Result<String, String> {
    if !raw.contains('&') {
        return Ok(raw.to_owned());
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let after = rest.get(at + 1..).unwrap_or_default();
        let end = after
            .find(';')
            .filter(|e| *e <= 12)
            .ok_or("refused: an & that starts no entity")?;
        let name = after.get(..end).unwrap_or_default();
        let c = match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            n => n
                .strip_prefix("#x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| n.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32)
                .filter(|c| *c != '\0')
                .ok_or_else(|| {
                    format!("refused: the entity &{n}; is not one of XML's own, and entities are not read")
                })?,
        };
        out.push(c);
        rest = after.get(end + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    Ok(out)
}

struct Parser<'a> {
    text: &'a str,
    at: usize,
    elements: usize,
}

fn name_char(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, '/' | '>' | '=' | '<' | '"' | '\'')
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Past what ends with `close`, or an error saying what was not closed.
    fn past(&mut self, close: &str, what: &str) -> Result<(), String> {
        let end = self
            .rest()
            .find(close)
            .ok_or_else(|| format!("the XML is cut short: {what} is not closed"))?;
        self.at += end + close.len();
        Ok(())
    }

    /// A DTD or an entity declaration, which is refused wherever it is.
    fn refuse_declarations(&self) -> Result<(), String> {
        let rest = self.rest();
        if rest.get(..9).is_some_and(|d| d.eq_ignore_ascii_case("<!DOCTYPE")) {
            return Err("refused: a DTD (<!DOCTYPE>) - an e-invoice has none, and none is read".to_owned());
        }
        if rest.starts_with("<!") && !rest.starts_with("<!--") && !rest.starts_with("<![CDATA[") {
            return Err(
                "refused: a declaration (<!...>) - an e-invoice has none, and none is read".to_owned(),
            );
        }
        Ok(())
    }

    /// Comments, processing instructions and space before or after the root.
    fn misc(&mut self) -> Result<(), String> {
        loop {
            self.skip_space();
            self.refuse_declarations()?;
            if self.rest().starts_with("<!--") {
                self.past("-->", "a comment")?;
            } else if self.rest().starts_with("<?") {
                self.past("?>", "a processing instruction")?;
            } else {
                return Ok(());
            }
        }
    }

    fn name(&mut self) -> Result<String, String> {
        let rest = self.rest();
        let end = rest.find(|c: char| !name_char(c)).unwrap_or(rest.len());
        if end == 0 || end > MAX_NAME {
            return Err("the XML is not well formed: a name is missing or too long".to_owned());
        }
        let name = rest.get(..end).unwrap_or_default().to_owned();
        self.at += end;
        Ok(name)
    }

    fn element(&mut self, depth: usize) -> Result<Element, String> {
        // The root is at depth 0: one more level than its depth.
        if depth >= MAX_DEPTH {
            return Err(format!("refused: XML more than {MAX_DEPTH} levels deep"));
        }
        self.elements += 1;
        if self.elements > MAX_ELEMENTS {
            return Err(format!("refused: XML of more than {MAX_ELEMENTS} elements"));
        }
        self.at += 1; // <
        let qualified = self.name()?;
        let (prefix, name) = match qualified.split_once(':') {
            Some((p, n)) => (p.to_owned(), n.to_owned()),
            None => (String::new(), qualified.clone()),
        };
        let mut element = Element {
            name,
            prefix,
            ..Element::default()
        };
        loop {
            self.skip_space();
            let rest = self.rest();
            if rest.starts_with("/>") {
                self.at += 2;
                return Ok(element);
            }
            if rest.starts_with('>') {
                self.at += 1;
                break;
            }
            if element.attributes.len() + element.namespaces.len() >= MAX_ATTRIBUTES {
                return Err(format!(
                    "refused: an element with more than {MAX_ATTRIBUTES} attributes"
                ));
            }
            let attribute = self.name()?;
            self.skip_space();
            if !self.rest().starts_with('=') {
                return Err(format!("the XML is not well formed: {attribute} has no value"));
            }
            self.at += 1;
            self.skip_space();
            let quote = self
                .rest()
                .chars()
                .next()
                .filter(|q| *q == '"' || *q == '\'')
                .ok_or_else(|| format!("the XML is not well formed: {attribute}'s value is not quoted"))?;
            self.at += 1;
            let rest = self.rest();
            let end = rest
                .find(quote)
                .ok_or_else(|| format!("the XML is cut short: {attribute}'s value is not closed"))?;
            let raw = rest.get(..end).unwrap_or_default();
            if raw.contains('<') {
                return Err(format!("the XML is not well formed: a < in {attribute}'s value"));
            }
            let value = entities(raw)?;
            self.at += end + 1;
            if attribute == "xmlns" {
                element.namespaces.push((String::new(), value));
            } else if let Some(p) = attribute.strip_prefix("xmlns:") {
                element.namespaces.push((p.to_owned(), value));
            } else {
                let local = attribute.rsplit_once(':').map_or(attribute.as_str(), |(_, n)| n);
                element.attributes.push((local.to_owned(), value));
            }
        }
        loop {
            let rest = self.rest();
            if rest.is_empty() {
                return Err(format!("the XML is cut short: <{qualified}> is not closed"));
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                element
                    .text
                    .push_str(&entities(rest.get(..end).unwrap_or_default())?);
                self.at += end;
                continue;
            }
            if let Some(after) = rest.strip_prefix("<![CDATA[") {
                let end = after
                    .find("]]>")
                    .ok_or("the XML is cut short: a CDATA section is not closed")?;
                element.text.push_str(after.get(..end).unwrap_or_default());
                self.at += 9 + end + 3;
                continue;
            }
            self.refuse_declarations()?;
            if rest.starts_with("<!--") {
                self.past("-->", "a comment")?;
            } else if rest.starts_with("<?") {
                self.past("?>", "a processing instruction")?;
            } else if let Some(after) = rest.strip_prefix("</") {
                let end = after
                    .find('>')
                    .ok_or_else(|| format!("the XML is cut short: </{qualified} is not closed"))?;
                let closing = after.get(..end).unwrap_or_default().trim();
                if closing != qualified {
                    return Err(format!(
                        "the XML is not well formed: <{qualified}> is closed by </{closing}>"
                    ));
                }
                self.at += 2 + end + 1;
                return Ok(element);
            } else {
                let child = self.element(depth + 1)?;
                element.children.push(child);
            }
        }
    }
}

/// XML text read into its root element, or why it cannot be.
pub(crate) fn parse(text: &str) -> Result<Element, String> {
    if text.len() > MAX_XML {
        return Err(format!("refused: XML of more than {MAX_XML} bytes"));
    }
    let mut parser = Parser {
        text: text.strip_prefix('\u{feff}').unwrap_or(text),
        at: 0,
        elements: 0,
    };
    parser.misc()?;
    if !parser.rest().starts_with('<') {
        return Err("not XML: it does not start with an element".to_owned());
    }
    let root = parser.element(0)?;
    parser.misc()?;
    if !parser.rest().is_empty() {
        return Err("the XML is not well formed: there is more after its root element".to_owned());
    }
    Ok(root)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    #[test]
    fn a_document_reads_into_a_tree_with_its_root_namespace() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- a note -->\n<ubl:Invoice \
                   xmlns:ubl=\"urn:oasis:names:specification:ubl:schema:xsd:Invoice-2\" xmlns:cbc=\"urn:cbc\">\
                   <cbc:ID schemeID='0088'>A &amp; B &#x263A;&#65;</cbc:ID><cbc:Note><![CDATA[<raw>]]></cbc:Note>\
                   <cbc:Empty/></ubl:Invoice>\n";
        let root = parse(xml).unwrap();
        assert_eq!(root.name, "Invoice");
        assert_eq!(
            root.namespace(),
            Some("urn:oasis:names:specification:ubl:schema:xsd:Invoice-2")
        );
        assert_eq!(root.text_at(&["ID"]).unwrap(), "A & B \u{263a}A");
        assert_eq!(root.child("ID").unwrap().attribute("schemeID"), Some("0088"));
        assert_eq!(root.text_at(&["Note"]).unwrap(), "<raw>");
        assert_eq!(root.text_at(&["Empty"]), None);
        assert_eq!(root.every(&["ID"]).len(), 1);
    }

    #[test]
    fn dtds_entities_depth_size_and_broken_xml_are_refused() {
        let xxe = "<?xml version=\"1.0\"?><!DOCTYPE x [<!ENTITY e SYSTEM \"file:///etc/passwd\">]><x>&e;</x>";
        assert!(parse(xxe).unwrap_err().contains("DTD"));
        let laughs =
            "<!doctype lolz [<!ENTITY lol \"lol\"><!ENTITY lol2 \"&lol;&lol;\">]><lolz>&lol2;</lolz>";
        assert!(parse(laughs).unwrap_err().contains("DTD"));
        assert!(
            parse("<x><!ENTITY e \"x\"></x>")
                .unwrap_err()
                .contains("declaration")
        );
        assert!(parse("<x>&e;</x>").unwrap_err().contains("entities are not read"));
        assert!(parse("<x>&#0;</x>").unwrap_err().contains("not one of XML's own"));
        let deep = format!("{}{}", "<a>".repeat(MAX_DEPTH + 2), "</a>".repeat(MAX_DEPTH + 2));
        assert!(parse(&deep).unwrap_err().contains("levels deep"));
        let many = format!("<a>{}</a>", "<b/>".repeat(MAX_ELEMENTS + 1));
        assert!(parse(&many).unwrap_err().contains("elements"));
        let big = format!("<a>{}</a>", "x".repeat(MAX_XML));
        assert!(parse(&big).unwrap_err().contains("bytes"));
        assert!(decode(big.as_bytes()).unwrap_err().contains("bytes"));
        assert!(parse("<a><b></a>").unwrap_err().contains("closed by"));
        assert!(parse("<a>").unwrap_err().contains("cut short"));
        assert!(parse("<a/><b/>").unwrap_err().contains("more after"));
        assert!(parse("number,total").unwrap_err().contains("not XML"));
        assert!(parse("<a b=\"<\"/>").is_err());
    }

    #[test]
    fn text_is_read_in_the_encoding_it_declares() {
        assert_eq!(decode(b"\xef\xbb\xbf<a>\xc3\xa9</a>").unwrap(), "<a>\u{e9}</a>");
        let latin = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\xe9</a>";
        assert!(decode(latin).unwrap().ends_with("<a>\u{e9}</a>"));
        assert!(decode(b"<a>\xff\xfe\xfd</a>").is_err());
        let utf16: Vec<u8> = [0xff, 0xfe]
            .into_iter()
            .chain("<a/>".encode_utf16().flat_map(u16::to_le_bytes))
            .collect();
        assert_eq!(decode(&utf16).unwrap(), "<a/>");
    }
}
