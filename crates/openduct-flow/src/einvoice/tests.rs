// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! E-invoices read from the samples in `tests/fixtures/einvoices`: each syntax and specification, a credit note,
//! PDFs that carry one and PDFs that do not, and each check.

use std::io::Write as _;
use std::sync::Arc;

use super::*;

const XRECHNUNG_UBL: &str = include_str!("../../tests/fixtures/einvoices/xrechnung-01.01a-ubl.xml");
const XRECHNUNG_CII: &str = include_str!("../../tests/fixtures/einvoices/xrechnung-01.01a-cii.xml");
const XRECHNUNG_UBL_ADJUSTED: &str = include_str!("../../tests/fixtures/einvoices/xrechnung-03.06a-ubl.xml");
const XRECHNUNG_CII_ADJUSTED: &str = include_str!("../../tests/fixtures/einvoices/xrechnung-03.06a-cii.xml");
const PEPPOL: &str = include_str!("../../tests/fixtures/einvoices/peppol-invoice.xml");
const CREDIT_NOTE: &str = include_str!("../../tests/fixtures/einvoices/peppol-credit-note.xml");
const FACTUR_X: &str = include_str!("../../tests/fixtures/einvoices/factur-x.xml");

fn file(name: &str, media_type: &str, bytes: Vec<u8>) -> FileData {
    FileData {
        name: name.to_owned(),
        media_type: media_type.to_owned(),
        bytes: Arc::new(bytes),
    }
}

/// The result of reading XML text, as the step gives it.
fn read(xml: &str) -> Json {
    let outcome = from_file(&file("invoice.xml", "application/xml", xml.as_bytes().to_vec()));
    result(outcome.unwrap_or_else(|e| panic!("{e}")))
}

fn problems(result: &Json) -> Vec<String> {
    result["problems"]
        .as_array()
        .map(|p| {
            p.iter()
                .map(|p| format!("{} {}: {}", p["rule"], p["field"], p["message"]))
                .collect()
        })
        .unwrap_or_default()
}

