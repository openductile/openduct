// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A UBL 2.1 Invoice or CreditNote read into the one shape, by EN 16931's UBL binding (the paths Peppol BIS Billing
//! 3.0 and XRechnung use).

use super::codes;
use super::model::{
    Account, Address, Adjustment, Card, Contact, Delivery, Document, Id, Invoice, Line, LineAdjustment,
    Mandate, Party, Payee, Payment, Period, Preceding, TaxRepresentative, Totals, Vat, note,
};
use super::read::{Reading, id_of, some};
use super::xml::Element;

/// The UBL namespaces of an invoice and a credit note.
pub(crate) const INVOICE_NS: &str = "urn:oasis:names:specification:ubl:schema:xsd:Invoice-2";
pub(crate) const CREDIT_NOTE_NS: &str = "urn:oasis:names:specification:ubl:schema:xsd:CreditNote-2";

fn address(a: Option<&Element>) -> Address {
    let Some(a) = a else {
        return Address::default();
    };
    let mut lines: Vec<String> = ["StreetName", "AdditionalStreetName"]
        .iter()
        .filter_map(|n| a.text_at(&[n]))
        .collect();
    lines.extend(
        a.every(&["AddressLine", "Line"])
            .into_iter()
            .filter_map(Element::own_text),
    );
    Address {
        lines,
        city: a.text_at(&["CityName"]),
        postal_code: a.text_at(&["PostalZone"]),
        subdivision: a.text_at(&["CountrySubentity"]),
        country: a.text_at(&["Country", "IdentificationCode"]),
    }
}

/// Whether an identifier is a SEPA creditor's (BT-90), which UBL writes as a party's identifier.
fn sepa(id: &Id) -> bool {
    id.scheme.as_deref() == Some("SEPA")
}

fn party(p: Option<&Element>) -> (Party, Option<String>) {
    let Some(p) = p else {
        return (Party::default(), None);
    };
    let all: Vec<Id> = p
        .all("PartyIdentification")
        .filter_map(|i| id_of(i.child("ID"), "schemeID"))
        .collect();
    let creditor = all.iter().find(|i| sepa(i)).map(|i| i.id.clone());
    let mut party = Party {
        name: p.text_at(&["PartyLegalEntity", "RegistrationName"]),
        trading_name: p.text_at(&["PartyName", "Name"]),
        ids: all.into_iter().filter(|i| !sepa(i)).collect(),
        legal_id: id_of(p.at(&["PartyLegalEntity", "CompanyID"]), "schemeID"),
        legal_info: p.text_at(&["PartyLegalEntity", "CompanyLegalForm"]),
        electronic_address: id_of(p.child("EndpointID"), "schemeID"),
        address: address(p.child("PostalAddress")),
        contact: Contact {
            name: p.text_at(&["Contact", "Name"]),
            phone: p.text_at(&["Contact", "Telephone"]),
            email: p.text_at(&["Contact", "ElectronicMail"]),
        },
        ..Party::default()
    };
    for scheme in p.all("PartyTaxScheme") {
        let id = scheme.text_at(&["CompanyID"]);
        if scheme.text_at(&["TaxScheme", "ID"]).as_deref() == Some("VAT") {
            party.vat_id = party.vat_id.or(id);
        } else {
            party.tax_id = party.tax_id.or(id);
        }
    }
    (party, creditor)
}

fn adjustment(ac: &Element, r: &mut Reading, charge: bool) -> Adjustment {
    let f = |a: &str, c: &str| if charge { c.to_owned() } else { a.to_owned() };
    Adjustment {
        amount: r.num(
            ac.child("Amount"),
            &f("BT-92", "BT-99"),
            "an allowance's or charge's amount",
        ),
        base: r.num(
            ac.child("BaseAmount"),
            &f("BT-93", "BT-100"),
            "an allowance's or charge's base",
        ),
        percent: r.num(
            ac.child("MultiplierFactorNumeric"),
            &f("BT-94", "BT-101"),
            "an allowance's or charge's percentage",
        ),
        vat_category: ac.text_at(&["TaxCategory", "ID"]),
        vat_rate: r.num(
            ac.at(&["TaxCategory", "Percent"]),
            &f("BT-96", "BT-103"),
            "a VAT rate",
        ),
        reason: ac.text_at(&["AllowanceChargeReason"]),
        reason_code: ac.text_at(&["AllowanceChargeReasonCode"]),
    }
}

