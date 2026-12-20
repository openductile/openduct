// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The **Read an e-invoice** step (`read_einvoice`): a structured invoice - UBL 2.1 (an Invoice or a CreditNote) or
//! a UN/CEFACT Cross Industry Invoice, as XML, or inside a PDF as Factur-X and ZUGFeRD carry it - read into one shape
//! after EN 16931's semantic model, with its specification (XRechnung, Peppol BIS Billing 3.0, a Factur-X profile)
//! and the problems its checks find. A file that holds no e-invoice says so (`found: false`), so a workflow can send
//! it on to be read another way; an e-invoice that cannot be read safely is refused.

mod checks;
mod cii;
mod codes;
mod model;
mod read;
mod spec;
mod ubl;
mod xml;

use base64::Engine as _;
use openduct_expr::{Compiled, Env, Value};
use serde_json::{Map, Value as Json, json};

use crate::files::{FileData, RunFiles};
use crate::run::Effects;
use model::{Invoice, Problem};

/// The names Factur-X, ZUGFeRD and XRechnung give the XML a PDF carries, looked for first (any case): Factur-X and
/// ZUGFeRD 2.1 and later, XRechnung's profile, ZUGFeRD 2.0, ZUGFeRD 1.0.
const EMBEDDED_NAMES: &[&str] = &[
    "factur-x.xml",
    "xrechnung.xml",
    "zugferd-invoice.xml",
    "ZUGFeRD-invoice.xml",
];
/// The most XML given back as text in the result (`xml`); a larger invoice's is left out.
const MAX_XML_SHOWN: usize = 1024 * 1024;
/// The most problems a strict step's error names.
const NAMED_IN_ERROR: usize = 5;

/// A `read_einvoice` step.
#[derive(Debug, Clone)]
pub struct EInvoiceStep {
    /// The file - XML or a PDF - or XML text.
    file: Compiled,
    /// A problem, or a file with no e-invoice, fails the step.
    strict: bool,
    /// The documents the invoice carries become files of the run.
    attachments: bool,
}

/// The step's settings, as a workflow writes them: `{file, strict, attachments}`, or the file alone.
pub(crate) fn read_step(
    body: &Json,
    at: &str,
    expression: impl Fn(&Json, &str) -> Result<Compiled, String>,
) -> Result<EInvoiceStep, String> {
    if let Json::String(_) = body {
        return Ok(EInvoiceStep {
            file: expression(body, at)?,
            strict: false,
            attachments: true,
        });
    }
    let s = body
        .as_object()
        .ok_or_else(|| format!("{at}: the file to read, or a set of settings"))?;
    if let Some(k) = s
        .keys()
        .find(|k| !matches!(k.as_str(), "file" | "strict" | "attachments"))
    {
        return Err(format!(
            "{at}.{k}: not a setting of read_einvoice (file, strict, attachments)"
        ));
    }
    let flag = |name: &str, default: bool| match s.get(name) {
        None | Some(Json::Null) => Ok(default),
        Some(Json::Bool(b)) => Ok(*b),
        Some(_) => Err(format!("{at}.{name}: true or false")),
    };
    Ok(EInvoiceStep {
        file: expression(
            s.get("file").ok_or_else(|| {
                format!("{at}.file: the e-invoice - an XML or PDF file, as steps.email.attachments[0], or XML text")
            })?,
            &format!("{at}.file"),
        )?,
        strict: flag("strict", false)?,
        attachments: flag("attachments", true)?,
    })
}

/// The type of an invoice: its code, its code's plain name, and whether it is an invoice or a credit note.
fn typed(invoice: &mut Invoice, code: Option<String>, credit_root: bool) {
    let known = code.as_deref().and_then(codes::document_type);
    invoice.type_name = known.map(|(name, _)| name.to_owned());
    let credit = known.map_or(credit_root, |(_, credit)| credit);
    invoice.kind = Some(if credit { "credit note" } else { "invoice" }.to_owned());
    invoice.type_code = code;
}