fn rules(result: &Json) -> Vec<String> {
    result["problems"]
        .as_array()
        .map(|p| {
            p.iter()
                .filter_map(|p| p["rule"].as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

/// A changed copy of a sample: each `(from, to)` must be found in it.
fn changed(xml: &str, changes: &[(&str, &str)]) -> String {
    let mut out = xml.to_owned();
    for (from, to) in changes {
        assert!(out.contains(from), "{from} is not in the sample");
        out = out.replacen(from, to, 1);
    }
    out
}

/// A PDF of one page carrying the files given, named in the catalog's `/AF` and its embedded files.
pub(super) fn pdf_with(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    let mut names = String::new();
    let mut specs = String::new();
    // Objects 1 catalog, 2 pages, 3 page; then each file's stream and filespec.
    for (n, (name, bytes)) in files.iter().enumerate() {
        let stream = 4 + 2 * n;
        let spec = stream + 1;
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        packed.write_all(bytes).unwrap_or_default();
        let packed = packed.finish().unwrap_or_default();
        let mut object = format!(
            "<< /Type /EmbeddedFile /Subtype /text#2Fxml /Filter /FlateDecode /Length {} >>\nstream\n",
            packed.len()
        )
        .into_bytes();
        object.extend_from_slice(&packed);
        object.extend_from_slice(b"\nendstream");
        objects.push(object);
        objects.push(
            format!("<< /Type /Filespec /F ({name}) /UF ({name}) /AFRelationship /Alternative /EF << /F {stream} 0 R /UF {stream} 0 R >> >>")
                .into_bytes(),
        );
        names.push_str(&format!("({name}) {spec} 0 R "));
        specs.push_str(&format!("{spec} 0 R "));
    }
    let catalog = if files.is_empty() {
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned()
    } else {
        format!(
            "<< /Type /Catalog /Pages 2 0 R /Names << /EmbeddedFiles << /Names [{names}] >> >> /AF [{specs}] >>"
        )
    };
    let mut all = vec![
        catalog.into_bytes(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] >>".to_vec(),
    ];
    all.extend(objects);
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (n, object) in all.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", n + 1).as_bytes());
        out.extend_from_slice(object);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", all.len() + 1).as_bytes());
    for at in offsets {
        out.extend_from_slice(format!("{at:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            all.len() + 1
        )
        .as_bytes(),
    );
    out
}

fn read_pdf(bytes: Vec<u8>) -> Result<Json, String> {
    from_file(&file("invoice.pdf", "application/pdf", bytes)).map(result)
}

#[test]
fn xrechnung_in_both_syntaxes_reads_the_same_and_passes_its_checks() {
    for (xml, syntax) in [(XRECHNUNG_UBL, "UBL"), (XRECHNUNG_CII, "CII")] {
        let r = read(xml);
        assert_eq!(r["found"], true);
        assert_eq!(r["syntax"], syntax);
        assert_eq!(r["specification"], "XRechnung 3.0");
        assert_eq!(r["profile"], "XRechnung");
        assert_eq!(r["from"], "xml");
        assert_eq!(
            r["business_process"],
            "urn:fdc:peppol.eu:2017:poacc:billing:01:1.0"
        );
        assert_eq!(r["valid"], true, "{syntax}: {:#?}", problems(&r));
        let i = &r["invoice"];
        assert_eq!(i["number"], "123456XX");
        assert_eq!(i["type"], "invoice");
        assert_eq!(i["type_code"], "380");
        assert_eq!(i["issue_date"], "2016-04-04");
        assert_eq!(i["currency"], "EUR");
        assert_eq!(i["buyer_reference"], "04011000-12345-03");
        assert_eq!(i["totals"]["without_vat"], 314.86);
        assert_eq!(i["totals"]["vat"], 22.04);
        assert_eq!(i["totals"]["due"], 336.9);
        assert_eq!(i["vat_breakdown"][0]["category"], "S");
        assert_eq!(i["vat_breakdown"][0]["rate"], 7.0);
        assert_eq!(i["lines"].as_array().map(Vec::len), Some(2));
        assert_eq!(i["lines"][0]["unit_code"], "XPP");
        assert_eq!(i["lines"][0]["unit"], "piece");
        assert_eq!(i["payment"]["accounts"][0]["iban"], "DE79000000001234567890");
        assert_eq!(i["notes"][0]["subject"], "ADU");
        assert!(r["xml"].as_str().is_some_and(|x| x.contains("123456XX")));
    }
}

#[test]
fn allowances_and_charges_on_lines_and_on_the_invoice_add_up() {
    // The KoSIT 03.06a examples discount each line's price (BT-147, from a gross price BT-148): not an allowance.
    for (xml, syntax) in [(XRECHNUNG_UBL_ADJUSTED, "UBL"), (XRECHNUNG_CII_ADJUSTED, "CII")] {
        let r = read(xml);
        assert_eq!(r["valid"], true, "{syntax}: {:#?}", problems(&r));
        let lines = r["invoice"]["lines"].as_array().unwrap();
        assert!(!lines.is_empty(), "{syntax}");
        for line in lines {
            assert_eq!(line["price_discount"], 10.0, "{syntax}: {line}");
            assert!(line["gross_price"].is_number(), "{syntax}: {line}");
        }
    }
    // Allowances and charges of the invoice and of its lines.
    for (xml, syntax, least) in [(PEPPOL, "UBL", 3), (FACTUR_X, "CII", 2)] {
        let r = read(xml);
        assert_eq!(r["valid"], true, "{syntax}: {:#?}", problems(&r));
        let i = &r["invoice"];
        let adjusted = i["allowances"].as_array().map_or(0, Vec::len)
            + i["charges"].as_array().map_or(0, Vec::len)
            + i["lines"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .map(|l| {
                            l["allowances"].as_array().map_or(0, Vec::len)
                                + l["charges"].as_array().map_or(0, Vec::len)
                        })
                        .sum::<usize>()
                })
                .unwrap_or_default();
        assert!(adjusted >= least, "{syntax}: {adjusted}");
    }
}

#[test]
fn a_peppol_invoice_reads_every_part() {
    let r = read(PEPPOL);
    assert_eq!(r["specification"], "Peppol BIS Billing 3.0");
    assert_eq!(r["valid"], true, "{:#?}", problems(&r));
    let i = &r["invoice"];
    assert_eq!(i["number"], "EX-2026-0143");
    assert_eq!(i["due_date"], "2026-12-20");
    assert_eq!(i["order_reference"], "PO-2026-118");
    assert_eq!(i["seller"]["name"], "Example Office Supplies B.V.");
    assert_eq!(i["seller"]["vat_id"], "NL000000001B01");
    assert_eq!(i["seller"]["electronic_address"]["scheme"], "0106");
    assert_eq!(i["seller"]["contact"]["email"], "invoices@supplies.example.com");
    assert_eq!(i["buyer"]["name"], "Sample Design Studio SRL");
    assert_eq!(i["delivery"]["date"], "2026-11-18");
    assert_eq!(i["payment"]["means_code"], "30");
    assert_eq!(i["payment"]["reference"], "EX-2026-0143");
    assert_eq!(i["payment"]["accounts"][0]["bic"], "EXMPNL2A");
    assert_eq!(i["payment"]["terms"], "30 days net");
    assert_eq!(i["allowances"][0]["amount"], 10.0);
    assert_eq!(i["charges"][0]["reason"], "Delivery");
    assert_eq!(i["totals"]["lines"], 155.9);
    assert_eq!(i["totals"]["with_vat"], 181.29);
    assert_eq!(i["vat_breakdown"].as_array().map(Vec::len), Some(2));
    let line = &i["lines"][1];
    assert_eq!(line["name"], "Desk lamp");
    assert_eq!(line["seller_item_id"], "LMP-200");
    assert_eq!(line["order_line"], "2");
    assert_eq!(line["quantity"], 2.0);
    assert_eq!(line["unit"], "piece");
    assert_eq!(line["net_price"], 39.95);
    assert_eq!(line["allowances"][0]["amount"], 5.0);
    assert_eq!(line["attributes"][0]["name"], "Colour");
    assert_eq!(i["lines"][0]["standard_item_id"]["scheme"], "0160");
    assert_eq!(i["lines"][0]["buyer_item_id"], "OFF-PAPER");
    assert_eq!(
        i["documents"][0]["url"],
        "https://example.com/delivery-notes/DN-5531"
    );
}

#[test]
fn a_credit_note_names_its_invoice() {
    let r = read(CREDIT_NOTE);
    assert_eq!(r["valid"], true, "{:#?}", problems(&r));
    assert_eq!(r["document"], "CreditNote");
    let i = &r["invoice"];
    assert_eq!(i["type"], "credit note");
    assert_eq!(i["type_code"], "381");
    assert_eq!(i["type_name"], "credit note");
    assert_eq!(i["due_date"], "2026-12-27");
    assert_eq!(i["preceding_invoices"][0]["number"], "EX-2026-0143");
    assert_eq!(i["preceding_invoices"][0]["issue_date"], "2026-11-20");
    assert_eq!(i["lines"][0]["quantity"], 1.0);
    assert_eq!(i["totals"]["due"], 48.34);
}

#[test]
fn a_factur_x_invoice_as_xml_and_inside_a_pdf() {
    let r = read(FACTUR_X);
    assert_eq!(r["syntax"], "CII");
    assert_eq!(r["specification"], "EN 16931");
    assert_eq!(r["valid"], true, "{:#?}", problems(&r));
    let i = &r["invoice"];
    assert_eq!(i["seller"]["trading_name"], "Atelier Exemple");
    assert_eq!(i["seller"]["legal_id"]["id"], "000000001");
    assert_eq!(i["due_date"], "2027-01-01");
    assert_eq!(i["totals"]["prepaid"], 50.0);
    assert_eq!(i["totals"]["due"], 268.24);
    assert_eq!(i["lines"][0]["gross_price"], 18.0);
    assert_eq!(i["lines"][0]["price_discount"], 1.5);
    assert_eq!(i["lines"][0]["origin_country"], "FR");
    assert_eq!(i["lines"][1]["unit"], "one");
    assert_eq!(i["documents"][0]["name"], "packing-list.csv");

    let pdf = read_pdf(pdf_with(&[("factur-x.xml", FACTUR_X.as_bytes())])).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(pdf["found"], true);
    assert_eq!(pdf["from"], "pdf");
    assert_eq!(pdf["embedded_file"], "factur-x.xml");
    assert_eq!(pdf["relationship"], "Alternative");
    assert_eq!(pdf["specification"], "Factur-X / ZUGFeRD");
    assert_eq!(pdf["profile"], "EN 16931");
    assert_eq!(pdf["invoice"]["number"], "FA-2026-0388");
}

#[test]
fn a_pdf_finds_its_invoice_by_any_documented_name_or_by_what_it_is() {
    for name in [
        "ZUGFeRD-invoice.xml",
        "zugferd-invoice.xml",
        "xrechnung.xml",
        "Factur-X.XML",
    ] {
        let r = read_pdf(pdf_with(&[
            ("readme.txt", b"hello"),
            (name, XRECHNUNG_CII.as_bytes()),
        ]))
        .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(r["found"], true, "{name}");
        assert_eq!(r["embedded_file"], name);
        assert_eq!(r["profile"], "XRECHNUNG");
    }
    let r = read_pdf(pdf_with(&[
        ("order-x.xml", b"<Order/>"),
        ("invoice-data.xml", PEPPOL.as_bytes()),
    ]))
    .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r["found"], true);
    assert_eq!(r["embedded_file"], "invoice-data.xml");
}

#[test]
fn a_pdf_without_an_e_invoice_says_so() {
    let r = read_pdf(pdf_with(&[])).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r["found"], false);
    assert!(
        r["reason"]
            .as_str()
            .is_some_and(|t| t.contains("no attached files")),
        "{}",
        r["reason"]
    );
    assert_eq!(r["valid"], false);
    assert_eq!(r["invoice"], Json::Null);
    let r = read_pdf(pdf_with(&[("terms.xml", b"<terms><item>pay</item></terms>")]))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(r["found"], false);
    assert_eq!(r["pdf_files"], json!(["terms.xml"]));
    assert!(r["reason"].as_str().is_some_and(|t| t.contains("terms.xml")));
}

#[test]
fn a_damaged_pdf_is_an_error() {
    let mut bytes = pdf_with(&[("factur-x.xml", FACTUR_X.as_bytes())]);
    bytes.truncate(40);
    let e = read_pdf(bytes);
    assert!(
        e.is_err() || e.as_ref().is_ok_and(|r| r["found"] == false),
        "{e:?}"
    );
    let e = read_pdf(b"%PDF-1.7 nothing else".to_vec());
    assert!(
        e.is_err() || e.as_ref().is_ok_and(|r| r["found"] == false),
        "{e:?}"
    );
    // An attached e-invoice that is not well formed is an error, not "no e-invoice".
    let e = read_pdf(pdf_with(&[(
        "factur-x.xml",
        b"<rsm:CrossIndustryInvoice><broken",
    )]));
    assert!(e.is_err_and(|e| e.contains("XML")));
}

#[test]
fn files_that_are_not_e_invoices_say_what_they_are() {
    let csv = from_file(&file(
        "invoice-A-1001.csv",
        "text/csv",
        b"number,total\nA-1001,12\n".to_vec(),
    ))
    .map(result);
    let csv = csv.unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(csv["found"], false);
    assert!(
        csv["reason"]
            .as_str()
            .is_some_and(|t| t.contains("neither XML nor a PDF"))
    );
    let other = read("<?xml version=\"1.0\"?><Order xmlns=\"urn:example:order\"><ID>1</ID></Order>");
    assert_eq!(other["found"], false);
    assert!(
        other["reason"]
            .as_str()
            .is_some_and(|t| t.contains("<Order> in urn:example:order"))
    );
    let old = read("<rsm:CrossIndustryDocument xmlns:rsm=\"urn:ferd:CrossIndustryDocument:invoice:1p0\"/>");
    assert!(old["reason"].as_str().is_some_and(|t| t.contains("ZUGFeRD 1.0")));
}

#[test]
fn an_invoice_in_a_peppol_envelope_is_read() {
    let body = PEPPOL.split_once("?>").map(|(_, b)| b).unwrap_or(PEPPOL);
    let wrapped = format!(
        "<StandardBusinessDocument xmlns=\"http://www.unece.org/cefact/namespaces/StandardBusinessDocumentHeader\">\
         <StandardBusinessDocumentHeader><HeaderVersion>1.0</HeaderVersion></StandardBusinessDocumentHeader>{body}\
         </StandardBusinessDocument>"
    );
    let r = read(&wrapped);
    assert_eq!(r["found"], true);
    assert_eq!(r["invoice"]["number"], "EX-2026-0143");
}

#[test]
fn unsafe_xml_is_refused() {
    let xxe = "<?xml version=\"1.0\"?><!DOCTYPE i [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><Invoice>&x;</Invoice>";
    let laughs = "<!DOCTYPE l [<!ENTITY a \"aaaa\"><!ENTITY b \"&a;&a;&a;&a;\">]><l>&b;</l>";
    let deep = format!(
        "{}{}",
        "<a>".repeat(xml::MAX_DEPTH + 1),
        "</a>".repeat(xml::MAX_DEPTH + 1)
    );
    let big = format!("<a>{}</a>", "x".repeat(xml::MAX_XML + 1));
    for bad in [xxe, laughs, deep.as_str(), big.as_str()] {
        let e = from_file(&file("invoice.xml", "application/xml", bad.as_bytes().to_vec()));
        assert!(
            e.as_ref().is_err_and(|e| e.starts_with("refused")),
            "{}: {:?}",
            bad.get(..40).unwrap_or(bad),
            e.map(|_| ())
        );
    }
    let embedded = pdf_with(&[("factur-x.xml", xxe.as_bytes())]);
    assert!(read_pdf(embedded).is_err_and(|e| e.starts_with("refused")));
}

#[test]
fn totals_that_do_not_add_up_are_problems() {
    let r = read(&changed(
        PEPPOL,
        &[
            (
                "<cbc:PayableAmount currencyID=\"EUR\">181.29",
                "<cbc:PayableAmount currencyID=\"EUR\">181.30",
            ),
            (
                "<cbc:LineExtensionAmount currencyID=\"EUR\">36.00",
                "<cbc:LineExtensionAmount currencyID=\"EUR\">37.00",
            ),
            (
                "<cbc:TaxAmount currencyID=\"EUR\">24.65",
                "<cbc:TaxAmount currencyID=\"EUR\">26.65",
            ),
        ],
    ));
    let found = rules(&r);
    for rule in [
        "BR-CO-16",
        "BR-CO-10",
        "PEPPOL-EN16931-R120",
        "BR-CO-14",
        "BR-CO-17",
    ] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
    assert_eq!(r["valid"], false);
    let r = read(&changed(
        PEPPOL,
        &[
            (
                "<cbc:TaxExclusiveAmount currencyID=\"EUR\">153.40",
                "<cbc:TaxExclusiveAmount currencyID=\"EUR\">155.90",
            ),
            (
                "<cbc:AllowanceTotalAmount currencyID=\"EUR\">10.00",
                "<cbc:AllowanceTotalAmount currencyID=\"EUR\">11.00",
            ),
            (
                "<cbc:ChargeTotalAmount currencyID=\"EUR\">7.50",
                "<cbc:ChargeTotalAmount currencyID=\"EUR\">7.00",
            ),
            (
                "<cbc:TaxInclusiveAmount currencyID=\"EUR\">181.29",
                "<cbc:TaxInclusiveAmount currencyID=\"EUR\">181.00",
            ),
            (
                "<cbc:TaxableAmount currencyID=\"EUR\">36.00",
                "<cbc:TaxableAmount currencyID=\"EUR\">35.00",
            ),
        ],
    ));
    let found = rules(&r);
    for rule in ["BR-CO-11", "BR-CO-12", "BR-CO-13", "BR-CO-15", "BR-S-08"] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
}

#[test]
fn missing_fields_are_problems() {
    let r = read(&changed(
        PEPPOL,
        &[
            ("<cbc:ID>EX-2026-0143</cbc:ID>", ""),
            ("<cbc:IssueDate>2026-11-20</cbc:IssueDate>", ""),
            ("<cbc:DocumentCurrencyCode>EUR</cbc:DocumentCurrencyCode>", ""),
            (
                "<cbc:RegistrationName>Sample Design Studio SRL</cbc:RegistrationName>",
                "",
            ),
            ("<cbc:BuyerReference>DEPT-OPS-7</cbc:BuyerReference>", ""),
            (
                "<cac:OrderReference>\n    <cbc:ID>PO-2026-118</cbc:ID>\n  </cac:OrderReference>",
                "",
            ),
            ("<cbc:Name>Copy paper A4</cbc:Name>", ""),
            (
                "<cbc:AllowanceChargeReasonCode>95</cbc:AllowanceChargeReasonCode>\n    <cbc:AllowanceChargeReason>Loyalty discount</cbc:AllowanceChargeReason>",
                "",
            ),
            ("<cbc:DueDate>2026-12-20</cbc:DueDate>", ""),
            ("<cbc:Note>30 days net</cbc:Note>", ""),
            ("<cbc:ID>NL74EXMP0123456789</cbc:ID>", ""),
        ],
    ));
    let found = rules(&r);
    for rule in [
        "BR-02",
        "BR-03",
        "BR-05",
        "BR-07",
        "PEPPOL-EN16931-R003",
        "BR-25",
        "BR-33",
        "BR-CO-25",
        "BR-50",
        "BR-61",
    ] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
    let r = read(&changed(
        PEPPOL,
        &[
            (
                "<cbc:CustomizationID>urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0</cbc:CustomizationID>",
                "",
            ),
            (
                "<cbc:EndpointID schemeID=\"0208\">0000000002</cbc:EndpointID>",
                "<cbc:EndpointID>0000000002</cbc:EndpointID>",
            ),
        ],
    ));
    let found = rules(&r);
    for rule in ["BR-01", "BR-63"] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
    assert_eq!(r["specification"], "not said");
}

#[test]
fn codes_not_in_their_lists_are_problems() {
    let r = read(&changed(
        PEPPOL,
        &[
            ("<cbc:InvoiceTypeCode>380", "<cbc:InvoiceTypeCode>999"),
            ("<cbc:DocumentCurrencyCode>EUR", "<cbc:DocumentCurrencyCode>EUX"),
            ("<cbc:IdentificationCode>NL", "<cbc:IdentificationCode>XX"),
            (
                "<cbc:PaymentMeansCode name=\"Credit transfer\">30",
                "<cbc:PaymentMeansCode>030",
            ),
            (
                "<cbc:InvoicedQuantity unitCode=\"H87\">10",
                "<cbc:InvoicedQuantity unitCode=\"BOX\">10",
            ),
            ("<cbc:ID>NL74EXMP0123456789", "<cbc:ID>NL75EXMP0123456789"),
            ("<cbc:CompanyID>NL000000001B01", "<cbc:CompanyID>000000001B01"),
            (
                "<cbc:Amount currencyID=\"EUR\">10.00",
                "<cbc:Amount currencyID=\"EUR\">10.000",
            ),
        ],
    ));
    let found = rules(&r);
    for rule in [
        "BR-CL-01", "BR-CL-03", "BR-CL-14", "BR-CL-16", "BR-CL-23", "iban", "BR-CO-09", "BR-DEC",
    ] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
    let r = read(&changed(PEPPOL, &[("<cbc:ID>S</cbc:ID>", "<cbc:ID>Q</cbc:ID>")]));
    assert!(rules(&r).iter().any(|f| f == "BR-CL-18"), "{:#?}", problems(&r));
}

#[test]
fn vat_categories_follow_their_rules() {
    // A line exempt from VAT, with no reason for it, no breakdown for it, and a rate.
    let r = read(&changed(
        PEPPOL,
        &[(
            "<cbc:ID>S</cbc:ID>\n        <cbc:Percent>9</cbc:Percent>\n        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:ClassifiedTaxCategory>",
            "<cbc:ID>E</cbc:ID>\n        <cbc:Percent>9</cbc:Percent>\n        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:ClassifiedTaxCategory>",
        )],
    ));
    let found = rules(&r);
    for rule in ["BR-E-01", "BR-E-05"] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
    // An exempt breakdown with VAT and no reason.
    let r = read(&changed(
        PEPPOL,
        &[(
            "<cbc:ID>S</cbc:ID>\n        <cbc:Percent>9</cbc:Percent>\n        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:TaxCategory>",
            "<cbc:ID>E</cbc:ID>\n        <cbc:Percent>0</cbc:Percent>\n        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:TaxCategory>",
        )],
    ));
    let found = rules(&r);
    for rule in ["BR-E-09", "BR-E-10"] {
        assert!(found.iter().any(|f| f == rule), "{rule}: {:#?}", problems(&r));
    }
    // The breakdown still has a standard rate (21%): the lines' standard category is covered.
    assert!(!found.iter().any(|f| f == "BR-S-01"), "{:#?}", problems(&r));
    // No standard rate left in the breakdown, while lines are standard rated.
    let tail = "</cbc:Percent>\n        <cac:TaxScheme>\n          <cbc:ID>VAT</cbc:ID>\n        </cac:TaxScheme>\n      </cac:TaxCategory>";
    let r = read(&changed(
        PEPPOL,
        &[
            (
                &format!("<cbc:ID>S</cbc:ID>\n        <cbc:Percent>21{tail}"),
                &format!("<cbc:ID>E</cbc:ID>\n        <cbc:Percent>0{tail}"),
            ),
            (
                &format!("<cbc:ID>S</cbc:ID>\n        <cbc:Percent>9{tail}"),
                &format!("<cbc:ID>E</cbc:ID>\n        <cbc:Percent>0{tail}"),
            ),
        ],
    ));
    assert!(rules(&r).iter().any(|f| f == "BR-S-01"), "{:#?}", problems(&r));
}

#[test]
fn xrechnung_asks_for_more() {
    let r = read(&changed(
        XRECHNUNG_UBL,
        &[("<cbc:BuyerReference>04011000-12345-03</cbc:BuyerReference>", "")],
    ));
    assert!(rules(&r).iter().any(|f| f == "BR-DE-15"), "{:#?}", problems(&r));
    let r = read(&changed(
        XRECHNUNG_CII,
        &[("<ram:BuyerReference>04011000-12345-03</ram:BuyerReference>", "")],
    ));
    assert!(rules(&r).iter().any(|f| f == "BR-DE-15"), "{:#?}", problems(&r));
}

#[test]
fn a_summary_profile_is_a_problem_of_its_own() {
    let minimum = changed(
        FACTUR_X,
        &[(
            "<ram:ID>urn:cen.eu:en16931:2017</ram:ID>",
            "<ram:ID>urn:factur-x.eu:1p0:minimum</ram:ID>",
        )],
    );
    let r = read(&minimum);
    assert_eq!(r["specification"], "Factur-X / ZUGFeRD");
    assert_eq!(r["profile"], "MINIMUM");
    assert!(rules(&r).iter().any(|f| f == "profile"), "{:#?}", problems(&r));
}

#[test]
fn a_strict_error_names_the_problems() {
    let r = read(&changed(
        PEPPOL,
        &[(
            "<cbc:PayableAmount currencyID=\"EUR\">181.29",
            "<cbc:PayableAmount currencyID=\"EUR\">1.00",
        )],
    ));
    let e = strict_error(&r).unwrap_or_default();
    assert!(e.contains("BR-CO-16"), "{e}");
    assert_eq!(strict_error(&read(PEPPOL)), None);
    let none = read("<Order xmlns=\"urn:example:order\"/>");
    assert!(strict_error(&none).is_some_and(|e| e.contains("not an e-invoice")));
}
