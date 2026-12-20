// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! One shape for every e-invoice, after EN 16931's semantic model: each field named in plain words, with the
//! business term it holds beside it here (and in `docs/studio/e-invoices.md`). UBL and CII are read into it alike.
//! A field the invoice does not have is null (a list, empty), so a formula reads the same names from every invoice.

use rust_decimal::Decimal;
use serde::{Serialize, Serializer};

/// An amount, a quantity or a rate, worked with exactly and given to formulas as a number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub(crate) struct Num(pub(crate) Decimal);

impl Serialize for Num {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let n: f64 = self.0.normalize().to_string().parse().unwrap_or(0.0);
        s.serialize_f64(n)
    }
}

/// An identifier and the scheme it is of (`schemeID`, `listID`), when it says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub(crate) struct Id {
    pub(crate) id: String,
    pub(crate) scheme: Option<String>,
}

/// BG-5, BG-8, BG-12, BG-15: an address.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Address {
    /// BT-35, BT-36, BT-162 (and the buyer's, tax representative's and delivery's own).
    pub(crate) lines: Vec<String>,
    pub(crate) city: Option<String>,
    pub(crate) postal_code: Option<String>,
    pub(crate) subdivision: Option<String>,
    pub(crate) country: Option<String>,
}

impl Address {
    pub(crate) fn is_empty(&self) -> bool {
        self.lines.is_empty()
            && self.city.is_none()
            && self.postal_code.is_none()
            && self.subdivision.is_none()
            && self.country.is_none()
    }
}

/// BG-6, BG-9: a contact.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Contact {
    pub(crate) name: Option<String>,
    pub(crate) phone: Option<String>,
    pub(crate) email: Option<String>,
}

impl Contact {
    pub(crate) fn is_empty(&self) -> bool {
        self.name.is_none() && self.phone.is_none() && self.email.is_none()
    }
}

/// BG-4 the seller, BG-7 the buyer.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Party {
    /// BT-27, BT-44
    pub(crate) name: Option<String>,
    /// BT-28, BT-45
    pub(crate) trading_name: Option<String>,
    /// BT-29, BT-46
    pub(crate) ids: Vec<Id>,
    /// BT-30, BT-47
    pub(crate) legal_id: Option<Id>,
    /// BT-31, BT-48
    pub(crate) vat_id: Option<String>,
    /// BT-32 (the seller's)
    pub(crate) tax_id: Option<String>,
    /// BT-33 (the seller's)
    pub(crate) legal_info: Option<String>,
    /// BT-34, BT-49
    pub(crate) electronic_address: Option<Id>,
    pub(crate) address: Address,
    pub(crate) contact: Contact,
}

/// BG-10: the payee, when not the seller.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Payee {
    /// BT-59
    pub(crate) name: Option<String>,
    /// BT-60
    pub(crate) id: Option<Id>,
    /// BT-61
    pub(crate) legal_id: Option<Id>,
}

/// BG-11: the seller's tax representative.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct TaxRepresentative {
    /// BT-62
    pub(crate) name: Option<String>,
    /// BT-63
    pub(crate) vat_id: Option<String>,
    pub(crate) address: Address,
}

/// BG-13: where and when it was delivered.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Delivery {
    /// BT-70
    pub(crate) name: Option<String>,
    /// BT-71
    pub(crate) location: Option<Id>,
    /// BT-72
    pub(crate) date: Option<String>,
    pub(crate) address: Address,
}

/// BG-17: an account to pay into.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Account {
    /// BT-84
    pub(crate) iban: Option<String>,
    /// BT-85
    pub(crate) name: Option<String>,
    /// BT-86
    pub(crate) bic: Option<String>,
}

/// BG-18: a payment card.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Card {
    /// BT-87
    pub(crate) number: Option<String>,
    /// BT-88
    pub(crate) holder: Option<String>,
}

/// BG-19: a direct debit.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Mandate {
    /// BT-89
    pub(crate) reference: Option<String>,
    /// BT-90
    pub(crate) creditor_id: Option<String>,
    /// BT-91
    pub(crate) debited_account: Option<String>,
}

/// BG-16: how to pay, and BT-20 the terms.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Payment {
    /// BT-81
    pub(crate) means_code: Option<String>,
    /// BT-81's plain name
    pub(crate) means: Option<String>,
    /// BT-82
    pub(crate) means_text: Option<String>,
    /// BT-83
    pub(crate) reference: Option<String>,
    /// BG-17
    pub(crate) accounts: Vec<Account>,
    /// BG-18
    pub(crate) card: Option<Card>,
    /// BG-19
    pub(crate) direct_debit: Option<Mandate>,
    /// BT-20
    pub(crate) terms: Option<String>,
}