/// Where the XML came from.
#[derive(Debug, Default)]
struct Source {
    from: &'static str,
    embedded: Option<String>,
    relationship: Option<String>,
    attached: Vec<String>,
}

/// What was read: an e-invoice, or why the file holds none.
#[derive(Debug)]
enum Outcome {
    Found(Box<Found>),
    NotFound { reason: String, source: Source },
}

#[derive(Debug)]
struct Found {
    syntax: &'static str,
    document: String,
    spec: spec::Spec,
    customization: Option<String>,
    process: Option<String>,
    invoice: Invoice,
    problems: Vec<Problem>,
    xml: String,
    source: Source,
}

fn not_found(reason: impl Into<String>, source: Source) -> Outcome {
    Outcome::NotFound {
        reason: reason.into(),
        source,
    }
}

fn is_pdf(bytes: &[u8]) -> bool {
    memchr::memmem::find(bytes.get(..1024).unwrap_or(bytes), b"%PDF").is_some()
}

/// An XML document read, if it is an e-invoice: the element that is the invoice (inside a Peppol envelope, the one
/// it carries), and its syntax.
fn invoice_root(root: &xml::Element) -> Result<(&xml::Element, &'static str), String> {
    let inner = if root.name == "StandardBusinessDocument" {
        root.children
            .iter()
            .find(|c| matches!(c.name.as_str(), "Invoice" | "CreditNote"))
            .ok_or("a Peppol envelope (StandardBusinessDocument) that carries no invoice")?
    } else {
        root
    };
    match (inner.name.as_str(), inner.namespace()) {
        ("Invoice", Some(ubl::INVOICE_NS)) | ("CreditNote", Some(ubl::CREDIT_NOTE_NS)) => Ok((inner, "UBL")),
        ("CrossIndustryInvoice", Some(cii::NS)) => Ok((inner, "CII")),
        ("CrossIndustryDocument", _) => Err(
            "a ZUGFeRD 1.0 invoice (CrossIndustryDocument), which came before EN 16931 and is not read here"
                .to_owned(),
        ),
        (name, namespace) => Err(format!(
            "XML, but not an e-invoice: its root is <{name}>{}",
            namespace.map(|n| format!(" in {n}")).unwrap_or_default()
        )),
    }
}

/// An e-invoice read from XML text, or why it is not one; an error when the XML is refused or broken.
fn from_xml(text: String, source: Source) -> Result<Outcome, String> {
    let root = xml::parse(&text)?;
    let (inner, syntax) = match invoice_root(&root) {
        Ok(found) => found,
        Err(reason) => return Ok(not_found(reason, source)),
    };
    let mut reading = read::Reading::default();
    let (invoice, customization, process) = if syntax == "UBL" {
        (
            ubl::invoice(inner, &mut reading),
            inner.text_at(&["CustomizationID"]),
            inner.text_at(&["ProfileID"]),
        )
    } else {
        let context = inner.child("ExchangedDocumentContext");
        (
            cii::invoice(inner, &mut reading),
            context.and_then(|c| c.text_at(&["GuidelineSpecifiedDocumentContextParameter", "ID"])),
            context.and_then(|c| c.text_at(&["BusinessProcessSpecifiedDocumentContextParameter", "ID"])),
        )
    };
    let spec = spec::of(customization.as_deref(), source.from == "pdf");
    let mut problems = reading.problems;
    problems.extend(checks::check(&invoice, &spec, process.as_deref()));
    Ok(Outcome::Found(Box::new(Found {
        syntax,
        document: inner.name.clone(),
        spec,
        customization,
        process,
        invoice,
        problems,
        xml: text,
        source,
    })))
}