fn line_adjustment(ac: &Element, r: &mut Reading, charge: bool) -> LineAdjustment {
    let f = |a: &str, c: &str| if charge { c.to_owned() } else { a.to_owned() };
    LineAdjustment {
        amount: r.num(
            ac.child("Amount"),
            &f("BT-136", "BT-141"),
            "a line's allowance or charge",
        ),
        base: r.num(
            ac.child("BaseAmount"),
            &f("BT-137", "BT-142"),
            "a line's allowance or charge base",
        ),
        percent: r.num(
            ac.child("MultiplierFactorNumeric"),
            &f("BT-138", "BT-143"),
            "a line's percentage",
        ),
        reason: ac.text_at(&["AllowanceChargeReason"]),
        reason_code: ac.text_at(&["AllowanceChargeReasonCode"]),
    }
}

fn is_charge(ac: &Element) -> bool {
    ac.text_at(&["ChargeIndicator"])
        .is_some_and(|t| t.eq_ignore_ascii_case("true"))
}

fn period(p: Option<&Element>, r: &mut Reading, line: bool) -> Option<Period> {
    let p = p?;
    let (start, end) = if line {
        ("BT-134", "BT-135")
    } else {
        ("BT-73", "BT-74")
    };
    let period = Period {
        start: r.date(p.child("StartDate"), start, "a period's start"),
        end: r.date(p.child("EndDate"), end, "a period's end"),
    };
    (period.start.is_some() || period.end.is_some()).then_some(period)
}

fn line(l: &Element, credit: bool, r: &mut Reading) -> Line {
    let quantity = l.child(if credit {
        "CreditedQuantity"
    } else {
        "InvoicedQuantity"
    });
    let item = l.child("Item");
    let at = |path: &[&str]| item.and_then(|i| i.text_at(path));
    let unit_code = quantity.and_then(|q| q.attribute("unitCode")).map(str::to_owned);
    let mut line = Line {
        id: l.text_at(&["ID"]),
        note: l.text_at(&["Note"]),
        object_id: l
            .all("DocumentReference")
            .find(|d| d.text_at(&["DocumentTypeCode"]).as_deref() == Some("130"))
            .and_then(|d| id_of(d.child("ID"), "schemeID")),
        quantity: r.num(quantity, "BT-129", "a line's quantity"),
        unit: unit_code.as_deref().and_then(|c| match codes::unit(c) {
            codes::Unit::Known(name) | codes::Unit::Deleted(name) => Some(name),
            codes::Unit::Unknown => None,
        }),
        unit_code,
        net_amount: r.num(l.child("LineExtensionAmount"), "BT-131", "a line's net amount"),
        order_line: l.text_at(&["OrderLineReference", "LineID"]),
        accounting_reference: l.text_at(&["AccountingCost"]),
        period: period(l.child("InvoicePeriod"), r, true),
        net_price: r.num(l.at(&["Price", "PriceAmount"]), "BT-146", "a line's net price"),
        price_discount: r.num(
            l.at(&["Price", "AllowanceCharge", "Amount"]),
            "BT-147",
            "a price's discount",
        ),
        gross_price: r.num(
            l.at(&["Price", "AllowanceCharge", "BaseAmount"]),
            "BT-148",
            "a gross price",
        ),
        price_quantity: r.num(
            l.at(&["Price", "BaseQuantity"]),
            "BT-149",
            "a price's base quantity",
        ),
        price_unit_code: l
            .at(&["Price", "BaseQuantity"])
            .and_then(|q| q.attribute("unitCode"))
            .map(str::to_owned),
        vat_category: at(&["ClassifiedTaxCategory", "ID"]),
        vat_rate: r.num(
            item.and_then(|i| i.at(&["ClassifiedTaxCategory", "Percent"])),
            "BT-152",
            "a line's VAT rate",
        ),
        name: at(&["Name"]),
        description: at(&["Description"]),
        seller_item_id: at(&["SellersItemIdentification", "ID"]),
        buyer_item_id: at(&["BuyersItemIdentification", "ID"]),
        standard_item_id: id_of(
            item.and_then(|i| i.at(&["StandardItemIdentification", "ID"])),
            "schemeID",
        ),
        classifications: item
            .map(|i| i.every(&["CommodityClassification", "ItemClassificationCode"]))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| id_of(Some(c), "listID"))
            .collect(),
        origin_country: at(&["OriginCountry", "IdentificationCode"]),
        attributes: item
            .map(|i| i.all("AdditionalItemProperty").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .map(|p| super::model::Attribute {
                name: p.text_at(&["Name"]),
                value: p.text_at(&["Value"]),
            })
            .collect(),
        ..Line::default()
    };
    for ac in l.all("AllowanceCharge") {
        let charge = is_charge(ac);
        let adjustment = line_adjustment(ac, r, charge);
        if charge {
            line.charges.push(adjustment);
        } else {
            line.allowances.push(adjustment);
        }
    }
    line
}