/// BG-20 and BG-21: an allowance or a charge on the whole invoice.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Adjustment {
    /// BT-92, BT-99
    pub(crate) amount: Option<Num>,
    /// BT-93, BT-100
    pub(crate) base: Option<Num>,
    /// BT-94, BT-101
    pub(crate) percent: Option<Num>,
    /// BT-95, BT-102
    pub(crate) vat_category: Option<String>,
    /// BT-96, BT-103
    pub(crate) vat_rate: Option<Num>,
    /// BT-97, BT-104
    pub(crate) reason: Option<String>,
    /// BT-98, BT-105
    pub(crate) reason_code: Option<String>,
}

/// BG-27 and BG-28: an allowance or a charge on one line.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct LineAdjustment {
    /// BT-136, BT-141
    pub(crate) amount: Option<Num>,
    /// BT-137, BT-142
    pub(crate) base: Option<Num>,
    /// BT-138, BT-143
    pub(crate) percent: Option<Num>,
    /// BT-139, BT-144
    pub(crate) reason: Option<String>,
    /// BT-140, BT-145
    pub(crate) reason_code: Option<String>,
}

/// BG-22: the totals.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Totals {
    /// BT-106
    pub(crate) lines: Option<Num>,
    /// BT-107
    pub(crate) allowances: Option<Num>,
    /// BT-108
    pub(crate) charges: Option<Num>,
    /// BT-109
    pub(crate) without_vat: Option<Num>,
    /// BT-110
    pub(crate) vat: Option<Num>,
    /// BT-111
    pub(crate) vat_in_tax_currency: Option<Num>,
    /// BT-112
    pub(crate) with_vat: Option<Num>,
    /// BT-113
    pub(crate) prepaid: Option<Num>,
    /// BT-114
    pub(crate) rounding: Option<Num>,
    /// BT-115
    pub(crate) due: Option<Num>,
}

/// BG-23: the VAT of one category and rate.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Vat {
    /// BT-118
    pub(crate) category: Option<String>,
    /// BT-119
    pub(crate) rate: Option<Num>,
    /// BT-116
    pub(crate) taxable: Option<Num>,
    /// BT-117
    pub(crate) amount: Option<Num>,
    /// BT-120
    pub(crate) exemption_reason: Option<String>,
    /// BT-121
    pub(crate) exemption_code: Option<String>,
}

/// BG-1: a note.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Note {
    /// BT-21
    pub(crate) subject: Option<String>,
    /// BT-22
    pub(crate) text: String,
}

/// BG-24: a document that supports the invoice: a link, or a file it carries (a file of the run once read).
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Document {
    /// BT-122
    pub(crate) id: Option<String>,
    /// BT-123
    pub(crate) description: Option<String>,
    /// BT-124
    pub(crate) url: Option<String>,
    /// BT-125's file name and media type
    pub(crate) name: Option<String>,
    pub(crate) media_type: Option<String>,
    /// BT-125: the file of the run
    pub(crate) file: serde_json::Value,
    /// BT-125 as the invoice carries it (Base64), until it is a file of the run.
    #[serde(skip)]
    pub(crate) content: Option<String>,
}

/// BG-14, BG-26: a period.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Period {
    /// BT-73, BT-134
    pub(crate) start: Option<String>,
    /// BT-74, BT-135
    pub(crate) end: Option<String>,
}

/// BG-32: an attribute of an item.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Attribute {
    /// BT-160
    pub(crate) name: Option<String>,
    /// BT-161
    pub(crate) value: Option<String>,
}

/// BG-3: an invoice this one follows on from (the one a credit note corrects).
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Preceding {
    /// BT-25
    pub(crate) number: Option<String>,
    /// BT-26
    pub(crate) issue_date: Option<String>,
}

/// BG-25: a line.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Line {
    /// BT-126
    pub(crate) id: Option<String>,
    /// BT-127
    pub(crate) note: Option<String>,
    /// BT-128
    pub(crate) object_id: Option<Id>,
    /// BT-129
    pub(crate) quantity: Option<Num>,
    /// BT-130
    pub(crate) unit_code: Option<String>,
    /// BT-130's plain name
    pub(crate) unit: Option<String>,
    /// BT-131
    pub(crate) net_amount: Option<Num>,
    /// BT-132
    pub(crate) order_line: Option<String>,
    /// BT-133
    pub(crate) accounting_reference: Option<String>,
    /// BG-26
    pub(crate) period: Option<Period>,
    /// BG-27
    pub(crate) allowances: Vec<LineAdjustment>,
    /// BG-28
    pub(crate) charges: Vec<LineAdjustment>,
    /// BT-146
    pub(crate) net_price: Option<Num>,
    /// BT-147
    pub(crate) price_discount: Option<Num>,
    /// BT-148
    pub(crate) gross_price: Option<Num>,
    /// BT-149
    pub(crate) price_quantity: Option<Num>,
    /// BT-150
    pub(crate) price_unit_code: Option<String>,
    /// BT-151
    pub(crate) vat_category: Option<String>,
    /// BT-152
    pub(crate) vat_rate: Option<Num>,
    /// BT-153
    pub(crate) name: Option<String>,
    /// BT-154
    pub(crate) description: Option<String>,
    /// BT-155
    pub(crate) seller_item_id: Option<String>,
    /// BT-156
    pub(crate) buyer_item_id: Option<String>,
    /// BT-157
    pub(crate) standard_item_id: Option<Id>,
    /// BT-158
    pub(crate) classifications: Vec<Id>,
    /// BT-159
    pub(crate) origin_country: Option<String>,
    /// BG-32
    pub(crate) attributes: Vec<Attribute>,
}

