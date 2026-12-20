// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A UN/CEFACT Cross Industry Invoice (D16B, the version EN 16931 binds to; Factur-X, ZUGFeRD and XRechnung's CII)
//! read into the one shape.

use super::codes;
use super::model::{
    Account, Address, Adjustment, Attribute, Card, Contact, Delivery, Document, Id, Invoice, Line,
    LineAdjustment, Mandate, Party, Payee, Payment, Period, Preceding, TaxRepresentative, Totals, Vat, note,
};
use super::read::{Reading, id_of, some};
use super::xml::Element;

/// The Cross Industry Invoice's namespace.
pub(crate) const NS: &str = "urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100";

fn address(a: Option<&Element>) -> Address {
    let Some(a) = a else {
        return Address::default();
    };
    Address {
        lines: ["LineOne", "LineTwo", "LineThree"]
            .iter()
            .filter_map(|n| a.text_at(&[n]))
            .collect(),
        city: a.text_at(&["CityName"]),
        postal_code: a.text_at(&["PostcodeCode"]),
        subdivision: a.text_at(&["CountrySubDivisionName"]),
        country: a.text_at(&["CountryID"]),
    }
}

fn party(p: Option<&Element>) -> Party {
    let Some(p) = p else {
        return Party::default();
    };
    let mut ids: Vec<Id> = p.all("ID").filter_map(|i| id_of(Some(i), "schemeID")).collect();
    ids.extend(p.all("GlobalID").filter_map(|i| id_of(Some(i), "schemeID")));
    let registration = |scheme: &str| {
        p.all("SpecifiedTaxRegistration")
            .filter_map(|t| t.child("ID"))
            .find(|i| i.attribute("schemeID") == Some(scheme))
            .and_then(Element::own_text)
    };
    let contact = p.child("DefinedTradeContact");
    Party {
        name: p.text_at(&["Name"]),
        trading_name: p.text_at(&["SpecifiedLegalOrganization", "TradingBusinessName"]),
        ids,
        legal_id: id_of(p.at(&["SpecifiedLegalOrganization", "ID"]), "schemeID"),
        vat_id: registration("VA"),
        tax_id: registration("FC"),
        legal_info: p.text_at(&["Description"]),
        electronic_address: id_of(p.at(&["URIUniversalCommunication", "URIID"]), "schemeID"),
        address: address(p.child("PostalTradeAddress")),
        contact: Contact {
            name: contact.and_then(|c| {
                c.text_at(&["PersonName"])
                    .or_else(|| c.text_at(&["DepartmentName"]))
            }),
            phone: contact.and_then(|c| c.text_at(&["TelephoneUniversalCommunication", "CompleteNumber"])),
            email: contact.and_then(|c| c.text_at(&["EmailURIUniversalCommunication", "URIID"])),
        },
    }
}

fn is_charge(ac: &Element) -> bool {
    ac.text_at(&["ChargeIndicator", "Indicator"])
        .is_some_and(|t| t.eq_ignore_ascii_case("true"))
}

fn adjustment(ac: &Element, r: &mut Reading, charge: bool) -> Adjustment {
    let f = |a: &str, c: &str| if charge { c.to_owned() } else { a.to_owned() };
    Adjustment {
        amount: r.num(
            ac.child("ActualAmount"),
            &f("BT-92", "BT-99"),
            "an allowance's or charge's amount",
        ),
        base: r.num(
            ac.child("BasisAmount"),
            &f("BT-93", "BT-100"),
            "an allowance's or charge's base",
        ),
        percent: r.num(
            ac.child("CalculationPercent"),
            &f("BT-94", "BT-101"),
            "a percentage",
        ),
        vat_category: ac.text_at(&["CategoryTradeTax", "CategoryCode"]),
        vat_rate: r.num(
            ac.at(&["CategoryTradeTax", "RateApplicablePercent"]),
            &f("BT-96", "BT-103"),
            "a VAT rate",
        ),
        reason: ac.text_at(&["Reason"]),
        reason_code: ac.text_at(&["ReasonCode"]),
    }
}