fn payment(root: &Element, creditor: Option<String>, r: &mut Reading) -> (Payment, Option<String>) {
    let means: Vec<&Element> = root.all("PaymentMeans").collect();
    let first = means.first().copied();
    let code = first.and_then(|m| m.text_at(&["PaymentMeansCode"]));
    let mut payment = Payment {
        means: code.as_deref().and_then(codes::payment_means),
        means_text: first
            .and_then(|m| m.child("PaymentMeansCode"))
            .and_then(|c| c.attribute("name"))
            .map(str::to_owned),
        means_code: code,
        reference: means.iter().find_map(|m| m.text_at(&["PaymentID"])),
        terms: some(Some(
            root.every(&["PaymentTerms", "Note"])
                .into_iter()
                .filter_map(Element::own_text)
                .collect::<Vec<_>>()
                .join("\n"),
        )),
        ..Payment::default()
    };
    for m in &means {
        for account in m.all("PayeeFinancialAccount") {
            payment.accounts.push(Account {
                iban: account.text_at(&["ID"]),
                name: account.text_at(&["Name"]),
                bic: account.text_at(&["FinancialInstitutionBranch", "ID"]),
            });
        }
        if let Some(card) = m.child("CardAccount") {
            payment.card = Some(Card {
                number: card.text_at(&["PrimaryAccountNumberID"]),
                holder: card.text_at(&["HolderName"]),
            });
        }
    }
    let mandate = means.iter().find_map(|m| m.child("PaymentMandate"));
    if mandate.is_some() || creditor.is_some() {
        payment.direct_debit = Some(Mandate {
            reference: mandate.and_then(|m| m.text_at(&["ID"])),
            creditor_id: creditor,
            debited_account: mandate.and_then(|m| m.text_at(&["PayerFinancialAccount", "ID"])),
        });
    }
    // A credit note's due date is its payment means' (UBL's CreditNote has no DueDate of its own).
    let due = means
        .iter()
        .find_map(|m| m.child("PaymentDueDate"))
        .and_then(|d| r.date(Some(d), "BT-9", "the due date"));
    (payment, due)
}