/// The e-invoice a PDF carries: a file of a name Factur-X and ZUGFeRD give it first, then any XML file that is one.
fn from_pdf(bytes: &[u8]) -> Result<Outcome, String> {
    let attached = crate::files::pdf_attached(bytes)?;
    let names: Vec<String> = attached.iter().map(|a| a.name.clone()).collect();
    let source = |a: &crate::files::PdfAttached| Source {
        from: "pdf",
        embedded: Some(a.name.clone()),
        relationship: a.relationship.clone(),
        attached: names.clone(),
    };
    let named = EMBEDDED_NAMES
        .iter()
        .find_map(|wanted| attached.iter().find(|a| a.name.eq_ignore_ascii_case(wanted)));
    if let Some(a) = named {
        return from_xml(xml::decode(&a.bytes)?, source(a));
    }
    for a in attached.iter().filter(|a| {
        a.name.to_ascii_lowercase().ends_with(".xml")
            || a.media_type.as_deref().is_some_and(|t| t.contains("xml"))
    }) {
        if let Ok(Outcome::Found(found)) = xml::decode(&a.bytes).and_then(|t| from_xml(t, source(a))) {
            return Ok(Outcome::Found(found));
        }
    }
    let reason = if attached.is_empty() {
        "the PDF carries no e-invoice: it has no attached files, so it is not a Factur-X or ZUGFeRD invoice - read \
         its text instead (Extract from a file, or a model)"
            .to_owned()
    } else {
        format!(
            "the PDF carries no e-invoice: none of its attached files ({}) is one - read its text instead (Extract \
             from a file, or a model)",
            names.join(", ")
        )
    };
    Ok(not_found(
        reason,
        Source {
            from: "pdf",
            attached: names,
            ..Source::default()
        },
    ))
}

/// A file read: a PDF, XML, or something that is neither.
fn from_file(file: &FileData) -> Result<Outcome, String> {
    let bytes = file.bytes.as_slice();
    if is_pdf(bytes) {
        return from_pdf(bytes);
    }
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace() && !matches!(b, 0xef | 0xbb | 0xbf | 0xfe | 0xff | 0))
        .and_then(|at| bytes.get(at));
    let html = file.media_type.contains("html")
        || file.name.to_ascii_lowercase().ends_with(".html")
        || file.name.to_ascii_lowercase().ends_with(".htm");
    if start != Some(&b'<') || html {
        let what = if file.media_type.is_empty() {
            "this file"
        } else {
            file.media_type.as_str()
        };
        return Ok(not_found(
            format!(
                "not an e-invoice: {} ({what}) is neither XML nor a PDF",
                file.name
            ),
            Source {
                from: "file",
                ..Source::default()
            },
        ));
    }
    from_xml(
        xml::decode(bytes)?,
        Source {
            from: "xml",
            ..Source::default()
        },
    )
}

/// The documents an invoice carries, each made a file of the run; what cannot be is a problem.
async fn keep_documents(effects: &dyn Effects, files: &RunFiles, found: &mut Found) {
    for (n, document) in found.invoice.documents.iter_mut().enumerate() {
        let Some(content) = document.content.take() else {
            continue;
        };
        let compact: String = content.chars().filter(|c| !c.is_whitespace()).collect();
        let bytes = match base64::engine::general_purpose::STANDARD.decode(compact.as_bytes()) {
            Ok(bytes) => bytes,
            Err(_) => {
                found.problems.push(Problem::new(
                    "attachment",
                    "BT-125",
                    format!("attached document {} is not Base64", n + 1),
                ));
                continue;
            }
        };
        let name = document
            .name
            .clone()
            .unwrap_or_else(|| format!("attachment-{}", n + 1));
        let media_type = document
            .media_type
            .clone()
            .unwrap_or_else(|| crate::files::steps::guess_type(&name).to_owned());
        match files.make(effects, &name, &media_type, bytes).await {
            Ok(file) => document.file = serde_json::from_str(&file.to_json()).unwrap_or(Json::Null),
            Err(e) => found.problems.push(Problem::new(
                "attachment",
                "BT-125",
                format!("attached document {name} is not kept: {e}"),
            )),
        }
    }
}