fn line_adjustment(ac: &Element, r: &mut Reading, charge: bool) -> LineAdjustment {
    let f = |a: &str, c: &str| if charge { c.to_owned() } else { a.to_owned() };
    LineAdjustment {
        amount: r.num(
            ac.child("ActualAmount"),
            &f("BT-136", "BT-141"),
            "a line's allowance or charge",
        ),
        base: r.num(
            ac.child("BasisAmount"),
            &f("BT-137", "BT-142"),
            "a line's allowance or charge base",
        ),
        percent: r.num(
            ac.child("CalculationPercent"),
            &f("BT-138", "BT-143"),
            "a line's percentage",
        ),
        reason: ac.text_at(&["Reason"]),
        reason_code: ac.text_at(&["ReasonCode"]),
    }
}

fn period(p: Option<&Element>, r: &mut Reading, line: bool) -> Option<Period> {
    let p = p?;
    let (start, end) = if line {
        ("BT-134", "BT-135")
    } else {
        ("BT-73", "BT-74")
    };
    let period = Period {
        start: r.cii_date(p.child("StartDateTime"), start, "a period's start"),
        end: r.cii_date(p.child("EndDateTime"), end, "a period's end"),
    };
    (period.start.is_some() || period.end.is_some()).then_some(period)
}