fn totals(root: &Element, currency: Option<&str>, r: &mut Reading) -> (Totals, Vec<Vat>) {
    let m = root.child("LegalMonetaryTotal");
    let at = |n: &str| m.and_then(|m| m.child(n));
    let mut totals = Totals {
        lines: r.num(at("LineExtensionAmount"), "BT-106", "the sum of the lines"),
        allowances: r.num(at("AllowanceTotalAmount"), "BT-107", "the sum of allowances"),
        charges: r.num(at("ChargeTotalAmount"), "BT-108", "the sum of charges"),
        without_vat: r.num(at("TaxExclusiveAmount"), "BT-109", "the total without VAT"),
        with_vat: r.num(at("TaxInclusiveAmount"), "BT-112", "the total with VAT"),
        prepaid: r.num(at("PrepaidAmount"), "BT-113", "the amount paid already"),
        rounding: r.num(at("PayableRoundingAmount"), "BT-114", "the rounding"),
        due: r.num(at("PayableAmount"), "BT-115", "the amount due"),
        ..Totals::default()
    };
    let mut breakdown = Vec::new();
    for total in root.all("TaxTotal") {
        let amount = total.child("TaxAmount");
        let in_currency = amount.and_then(|a| a.attribute("currencyID"));
        if total.child("TaxSubtotal").is_none() && in_currency.is_some() && in_currency != currency {
            totals.vat_in_tax_currency = r.num(amount, "BT-111", "the VAT in the tax currency");
            continue;
        }
        totals.vat = r.num(amount, "BT-110", "the total VAT");
        for sub in total.all("TaxSubtotal") {
            breakdown.push(Vat {
                category: sub.text_at(&["TaxCategory", "ID"]),
                rate: r.num(sub.at(&["TaxCategory", "Percent"]), "BT-119", "a VAT rate"),
                taxable: r.num(
                    sub.child("TaxableAmount"),
                    "BT-116",
                    "a VAT category's taxable amount",
                ),
                amount: r.num(sub.child("TaxAmount"), "BT-117", "a VAT category's amount"),
                exemption_reason: sub.text_at(&["TaxCategory", "TaxExemptionReason"]),
                exemption_code: sub.text_at(&["TaxCategory", "TaxExemptionReasonCode"]),
            });
        }
    }
    (totals, breakdown)
}

fn documents(root: &Element) -> (Vec<Document>, Option<Id>) {
    let mut out = Vec::new();
    let mut object = None;
    for d in root.all("AdditionalDocumentReference") {
        if d.text_at(&["DocumentTypeCode"]).as_deref() == Some("130") {
            object = object.or_else(|| id_of(d.child("ID"), "schemeID"));
            continue;
        }
        let binary = d.at(&["Attachment", "EmbeddedDocumentBinaryObject"]);
        out.push(Document {
            id: d.text_at(&["ID"]),
            description: d.text_at(&["DocumentDescription"]),
            url: d.text_at(&["Attachment", "ExternalReference", "URI"]),
            name: binary.and_then(|b| b.attribute("filename")).map(str::to_owned),
            media_type: binary.and_then(|b| b.attribute("mimeCode")).map(str::to_owned),
            file: serde_json::Value::Null,
            content: binary.map(|b| b.text.clone()),
        });
    }
    (out, object)
}