/// The step's result.
fn result(outcome: Outcome) -> Json {
    let found = match outcome {
        Outcome::NotFound { reason, source } => {
            let mut out = shape(&source);
            out.insert("found".to_owned(), json!(false));
            out.insert("reason".to_owned(), json!(reason));
            return Json::Object(out);
        }
        Outcome::Found(found) => found,
    };
    let mut out = shape(&found.source);
    out.insert("found".to_owned(), json!(true));
    out.insert("reason".to_owned(), Json::Null);
    out.insert("syntax".to_owned(), json!(found.syntax));
    out.insert("document".to_owned(), json!(found.document));
    out.insert("specification".to_owned(), json!(found.spec.name));
    out.insert("profile".to_owned(), json!(found.spec.profile));
    out.insert("customization_id".to_owned(), json!(found.customization));
    out.insert("business_process".to_owned(), json!(found.process));
    out.insert(
        "invoice".to_owned(),
        serde_json::to_value(&found.invoice).unwrap_or(Json::Null),
    );
    out.insert("valid".to_owned(), json!(found.problems.is_empty()));
    out.insert(
        "problems".to_owned(),
        serde_json::to_value(&found.problems).unwrap_or(Json::Null),
    );
    if found.xml.len() <= MAX_XML_SHOWN {
        out.insert("xml".to_owned(), json!(found.xml));
    }
    Json::Object(out)
}

/// Every field a result has, found or not, so a formula reads the same names from each.
fn shape(source: &Source) -> Map<String, Json> {
    let mut out = Map::new();
    for key in [
        "found",
        "reason",
        "syntax",
        "document",
        "specification",
        "profile",
        "customization_id",
        "business_process",
        "invoice",
    ] {
        out.insert(key.to_owned(), Json::Null);
    }
    out.insert("valid".to_owned(), json!(false));
    out.insert("problems".to_owned(), json!([]));
    out.insert("from".to_owned(), json!(source.from));
    out.insert("embedded_file".to_owned(), json!(source.embedded));
    out.insert("relationship".to_owned(), json!(source.relationship));
    out.insert("pdf_files".to_owned(), json!(source.attached));
    out.insert("xml".to_owned(), Json::Null);
    out
}

/// A strict step's error: what is wrong, the first few problems by name.
fn strict_error(result: &Json) -> Option<String> {
    if result["found"] != json!(true) {
        return Some(result["reason"].as_str().unwrap_or("not an e-invoice").to_owned());
    }
    let problems = result["problems"].as_array().filter(|p| !p.is_empty())?;
    let named: Vec<String> = problems
        .iter()
        .take(NAMED_IN_ERROR)
        .map(|p| {
            format!(
                "{}: {}",
                p["rule"].as_str().unwrap_or_default(),
                p["message"].as_str().unwrap_or_default()
            )
        })
        .collect();
    let more = problems.len().saturating_sub(NAMED_IN_ERROR);
    Some(format!(
        "the e-invoice has {} problem{}: {}{}",
        problems.len(),
        if problems.len() == 1 { "" } else { "s" },
        named.join("; "),
        if more > 0 {
            format!("; and {more} more")
        } else {
            String::new()
        }
    ))
}

impl EInvoiceStep {
    /// Reads the file the step names: its result, or why it fails.
    pub(crate) async fn run(
        &self,
        effects: &dyn Effects,
        files: &RunFiles,
        env: &Env<'_>,
    ) -> Result<Value, String> {
        let file = crate::files::steps::file_of(effects, files, &self.file, env).await?;
        let name = file.name.clone();
        let outcome = crate::files::steps::work(move || from_file(&file))
            .await
            .map_err(|e| format!("{name}: {e}"))?;
        let outcome = match outcome {
            Outcome::Found(mut found) => {
                if self.attachments {
                    keep_documents(effects, files, &mut found).await;
                }
                Outcome::Found(found)
            }
            other => other,
        };
        let result = result(outcome);
        if self.strict
            && let Some(error) = strict_error(&result)
        {
            return Err(format!("{name}: {error}"));
        }
        Ok(Value::from_json(&result))
    }
}

#[cfg(test)]
mod tests;