/// The invoice.
#[derive(Debug, Clone, Default, Serialize)]
pub(crate) struct Invoice {
    /// BT-1
    pub(crate) number: Option<String>,
    /// BT-3, as invoice or credit note
    #[serde(rename = "type")]
    pub(crate) kind: Option<String>,
    /// BT-3
    pub(crate) type_code: Option<String>,
    /// BT-3's plain name
    pub(crate) type_name: Option<String>,
    /// BT-2
    pub(crate) issue_date: Option<String>,
    /// BT-9
    pub(crate) due_date: Option<String>,
    /// BT-7
    pub(crate) tax_point_date: Option<String>,
    /// BT-8
    pub(crate) tax_point_code: Option<String>,
    /// BT-5
    pub(crate) currency: Option<String>,
    /// BT-6
    pub(crate) tax_currency: Option<String>,
    /// BT-10 (in Germany, the Leitweg-ID)
    pub(crate) buyer_reference: Option<String>,
    /// BT-11
    pub(crate) project_reference: Option<String>,
    /// BT-12
    pub(crate) contract_reference: Option<String>,
    /// BT-13
    pub(crate) order_reference: Option<String>,
    /// BT-14
    pub(crate) sales_order_reference: Option<String>,
    /// BT-15
    pub(crate) receiving_advice_reference: Option<String>,
    /// BT-16
    pub(crate) despatch_advice_reference: Option<String>,
    /// BT-17
    pub(crate) tender_reference: Option<String>,
    /// BT-18
    pub(crate) object_reference: Option<Id>,
    /// BT-19
    pub(crate) buyer_accounting_reference: Option<String>,
    /// BG-3
    pub(crate) preceding_invoices: Vec<Preceding>,
    /// BG-14
    pub(crate) period: Option<Period>,
    /// BG-4
    pub(crate) seller: Party,
    /// BG-7
    pub(crate) buyer: Party,
    /// BG-10
    pub(crate) payee: Option<Payee>,
    /// BG-11
    pub(crate) tax_representative: Option<TaxRepresentative>,
    /// BG-13
    pub(crate) delivery: Delivery,
    /// BG-16, BT-20
    pub(crate) payment: Payment,
    /// BG-20
    pub(crate) allowances: Vec<Adjustment>,
    /// BG-21
    pub(crate) charges: Vec<Adjustment>,
    /// BG-22
    pub(crate) totals: Totals,
    /// BG-23
    pub(crate) vat_breakdown: Vec<Vat>,
    /// BG-1
    pub(crate) notes: Vec<Note>,
    /// BG-24
    pub(crate) documents: Vec<Document>,
    /// BG-25
    pub(crate) lines: Vec<Line>,
}

/// Something wrong with an invoice: the rule it breaks, the business term it is about, and what to fix, in words.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Problem {
    pub(crate) rule: String,
    pub(crate) field: String,
    pub(crate) message: String,
}

impl Problem {
    pub(crate) fn new(rule: &str, field: &str, message: impl Into<String>) -> Self {
        Self {
            rule: rule.to_owned(),
            field: field.to_owned(),
            message: message.into(),
        }
    }
}

/// A note's text with its subject taken off the front, as XRechnung and Factur-X write it in UBL: `#AAI#text`.
pub(crate) fn note(text: &str, subject: Option<String>) -> Note {
    if subject.is_none()
        && let Some(rest) = text.strip_prefix('#')
        && let Some((code, body)) = rest.split_once('#')
        && (2..=3).contains(&code.len())
        && code.chars().all(|c| c.is_ascii_uppercase())
    {
        return Note {
            subject: Some(code.to_owned()),
            text: body.trim().to_owned(),
        };
    }
    Note {
        subject,
        text: text.trim().to_owned(),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn numbers_are_numbers_and_notes_lose_their_subject() {
        let n = Num(Decimal::from_str("336.90").unwrap());
        assert_eq!(serde_json::to_string(&n).unwrap(), "336.9");
        let with = note("#ADU#Terms apply.", None);
        assert_eq!(
            (with.subject.as_deref(), with.text.as_str()),
            (Some("ADU"), "Terms apply.")
        );
        let plain = note("#1 in town", None);
        assert_eq!((plain.subject, plain.text.as_str()), (None, "#1 in town"));
    }
}