/// A UBL invoice or credit note in the one shape.
pub(crate) fn invoice(root: &Element, r: &mut Reading) -> Invoice {
    let credit = root.name == "CreditNote";
    let text = |n: &str| root.text_at(&[n]);
    let type_code = text(if credit {
        "CreditNoteTypeCode"
    } else {
        "InvoiceTypeCode"
    });
    let currency = text("DocumentCurrencyCode");
    let (seller, creditor) = party(root.at(&["AccountingSupplierParty", "Party"]));
    let (buyer, _) = party(root.at(&["AccountingCustomerParty", "Party"]));
    let payee_party = root.child("PayeeParty");
    let payee_ids: Vec<Id> = payee_party
        .map(|p| {
            p.all("PartyIdentification")
                .filter_map(|i| id_of(i.child("ID"), "schemeID"))
                .collect()
        })
        .unwrap_or_default();
    let creditor = creditor.or_else(|| payee_ids.iter().find(|i| sepa(i)).map(|i| i.id.clone()));
    let (payment, means_due) = payment(root, creditor, r);
    let (totals, vat_breakdown) = totals(root, currency.as_deref(), r);
    let (documents, object_reference) = documents(root);
    let delivery = root.child("Delivery");
    let mut invoice = Invoice {
        number: text("ID"),
        issue_date: r.date(root.child("IssueDate"), "BT-2", "the issue date"),
        due_date: r
            .date(root.child("DueDate"), "BT-9", "the due date")
            .or(means_due),
        tax_point_date: r.date(root.child("TaxPointDate"), "BT-7", "the tax point date"),
        tax_point_code: root.text_at(&["InvoicePeriod", "DescriptionCode"]),
        tax_currency: text("TaxCurrencyCode"),
        currency,
        buyer_reference: text("BuyerReference"),
        project_reference: root.text_at(&["ProjectReference", "ID"]),
        contract_reference: root.text_at(&["ContractDocumentReference", "ID"]),
        order_reference: root.text_at(&["OrderReference", "ID"]),
        sales_order_reference: root.text_at(&["OrderReference", "SalesOrderID"]),
        receiving_advice_reference: root.text_at(&["ReceiptDocumentReference", "ID"]),
        despatch_advice_reference: root.text_at(&["DespatchDocumentReference", "ID"]),
        tender_reference: root.text_at(&["OriginatorDocumentReference", "ID"]),
        object_reference,
        buyer_accounting_reference: text("AccountingCost"),
        preceding_invoices: root
            .every(&["BillingReference", "InvoiceDocumentReference"])
            .into_iter()
            .map(|p| Preceding {
                number: p.text_at(&["ID"]),
                issue_date: r.date(p.child("IssueDate"), "BT-26", "a preceding invoice's date"),
            })
            .collect(),
        period: period(root.child("InvoicePeriod"), r, false),
        seller,
        buyer,
        payee: payee_party.map(|p| Payee {
            name: p.text_at(&["PartyName", "Name"]),
            id: payee_ids.iter().find(|i| !sepa(i)).cloned(),
            legal_id: id_of(p.at(&["PartyLegalEntity", "CompanyID"]), "schemeID"),
        }),
        tax_representative: root.child("TaxRepresentativeParty").map(|t| TaxRepresentative {
            name: t.text_at(&["PartyName", "Name"]),
            vat_id: t.text_at(&["PartyTaxScheme", "CompanyID"]),
            address: address(t.child("PostalAddress")),
        }),
        delivery: Delivery {
            name: delivery.and_then(|d| d.text_at(&["DeliveryParty", "PartyName", "Name"])),
            location: id_of(
                delivery.and_then(|d| d.at(&["DeliveryLocation", "ID"])),
                "schemeID",
            ),
            date: r.date(
                delivery.and_then(|d| d.child("ActualDeliveryDate")),
                "BT-72",
                "the delivery date",
            ),
            address: address(delivery.and_then(|d| d.at(&["DeliveryLocation", "Address"]))),
        },
        payment,
        totals,
        vat_breakdown,
        notes: root
            .all("Note")
            .filter_map(Element::own_text)
            .map(|t| note(&t, None))
            .collect(),
        documents,
        ..Invoice::default()
    };
    for ac in root.all("AllowanceCharge") {
        let charge = is_charge(ac);
        let adjustment = adjustment(ac, r, charge);
        if charge {
            invoice.charges.push(adjustment);
        } else {
            invoice.allowances.push(adjustment);
        }
    }
    let line_name = if credit { "CreditNoteLine" } else { "InvoiceLine" };
    invoice.lines = root.all(line_name).map(|l| line(l, credit, r)).collect();
    super::typed(&mut invoice, type_code, credit);
    invoice
}