fn line(l: &Element, r: &mut Reading) -> Line {
    let product = l.child("SpecifiedTradeProduct");
    let at = |path: &[&str]| product.and_then(|p| p.text_at(path));
    let agreement = l.child("SpecifiedLineTradeAgreement");
    let settlement = l.child("SpecifiedLineTradeSettlement");
    let quantity = l.at(&["SpecifiedLineTradeDelivery", "BilledQuantity"]);
    let unit_code = quantity.and_then(|q| q.attribute("unitCode")).map(str::to_owned);
    let net = agreement.and_then(|a| a.child("NetPriceProductTradePrice"));
    let gross = agreement.and_then(|a| a.child("GrossPriceProductTradePrice"));
    let base_quantity = net
        .and_then(|n| n.child("BasisQuantity"))
        .or_else(|| gross.and_then(|g| g.child("BasisQuantity")));
    let mut line = Line {
        id: l.text_at(&["AssociatedDocumentLineDocument", "LineID"]),
        note: some(Some(
            l.every(&["AssociatedDocumentLineDocument", "IncludedNote", "Content"])
                .into_iter()
                .filter_map(Element::own_text)
                .collect::<Vec<_>>()
                .join("\n"),
        )),
        object_id: settlement
            .map(|s| s.all("AdditionalReferencedDocument").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .find(|d| d.text_at(&["TypeCode"]).as_deref() == Some("130"))
            .and_then(|d| {
                d.text_at(&["IssuerAssignedID"]).map(|id| Id {
                    id,
                    scheme: d.text_at(&["ReferenceTypeCode"]),
                })
            }),
        quantity: r.num(quantity, "BT-129", "a line's quantity"),
        unit: unit_code.as_deref().and_then(|c| match codes::unit(c) {
            codes::Unit::Known(name) | codes::Unit::Deleted(name) => Some(name),
            codes::Unit::Unknown => None,
        }),
        unit_code,
        net_amount: r.num(
            settlement
                .and_then(|s| s.at(&["SpecifiedTradeSettlementLineMonetarySummation", "LineTotalAmount"])),
            "BT-131",
            "a line's net amount",
        ),
        order_line: agreement.and_then(|a| a.text_at(&["BuyerOrderReferencedDocument", "LineID"])),
        accounting_reference: settlement
            .and_then(|s| s.text_at(&["ReceivableSpecifiedTradeAccountingAccount", "ID"])),
        period: period(
            settlement.and_then(|s| s.child("BillingSpecifiedPeriod")),
            r,
            true,
        ),
        net_price: r.num(
            net.and_then(|n| n.child("ChargeAmount")),
            "BT-146",
            "a line's net price",
        ),
        price_discount: r.num(
            gross.and_then(|g| g.at(&["AppliedTradeAllowanceCharge", "ActualAmount"])),
            "BT-147",
            "a price's discount",
        ),
        gross_price: r.num(
            gross.and_then(|g| g.child("ChargeAmount")),
            "BT-148",
            "a gross price",
        ),
        price_quantity: r.num(base_quantity, "BT-149", "a price's base quantity"),
        price_unit_code: base_quantity
            .and_then(|q| q.attribute("unitCode"))
            .map(str::to_owned),
        vat_category: settlement.and_then(|s| s.text_at(&["ApplicableTradeTax", "CategoryCode"])),
        vat_rate: r.num(
            settlement.and_then(|s| s.at(&["ApplicableTradeTax", "RateApplicablePercent"])),
            "BT-152",
            "a line's VAT rate",
        ),
        name: at(&["Name"]),
        description: at(&["Description"]),
        seller_item_id: at(&["SellerAssignedID"]),
        buyer_item_id: at(&["BuyerAssignedID"]),
        standard_item_id: id_of(product.and_then(|p| p.child("GlobalID")), "schemeID"),
        classifications: product
            .map(|p| p.every(&["DesignatedProductClassification", "ClassCode"]))
            .unwrap_or_default()
            .into_iter()
            .filter_map(|c| id_of(Some(c), "listID"))
            .collect(),
        origin_country: at(&["OriginTradeCountry", "ID"]),
        attributes: product
            .map(|p| p.all("ApplicableProductCharacteristic").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .map(|c| Attribute {
                name: c.text_at(&["Description"]),
                value: c.text_at(&["Value"]),
            })
            .collect(),
        ..Line::default()
    };
    for ac in settlement
        .map(|s| s.all("SpecifiedTradeAllowanceCharge").collect::<Vec<_>>())
        .unwrap_or_default()
    {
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

fn payment(settlement: Option<&Element>, r: &mut Reading) -> (Payment, Option<String>) {
    let Some(s) = settlement else {
        return (Payment::default(), None);
    };
    let means: Vec<&Element> = s.all("SpecifiedTradeSettlementPaymentMeans").collect();
    let first = means.first().copied();
    let code = first.and_then(|m| m.text_at(&["TypeCode"]));
    let terms: Vec<&Element> = s.all("SpecifiedTradePaymentTerms").collect();
    let mut payment = Payment {
        means: code.as_deref().and_then(codes::payment_means),
        means_text: first.and_then(|m| m.text_at(&["Information"])),
        means_code: code,
        reference: s.text_at(&["PaymentReference"]),
        terms: some(Some(
            terms
                .iter()
                .filter_map(|t| t.text_at(&["Description"]))
                .collect::<Vec<_>>()
                .join("\n"),
        )),
        ..Payment::default()
    };
    for m in &means {
        if let Some(account) = m.child("PayeePartyCreditorFinancialAccount") {
            payment.accounts.push(Account {
                iban: account
                    .text_at(&["IBANID"])
                    .or_else(|| account.text_at(&["ProprietaryID"])),
                name: account.text_at(&["AccountName"]),
                bic: m.text_at(&["PayeeSpecifiedCreditorFinancialInstitution", "BICID"]),
            });
        }
        if let Some(card) = m.child("ApplicableTradeSettlementFinancialCard") {
            payment.card = Some(Card {
                number: card.text_at(&["ID"]),
                holder: card.text_at(&["CardholderName"]),
            });
        }
    }
    let mandate = terms.iter().find_map(|t| t.text_at(&["DirectDebitMandateID"]));
    let debited = means
        .iter()
        .find_map(|m| m.text_at(&["PayerPartyDebtorFinancialAccount", "IBANID"]));
    let creditor = s.text_at(&["CreditorReferenceID"]);
    if mandate.is_some() || debited.is_some() || creditor.is_some() {
        payment.direct_debit = Some(Mandate {
            reference: mandate,
            creditor_id: creditor,
            debited_account: debited,
        });
    }
    let due = terms
        .iter()
        .find_map(|t| t.child("DueDateDateTime"))
        .and_then(|d| r.cii_date(Some(d), "BT-9", "the due date"));
    (payment, due)
}

fn totals(s: Option<&Element>, currency: Option<&str>, r: &mut Reading) -> (Totals, Vec<Vat>) {
    let m = s.and_then(|s| s.child("SpecifiedTradeSettlementHeaderMonetarySummation"));
    let at = |n: &str| m.and_then(|m| m.child(n));
    let mut totals = Totals {
        lines: r.num(at("LineTotalAmount"), "BT-106", "the sum of the lines"),
        allowances: r.num(at("AllowanceTotalAmount"), "BT-107", "the sum of allowances"),
        charges: r.num(at("ChargeTotalAmount"), "BT-108", "the sum of charges"),
        without_vat: r.num(at("TaxBasisTotalAmount"), "BT-109", "the total without VAT"),
        with_vat: r.num(at("GrandTotalAmount"), "BT-112", "the total with VAT"),
        prepaid: r.num(at("TotalPrepaidAmount"), "BT-113", "the amount paid already"),
        rounding: r.num(at("RoundingAmount"), "BT-114", "the rounding"),
        due: r.num(at("DuePayableAmount"), "BT-115", "the amount due"),
        ..Totals::default()
    };
    for total in m
        .map(|m| m.all("TaxTotalAmount").collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let in_currency = total.attribute("currencyID");
        if in_currency.is_none() || in_currency == currency {
            totals.vat = r.num(Some(total), "BT-110", "the total VAT");
        } else {
            totals.vat_in_tax_currency = r.num(Some(total), "BT-111", "the VAT in the tax currency");
        }
    }
    let breakdown = s
        .map(|s| s.all("ApplicableTradeTax").collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|t| Vat {
            category: t.text_at(&["CategoryCode"]),
            rate: r.num(t.child("RateApplicablePercent"), "BT-119", "a VAT rate"),
            taxable: r.num(
                t.child("BasisAmount"),
                "BT-116",
                "a VAT category's taxable amount",
            ),
            amount: r.num(t.child("CalculatedAmount"), "BT-117", "a VAT category's amount"),
            exemption_reason: t.text_at(&["ExemptionReason"]),
            exemption_code: t.text_at(&["ExemptionReasonCode"]),
        })
        .collect();
    (totals, breakdown)
}

/// The documents an invoice names (BG-24), its tender (BT-17) and the object it is for (BT-18).
fn documents(agreement: Option<&Element>) -> (Vec<Document>, Option<String>, Option<Id>) {
    let (mut out, mut tender, mut object) = (Vec::new(), None, None);
    for d in agreement
        .map(|a| a.all("AdditionalReferencedDocument").collect::<Vec<_>>())
        .unwrap_or_default()
    {
        match d.text_at(&["TypeCode"]).as_deref() {
            Some("50") => tender = tender.or_else(|| d.text_at(&["IssuerAssignedID"])),
            Some("130") => {
                object = object.or_else(|| {
                    d.text_at(&["IssuerAssignedID"]).map(|id| Id {
                        id,
                        scheme: d.text_at(&["ReferenceTypeCode"]),
                    })
                });
            }
            _ => {
                let binary = d.child("AttachmentBinaryObject");
                out.push(Document {
                    id: d.text_at(&["IssuerAssignedID"]),
                    description: d.text_at(&["Name"]),
                    url: d.text_at(&["URIID"]),
                    name: binary.and_then(|b| b.attribute("filename")).map(str::to_owned),
                    media_type: binary.and_then(|b| b.attribute("mimeCode")).map(str::to_owned),
                    file: serde_json::Value::Null,
                    content: binary.map(|b| b.text.clone()),
                });
            }
        }
    }
    (out, tender, object)
}

/// A Cross Industry Invoice in the one shape.
pub(crate) fn invoice(root: &Element, r: &mut Reading) -> Invoice {
    let document = root.child("ExchangedDocument");
    let transaction = root.child("SupplyChainTradeTransaction");
    let header = |n: &str| transaction.and_then(|t| t.child(n));
    let agreement = header("ApplicableHeaderTradeAgreement");
    let delivery = header("ApplicableHeaderTradeDelivery");
    let settlement = header("ApplicableHeaderTradeSettlement");
    let a = |path: &[&str]| agreement.and_then(|e| e.text_at(path));
    let d = |path: &[&str]| delivery.and_then(|e| e.text_at(path));
    let s = |path: &[&str]| settlement.and_then(|e| e.text_at(path));
    let currency = s(&["InvoiceCurrencyCode"]);
    let (payment, due_date) = payment(settlement, r);
    let (totals, vat_breakdown) = totals(settlement, currency.as_deref(), r);
    let (documents, tender_reference, object_reference) = documents(agreement);
    let ship_to = delivery.and_then(|d| d.child("ShipToTradeParty"));
    let payee = settlement.and_then(|s| s.child("PayeeTradeParty"));
    let representative = agreement.and_then(|a| a.child("SellerTaxRepresentativeTradeParty"));
    let mut invoice = Invoice {
        number: document.and_then(|e| e.text_at(&["ID"])),
        issue_date: r.cii_date(
            document.and_then(|e| e.child("IssueDateTime")),
            "BT-2",
            "the issue date",
        ),
        due_date,
        tax_point_date: settlement
            .map(|s| s.all("ApplicableTradeTax").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .find_map(|t| t.child("TaxPointDate"))
            .and_then(|t| r.cii_date(Some(t), "BT-7", "the tax point date")),
        tax_point_code: settlement
            .map(|s| s.all("ApplicableTradeTax").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .find_map(|t| t.text_at(&["DueDateTypeCode"])),
        tax_currency: s(&["TaxCurrencyCode"]),
        currency,
        buyer_reference: a(&["BuyerReference"]),
        project_reference: a(&["SpecifiedProcuringProject", "ID"]),
        contract_reference: a(&["ContractReferencedDocument", "IssuerAssignedID"]),
        order_reference: a(&["BuyerOrderReferencedDocument", "IssuerAssignedID"]),
        sales_order_reference: a(&["SellerOrderReferencedDocument", "IssuerAssignedID"]),
        receiving_advice_reference: d(&["ReceivingAdviceReferencedDocument", "IssuerAssignedID"]),
        despatch_advice_reference: d(&["DespatchAdviceReferencedDocument", "IssuerAssignedID"]),
        tender_reference,
        object_reference,
        buyer_accounting_reference: s(&["ReceivableSpecifiedTradeAccountingAccount", "ID"]),
        preceding_invoices: settlement
            .map(|s| s.all("InvoiceReferencedDocument").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .map(|p| Preceding {
                number: p.text_at(&["IssuerAssignedID"]),
                issue_date: r.cii_date(
                    p.child("FormattedIssueDateTime"),
                    "BT-26",
                    "a preceding invoice's date",
                ),
            })
            .collect(),
        period: period(
            settlement.and_then(|s| s.child("BillingSpecifiedPeriod")),
            r,
            false,
        ),
        seller: party(agreement.and_then(|a| a.child("SellerTradeParty"))),
        buyer: party(agreement.and_then(|a| a.child("BuyerTradeParty"))),
        payee: payee.map(|p| Payee {
            name: p.text_at(&["Name"]),
            id: id_of(p.child("ID"), "schemeID").or_else(|| id_of(p.child("GlobalID"), "schemeID")),
            legal_id: id_of(p.at(&["SpecifiedLegalOrganization", "ID"]), "schemeID"),
        }),
        tax_representative: representative.map(|t| TaxRepresentative {
            name: t.text_at(&["Name"]),
            vat_id: t.all("SpecifiedTaxRegistration").find_map(|x| x.text_at(&["ID"])),
            address: address(t.child("PostalTradeAddress")),
        }),
        delivery: Delivery {
            name: ship_to.and_then(|p| p.text_at(&["Name"])),
            location: ship_to.and_then(|p| {
                id_of(p.child("ID"), "schemeID").or_else(|| id_of(p.child("GlobalID"), "schemeID"))
            }),
            date: r.cii_date(
                delivery.and_then(|d| d.at(&["ActualDeliverySupplyChainEvent", "OccurrenceDateTime"])),
                "BT-72",
                "the delivery date",
            ),
            address: address(ship_to.and_then(|p| p.child("PostalTradeAddress"))),
        },
        payment,
        totals,
        vat_breakdown,
        notes: document
            .map(|e| e.all("IncludedNote").collect::<Vec<_>>())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|n| {
                n.text_at(&["Content"])
                    .map(|t| note(&t, n.text_at(&["SubjectCode"])))
            })
            .collect(),
        documents,
        ..Invoice::default()
    };
    for ac in settlement
        .map(|s| s.all("SpecifiedTradeAllowanceCharge").collect::<Vec<_>>())
        .unwrap_or_default()
    {
        let charge = is_charge(ac);
        let adjustment = adjustment(ac, r, charge);
        if charge {
            invoice.charges.push(adjustment);
        } else {
            invoice.allowances.push(adjustment);
        }
    }
    invoice.lines = transaction
        .map(|t| t.all("IncludedSupplyChainTradeLineItem").collect::<Vec<_>>())
        .unwrap_or_default()
        .into_iter()
        .map(|l| line(l, r))
        .collect();
    let type_code = document.and_then(|e| e.text_at(&["TypeCode"]));
    super::typed(&mut invoice, type_code, false);
    invoice
}
