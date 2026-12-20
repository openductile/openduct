// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! An invoice's checks: the fields EN 16931 makes mandatory, its calculation rules (the totals add up, the VAT of each
//! category is its taxable amount times its rate), its rules for each VAT category, and the codes of its code lists -
//! each problem named by the rule it breaks (`BR-CO-15`), the business term it is about and what is wrong, in words.
//! With XRechnung's and Peppol BIS Billing's own rules for the fields they add. Not the full Schematron: see
//! `docs/studio/e-invoices.md` for which rules are checked.

use std::collections::BTreeMap;

use rust_decimal::{Decimal, RoundingStrategy};

use super::codes;
use super::model::{Invoice, Num, Party, Problem};
use super::spec::{Family, Spec};

fn round2(d: Decimal) -> Decimal {
    d.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero)
}

fn money(d: Decimal) -> String {
    format!("{:.2}", round2(d))
}

fn value(n: Option<Num>) -> Decimal {
    n.map(|n| n.0).unwrap_or_default()
}

/// A VAT category and rate, as the breakdown groups them.
type Key = (String, Option<Decimal>);

fn key(category: Option<&String>, rate: Option<Num>) -> Key {
    (
        category.cloned().unwrap_or_default(),
        rate.map(|r| r.0.normalize()),
    )
}

fn rate_text(rate: Option<Decimal>) -> String {
    rate.map_or_else(|| "no rate".to_owned(), |r| format!("{r}%"))
}

struct Checks<'a> {
    invoice: &'a Invoice,
    out: Vec<Problem>,
}

impl Checks<'_> {
    fn problem(&mut self, rule: &str, field: &str, message: impl Into<String>) {
        self.out.push(Problem::new(rule, field, message));
    }

    fn present<T>(&mut self, value: Option<&T>, rule: &str, field: &str, what: &str) {
        if value.is_none() {
            self.problem(rule, field, format!("{what} ({field}) is missing"));
        }
    }

    /// The fields every invoice has.
    fn mandatory(&mut self, spec: &Spec) {
        let i = self.invoice;
        if spec.name == "not said" {
            self.problem(
                "BR-01",
                "BT-24",
                "the specification identifier (BT-24) is missing",
            );
        }
        self.present(i.number.as_ref(), "BR-02", "BT-1", "the invoice number");
        self.present(i.issue_date.as_ref(), "BR-03", "BT-2", "the issue date");
        self.present(i.type_code.as_ref(), "BR-04", "BT-3", "the invoice type code");
        self.present(i.currency.as_ref(), "BR-05", "BT-5", "the currency");
        self.present(i.seller.name.as_ref(), "BR-06", "BT-27", "the seller's name");
        self.present(i.buyer.name.as_ref(), "BR-07", "BT-44", "the buyer's name");
        if i.seller.address.is_empty() {
            self.problem("BR-08", "BG-5", "the seller's postal address (BG-5) is missing");
        }
        self.present(
            i.seller.address.country.as_ref(),
            "BR-09",
            "BT-40",
            "the seller's country",
        );
        if i.buyer.address.is_empty() {
            self.problem("BR-10", "BG-8", "the buyer's postal address (BG-8) is missing");
        }
        self.present(
            i.buyer.address.country.as_ref(),
            "BR-11",
            "BT-55",
            "the buyer's country",
        );
        let t = &i.totals;
        if !spec.summary_only() {
            self.present(
                t.lines.as_ref(),
                "BR-12",
                "BT-106",
                "the sum of the lines' net amounts",
            );
        }
        self.present(t.without_vat.as_ref(), "BR-13", "BT-109", "the total without VAT");
        self.present(t.with_vat.as_ref(), "BR-14", "BT-112", "the total with VAT");
        self.present(t.due.as_ref(), "BR-15", "BT-115", "the amount due");
        if i.seller.ids.is_empty() && i.seller.legal_id.is_none() && i.seller.vat_id.is_none() {
            self.problem(
                "BR-CO-26",
                "BT-31",
                "the seller is not identified: give its VAT id (BT-31), its legal registration (BT-30) or another \
                 identifier (BT-29)",
            );
        }
        if value(t.due) > Decimal::ZERO && i.due_date.is_none() && i.payment.terms.is_none() {
            self.problem(
                "BR-CO-25",
                "BT-9",
                "an amount is due but neither a due date (BT-9) nor payment terms (BT-20) say when",
            );
        }
        if i.tax_point_date.is_some() && i.tax_point_code.is_some() {
            self.problem(
                "BR-CO-03",
                "BT-7",
                "both a tax point date (BT-7) and a tax point code (BT-8) are given: give one",
            );
        }
        if i.tax_currency.is_some() && t.vat_in_tax_currency.is_none() {
            self.problem(
                "BR-53",
                "BT-111",
                "a tax currency (BT-6) is given but not the VAT in it (BT-111)",
            );
        }
        for p in &i.preceding_invoices {
            if p.number.is_none() {
                self.problem(
                    "BR-55",
                    "BT-25",
                    "a preceding invoice is named without its number (BT-25)",
                );
            }
        }
        for d in &i.documents {
            if d.id.is_none() {
                self.problem(
                    "BR-52",
                    "BT-122",
                    "a supporting document has no reference (BT-122)",
                );
            }
        }
        for (party, rule, field) in [(&i.seller, "BR-62", "BT-34"), (&i.buyer, "BR-63", "BT-49")] {
            if party
                .electronic_address
                .as_ref()
                .is_some_and(|a| a.scheme.is_none())
            {
                self.problem(
                    rule,
                    field,
                    format!("the electronic address ({field}) does not say its scheme"),
                );
            }
        }
    }

    /// Each line's own fields, and its allowances and charges.
    fn lines(&mut self, spec: &Spec) {
        let i = self.invoice;
        if spec.summary_only() {
            return;
        }
        if i.lines.is_empty() {
            self.problem("BR-16", "BG-25", "the invoice has no lines (BG-25)");
        }
        for (n, l) in i.lines.iter().enumerate() {
            let at = format!("line {}", l.id.clone().unwrap_or_else(|| (n + 1).to_string()));
            for (missing, rule, field, what) in [
                (l.id.is_none(), "BR-21", "BT-126", "its identifier"),
                (l.quantity.is_none(), "BR-22", "BT-129", "its quantity"),
                (l.unit_code.is_none(), "BR-23", "BT-130", "its unit of measure"),
                (l.net_amount.is_none(), "BR-24", "BT-131", "its net amount"),
                (l.name.is_none(), "BR-25", "BT-153", "its item's name"),
                (l.net_price.is_none(), "BR-26", "BT-146", "its net price"),
                (l.vat_category.is_none(), "BR-CO-04", "BT-151", "its VAT category"),
            ] {
                if missing {
                    self.problem(rule, field, format!("{at}: {what} ({field}) is missing"));
                }
            }
            if l.net_price.is_some_and(|p| p.0 < Decimal::ZERO) {
                self.problem("BR-27", "BT-146", format!("{at}: its net price is negative"));
            }
            if l.gross_price.is_some_and(|p| p.0 < Decimal::ZERO) {
                self.problem("BR-28", "BT-148", format!("{at}: its gross price is negative"));
            }
            for a in &l.allowances {
                self.present(
                    a.amount.as_ref(),
                    "BR-41",
                    "BT-136",
                    &format!("{at}: an allowance's amount"),
                );
                if a.reason.is_none() && a.reason_code.is_none() {
                    self.problem(
                        "BR-42",
                        "BT-139",
                        format!("{at}: an allowance gives no reason (BT-139, BT-140)"),
                    );
                }
            }
            for c in &l.charges {
                self.present(
                    c.amount.as_ref(),
                    "BR-43",
                    "BT-141",
                    &format!("{at}: a charge's amount"),
                );
                if c.reason.is_none() && c.reason_code.is_none() {
                    self.problem(
                        "BR-44",
                        "BT-144",
                        format!("{at}: a charge gives no reason (BT-144, BT-145)"),
                    );
                }
            }
            if l.standard_item_id.as_ref().is_some_and(|s| s.scheme.is_none()) {
                self.problem(
                    "BR-64",
                    "BT-157",
                    format!("{at}: its standard item id does not say its scheme"),
                );
            }
            if l.classifications.iter().any(|c| c.scheme.is_none()) {
                self.problem(
                    "BR-65",
                    "BT-158",
                    format!("{at}: an item classification does not say its scheme"),
                );
            }
            // Quantity times the price for its base quantity, plus charges, less allowances (Peppol's R120).
            if let (Some(q), Some(p), Some(net)) = (l.quantity, l.net_price, l.net_amount) {
                let base = l
                    .price_quantity
                    .map(|b| b.0)
                    .filter(|b| !b.is_zero())
                    .unwrap_or(Decimal::ONE);
                let adjusted: Decimal = l.charges.iter().map(|c| value(c.amount)).sum::<Decimal>()
                    - l.allowances.iter().map(|a| value(a.amount)).sum::<Decimal>();
                let worked = q.0 * p.0 / base + adjusted;
                if (round2(worked) - net.0).abs() > Decimal::new(2, 2) {
                    self.problem(
                        "PEPPOL-EN16931-R120",
                        "BT-131",
                        format!(
                            "{at}: its net amount is {} but its quantity times its price, with its allowances and \
                             charges, is {}",
                            money(net.0),
                            money(worked)
                        ),
                    );
                }
            }
        }
    }

    /// The allowances and charges on the whole invoice.
    fn adjustments(&mut self) {
        let i = self.invoice;
        for (list, [amount, category, reason], kind) in [
            (
                &i.allowances,
                [("BR-31", "BT-92"), ("BR-32", "BT-95"), ("BR-33", "BT-97")],
                "an allowance",
            ),
            (
                &i.charges,
                [("BR-36", "BT-99"), ("BR-37", "BT-102"), ("BR-38", "BT-104")],
                "a charge",
            ),
        ] {
            for a in list {
                if a.amount.is_none() {
                    self.problem(
                        amount.0,
                        amount.1,
                        format!("{kind} on the invoice has no amount ({})", amount.1),
                    );
                }
                if a.vat_category.is_none() {
                    self.problem(
                        category.0,
                        category.1,
                        format!("{kind} on the invoice has no VAT category"),
                    );
                }
                if a.reason.is_none() && a.reason_code.is_none() {
                    self.problem(
                        reason.0,
                        reason.1,
                        format!("{kind} on the invoice gives no reason"),
                    );
                }
            }
        }
    }

    /// The totals add up (EN 16931's calculation rules, BR-CO-10 to BR-CO-16).
    fn totals(&mut self, spec: &Spec) {
        let i = self.invoice;
        let t = &i.totals;
        let lines: Decimal = i.lines.iter().map(|l| value(l.net_amount)).sum();
        let allowances: Decimal = i.allowances.iter().map(|a| value(a.amount)).sum();
        let charges: Decimal = i.charges.iter().map(|c| value(c.amount)).sum();
        let vat: Decimal = i.vat_breakdown.iter().map(|v| value(v.amount)).sum();
        let mut sum =
            |rule: &str, field: &str, given: Option<Num>, worked: Decimal, what: &str, how: &str| {
                if let Some(given) = given
                    && round2(given.0) != round2(worked)
                {
                    self.problem(
                        rule,
                        field,
                        format!("{what} is {} but {how} is {}", money(given.0), money(worked)),
                    );
                }
            };
        if !spec.summary_only() {
            sum(
                "BR-CO-10",
                "BT-106",
                t.lines,
                lines,
                "the sum of the lines",
                "the lines' net amounts add up to",
            );
        }
        if !i.allowances.is_empty() || t.allowances.is_some() {
            let given = t.allowances.or(Some(Num(Decimal::ZERO)));
            sum(
                "BR-CO-11",
                "BT-107",
                given,
                allowances,
                "the sum of allowances",
                "the allowances add up to",
            );
        }
        if !i.charges.is_empty() || t.charges.is_some() {
            let given = t.charges.or(Some(Num(Decimal::ZERO)));
            sum(
                "BR-CO-12",
                "BT-108",
                given,
                charges,
                "the sum of charges",
                "the charges add up to",
            );
        }
        let without = value(t.lines) - value(t.allowances) + value(t.charges);
        sum(
            "BR-CO-13",
            "BT-109",
            t.without_vat,
            without,
            "the total without VAT",
            "the lines less allowances plus charges",
        );
        if !spec.summary_only() {
            sum(
                "BR-CO-14",
                "BT-110",
                t.vat.or(Some(Num(Decimal::ZERO))),
                vat,
                "the total VAT",
                "the VAT breakdown adds up to",
            );
        }
        let with = value(t.without_vat) + value(t.vat);
        sum(
            "BR-CO-15",
            "BT-112",
            t.with_vat,
            with,
            "the total with VAT",
            "the total without VAT plus the VAT",
        );
        let due = value(t.with_vat) - value(t.prepaid) + value(t.rounding);
        sum(
            "BR-CO-16",
            "BT-115",
            t.due,
            due,
            "the amount due",
            "the total with VAT less what was paid, rounded,",
        );
    }

    /// The VAT breakdown: one for each category and rate used, each worked out from what it covers.
    fn vat(&mut self, spec: &Spec) {
        let i = self.invoice;
        if spec.summary_only() {
            return;
        }
        if i.vat_breakdown.is_empty() {
            self.problem("BR-CO-18", "BG-23", "the invoice has no VAT breakdown (BG-23)");
        }
        // What each category and rate covers: the lines, less allowances, plus charges.
        let mut used: BTreeMap<Key, Decimal> = BTreeMap::new();
        for l in &i.lines {
            *used.entry(key(l.vat_category.as_ref(), l.vat_rate)).or_default() += value(l.net_amount);
        }
        for a in &i.allowances {
            *used.entry(key(a.vat_category.as_ref(), a.vat_rate)).or_default() -= value(a.amount);
        }
        for c in &i.charges {
            *used.entry(key(c.vat_category.as_ref(), c.vat_rate)).or_default() += value(c.amount);
        }
        for v in &i.vat_breakdown {
            let category = v.category.clone().unwrap_or_default();
            for (missing, rule, field, what) in [
                (v.taxable.is_none(), "BR-45", "BT-116", "its taxable amount"),
                (v.amount.is_none(), "BR-46", "BT-117", "its VAT amount"),
                (v.category.is_none(), "BR-47", "BT-118", "its VAT category"),
                (v.rate.is_none() && category != "O", "BR-48", "BT-119", "its rate"),
            ] {
                if missing {
                    self.problem(
                        rule,
                        field,
                        format!("a VAT breakdown: {what} ({field}) is missing"),
                    );
                }
            }
            let Some((name, letters)) = codes::vat_category(&category) else {
                continue;
            };
            let k = key(v.category.as_ref(), v.rate);
            if let (Some(taxable), Some(covered)) = (v.taxable, used.get(&k))
                && round2(taxable.0) != round2(*covered)
            {
                self.problem(
                    &format!("BR-{letters}-08"),
                    "BT-116",
                    format!(
                        "the VAT breakdown for {name} at {} has a taxable amount of {} but its lines, allowances and \
                         charges come to {}",
                        rate_text(k.1),
                        money(taxable.0),
                        money(*covered)
                    ),
                );
            }
            let zero = matches!(category.as_str(), "E" | "Z" | "AE" | "K" | "G" | "O");
            match (v.taxable, v.amount) {
                (_, Some(amount)) if zero && !amount.0.is_zero() => self.problem(
                    &format!("BR-{letters}-09"),
                    "BT-117",
                    format!("the VAT for {name} is {} but must be 0", money(amount.0)),
                ),
                (Some(taxable), Some(amount)) if !zero => {
                    let worked = round2(taxable.0 * value(v.rate) / Decimal::ONE_HUNDRED);
                    if (worked - amount.0).abs() > Decimal::ONE {
                        self.problem(
                            "BR-CO-17",
                            "BT-117",
                            format!(
                                "the VAT for {name} at {} is {} but {} times the rate is {}",
                                rate_text(k.1),
                                money(amount.0),
                                money(taxable.0),
                                money(worked)
                            ),
                        );
                    }
                }
                _ => {}
            }
            let exempt = v.exemption_reason.is_some() || v.exemption_code.is_some();
            let needs = matches!(category.as_str(), "E" | "AE" | "K" | "G" | "O");
            if needs && !exempt {
                self.problem(
                    &format!("BR-{letters}-10"),
                    "BT-120",
                    format!(
                        "the VAT breakdown for {name} does not say why there is no VAT (BT-120 or BT-121)"
                    ),
                );
            } else if matches!(category.as_str(), "S" | "Z") && exempt {
                self.problem(
                    &format!("BR-{letters}-10"),
                    "BT-120",
                    format!("the VAT breakdown for {name} gives an exemption reason, which it must not"),
                );
            }
        }
        for (k, _) in used {
            let (category, rate) = &k;
            let Some((name, letters)) = codes::vat_category(category) else {
                continue;
            };
            let covered = i
                .vat_breakdown
                .iter()
                .any(|v| v.category.as_deref() == Some(category.as_str()));
            if !covered {
                self.problem(
                    &format!("BR-{letters}-01"),
                    "BT-118",
                    format!(
                        "lines or allowances are {name} but the VAT breakdown has no {category} category"
                    ),
                );
            }
            let rate = rate.unwrap_or_default();
            let wrong_rate = match category.as_str() {
                "S" => rate <= Decimal::ZERO,
                "Z" | "E" | "AE" | "K" | "G" => !rate.is_zero(),
                _ => false,
            };
            if wrong_rate {
                self.problem(
                    &format!("BR-{letters}-05"),
                    "BT-152",
                    format!("a line of {name} has a VAT rate of {rate}%"),
                );
            }
        }
        self.vat_ids();
    }

    /// The VAT identifiers each category asks for (BR-S-02, BR-AE-02, BR-IC-02, BR-G-02, BR-O-02...).
    fn vat_ids(&mut self) {
        let i = self.invoice;
        let categories: Vec<&str> = i
            .lines
            .iter()
            .filter_map(|l| l.vat_category.as_deref())
            .chain(
                i.allowances
                    .iter()
                    .chain(&i.charges)
                    .filter_map(|a| a.vat_category.as_deref()),
            )
            .collect();
        let representative = i.tax_representative.as_ref().and_then(|t| t.vat_id.as_ref());
        let seller_vat = i.seller.vat_id.is_some() || representative.is_some();
        let seller_any = seller_vat || i.seller.tax_id.is_some();
        let buyer_vat = i.buyer.vat_id.is_some();
        let mut seen: Vec<&str> = Vec::new();
        for category in categories {
            if seen.contains(&category) {
                continue;
            }
            seen.push(category);
            let Some((name, letters)) = codes::vat_category(category) else {
                continue;
            };
            let wanted = match category {
                "S" | "Z" | "E" | "L" | "M" => {
                    (!seller_any).then_some("the seller's VAT id or tax registration")
                }
                "AE" if !seller_any || !(buyer_vat || i.buyer.legal_id.is_some()) => {
                    Some("the seller's VAT id and the buyer's VAT id or legal registration")
                }
                "K" if !seller_vat || !buyer_vat => Some("the seller's and the buyer's VAT ids"),
                "G" => (!seller_vat).then_some("the seller's VAT id"),
                _ => None,
            };
            if let Some(wanted) = wanted {
                self.problem(
                    &format!("BR-{letters}-02"),
                    "BT-31",
                    format!("an invoice with {name} must give {wanted}"),
                );
            }
            if category == "O" && (i.seller.vat_id.is_some() || representative.is_some() || buyer_vat) {
                self.problem(
                    "BR-O-02",
                    "BT-31",
                    "an invoice outside the scope of VAT must not give the seller's or the buyer's VAT id",
                );
            }
        }
    }

    /// Payment instructions.
    fn payment(&mut self) {
        let p = &self.invoice.payment;
        if (!p.accounts.is_empty() || p.card.is_some() || p.direct_debit.is_some()) && p.means_code.is_none()
        {
            self.problem(
                "BR-49",
                "BT-81",
                "payment details are given without the payment means code (BT-81)",
            );
        }
        if p.accounts.iter().any(|a| a.iban.is_none()) {
            self.problem(
                "BR-50",
                "BT-84",
                "an account to pay into has no account number (BT-84)",
            );
        }
        if matches!(p.means_code.as_deref(), Some("30" | "58")) && p.accounts.iter().all(|a| a.iban.is_none())
        {
            self.problem(
                "BR-61",
                "BT-84",
                "the payment is a credit transfer but no account to pay into (BT-84) is given",
            );
        }
        for iban in p.accounts.iter().filter_map(|a| a.iban.as_deref()) {
            if looks_like_iban(iban) && !iban_ok(iban) {
                self.problem(
                    "iban",
                    "BT-84",
                    format!("the IBAN {iban} is not a valid one: its check digits do not match"),
                );
            }
        }
    }

    /// Codes of the lists EN 16931 names (BR-CL rules), numbers with at most two decimals (BR-DEC rules), and VAT ids
    /// that start with a country (BR-CO-09).
    fn codes(&mut self) {
        let i = self.invoice;
        if let Some(code) = &i.type_code
            && codes::document_type(code).is_none()
        {
            self.problem(
                "BR-CL-01",
                "BT-3",
                format!("{code} is not an invoice type code EN 16931 allows"),
            );
        }
        for (code, rule, field) in [
            (&i.currency, "BR-CL-03", "BT-5"),
            (&i.tax_currency, "BR-CL-04", "BT-6"),
        ] {
            if let Some(code) = code
                && !codes::currency(code)
            {
                self.problem(rule, field, format!("{code} is not a currency code (ISO 4217)"));
            }
        }
        let mut countries: Vec<(&Option<String>, &str)> = vec![
            (&i.seller.address.country, "BT-40"),
            (&i.buyer.address.country, "BT-55"),
            (&i.delivery.address.country, "BT-80"),
        ];
        if let Some(t) = &i.tax_representative {
            countries.push((&t.address.country, "BT-69"));
        }
        countries.extend(i.lines.iter().map(|l| (&l.origin_country, "BT-159")));
        for (country, field) in countries {
            if let Some(c) = country
                && !codes::country(c)
            {
                self.problem(
                    "BR-CL-14",
                    field,
                    format!("{c} is not a country code (ISO 3166-1)"),
                );
            }
        }
        if let Some(code) = &i.payment.means_code
            && codes::payment_means(code).is_none()
        {
            self.problem(
                "BR-CL-16",
                "BT-81",
                format!("{code} is not a payment means code (UNTDID 4461)"),
            );
        }
        let categories = i
            .lines
            .iter()
            .map(|l| (&l.vat_category, "BT-151", "BR-CL-18"))
            .chain(
                i.vat_breakdown
                    .iter()
                    .map(|v| (&v.category, "BT-118", "BR-CL-18")),
            )
            .chain(
                i.allowances
                    .iter()
                    .map(|a| (&a.vat_category, "BT-95", "BR-CL-18")),
            )
            .chain(i.charges.iter().map(|c| (&c.vat_category, "BT-102", "BR-CL-18")));
        for (category, field, rule) in categories {
            if let Some(c) = category
                && codes::vat_category(c).is_none()
            {
                self.problem(
                    rule,
                    field,
                    format!("{c} is not a VAT category code EN 16931 allows"),
                );
            }
        }
        for l in &i.lines {
            for unit in [&l.unit_code, &l.price_unit_code].into_iter().flatten() {
                match codes::unit(unit) {
                    codes::Unit::Known(_) => {}
                    codes::Unit::Deleted(name) => self.problem(
                        "BR-CL-23",
                        "BT-130",
                        format!("{unit} ({name}) is a unit code UN/ECE Recommendation 20 no longer has"),
                    ),
                    codes::Unit::Unknown => self.problem(
                        "BR-CL-23",
                        "BT-130",
                        format!("{unit} is not a unit code (UN/ECE Recommendation 20 or 21)"),
                    ),
                }
            }
        }
        for d in &i.documents {
            if let Some(t) = &d.media_type
                && !codes::MEDIA_TYPES.contains(&t.as_str())
            {
                self.problem(
                    "BR-CL-24",
                    "BT-125",
                    format!("an attached document is {t}, which EN 16931 does not allow"),
                );
            }
        }
        for (party, field) in [(&i.seller, "BT-31"), (&i.buyer, "BT-48")] {
            self.vat_prefix(party, field);
        }
        if let Some(vat) = i.tax_representative.as_ref().and_then(|t| t.vat_id.as_ref())
            && !prefixed(vat)
        {
            self.problem(
                "BR-CO-09",
                "BT-63",
                format!("the VAT id {vat} does not start with its country's code"),
            );
        }
        self.decimals();
    }

    fn vat_prefix(&mut self, party: &Party, field: &str) {
        if let Some(vat) = &party.vat_id
            && !prefixed(vat)
        {
            self.problem(
                "BR-CO-09",
                field,
                format!("the VAT id {vat} does not start with its country's code"),
            );
        }
    }

    fn decimals(&mut self) {
        let i = self.invoice;
        let t = &i.totals;
        let mut amounts: Vec<(Option<Num>, &str)> = vec![
            (t.lines, "BT-106"),
            (t.allowances, "BT-107"),
            (t.charges, "BT-108"),
            (t.without_vat, "BT-109"),
            (t.vat, "BT-110"),
            (t.vat_in_tax_currency, "BT-111"),
            (t.with_vat, "BT-112"),
            (t.prepaid, "BT-113"),
            (t.rounding, "BT-114"),
            (t.due, "BT-115"),
        ];
        amounts.extend(
            i.vat_breakdown
                .iter()
                .flat_map(|v| [(v.taxable, "BT-116"), (v.amount, "BT-117")]),
        );
        amounts.extend(i.lines.iter().map(|l| (l.net_amount, "BT-131")));
        amounts.extend(i.allowances.iter().map(|a| (a.amount, "BT-92")));
        amounts.extend(i.charges.iter().map(|c| (c.amount, "BT-99")));
        for (amount, field) in amounts {
            if let Some(n) = amount
                && n.0.scale() > 2
            {
                self.problem(
                    "BR-DEC",
                    field,
                    format!("{} ({field}) has more than two decimals", n.0),
                );
            }
        }
    }

    /// XRechnung's own rules for the fields Germany asks for.
    fn xrechnung(&mut self) {
        let i = self.invoice;
        let c = &i.seller.contact;
        for (missing, rule, field, what) in [
            (
                i.payment.means_code.is_none(),
                "BR-DE-1",
                "BG-16",
                "the payment instructions",
            ),
            (c.is_empty(), "BR-DE-2", "BG-6", "the seller's contact"),
            (
                i.seller.address.city.is_none(),
                "BR-DE-3",
                "BT-37",
                "the seller's city",
            ),
            (
                i.seller.address.postal_code.is_none(),
                "BR-DE-4",
                "BT-38",
                "the seller's postal code",
            ),
            (
                c.name.is_none(),
                "BR-DE-5",
                "BT-41",
                "the seller's contact's name",
            ),
            (
                c.phone.is_none(),
                "BR-DE-6",
                "BT-42",
                "the seller's contact's telephone",
            ),
            (
                c.email.is_none(),
                "BR-DE-7",
                "BT-43",
                "the seller's contact's e-mail",
            ),
            (
                i.buyer.address.city.is_none(),
                "BR-DE-8",
                "BT-52",
                "the buyer's city",
            ),
            (
                i.buyer.address.postal_code.is_none(),
                "BR-DE-9",
                "BT-53",
                "the buyer's postal code",
            ),
            (
                i.buyer_reference.is_none(),
                "BR-DE-15",
                "BT-10",
                "the buyer reference (the Leitweg-ID)",
            ),
        ] {
            if missing {
                self.problem(
                    rule,
                    field,
                    format!("{what} ({field}) is missing, which XRechnung asks for"),
                );
            }
        }
    }

    /// Peppol BIS Billing 3.0's own rules for the fields it adds.
    fn peppol(&mut self, business_process: Option<&str>) {
        let i = self.invoice;
        if business_process.is_none() {
            self.problem(
                "PEPPOL-EN16931-R001",
                "BT-23",
                "the business process (BT-23) is missing",
            );
        }
        if i.buyer_reference.is_none() && i.order_reference.is_none() {
            self.problem(
                "PEPPOL-EN16931-R003",
                "BT-10",
                "neither a buyer reference (BT-10) nor an order reference (BT-13) is given",
            );
        }
        if i.buyer.electronic_address.is_none() {
            self.problem(
                "PEPPOL-EN16931-R010",
                "BT-49",
                "the buyer's electronic address (BT-49) is missing",
            );
        }
        if i.seller.electronic_address.is_none() {
            self.problem(
                "PEPPOL-EN16931-R020",
                "BT-34",
                "the seller's electronic address (BT-34) is missing",
            );
        }
    }
}

/// A VAT id that starts with a country's code (Greece's is EL).
fn prefixed(vat: &str) -> bool {
    let start = vat.get(..2).unwrap_or_default();
    start == "EL" || codes::country(start)
}

fn looks_like_iban(text: &str) -> bool {
    let compact: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    compact.len() >= 15
        && compact.iter().take(2).all(char::is_ascii_uppercase)
        && compact.iter().skip(2).take(2).all(char::is_ascii_digit)
}

/// An IBAN's check digits (ISO 13616: the number, its first four characters moved to its end, is 1 modulo 97).
fn iban_ok(text: &str) -> bool {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let moved = compact.chars().skip(4).chain(compact.chars().take(4));
    let mut rest: u32 = 0;
    for c in moved {
        let Some(d) = c.to_digit(36) else { return false };
        for digit in d.to_string().chars().filter_map(|x| x.to_digit(10)) {
            rest = (rest * 10 + digit) % 97;
        }
    }
    rest == 1
}

/// Every problem an invoice has.
pub(crate) fn check(invoice: &Invoice, spec: &Spec, business_process: Option<&str>) -> Vec<Problem> {
    let mut c = Checks {
        invoice,
        out: Vec::new(),
    };
    if spec.summary_only() {
        c.problem(
            "profile",
            "BT-24",
            format!(
                "the {} profile is a summary of an invoice: it carries no lines and not every field EN 16931 asks \
                 for",
                spec.profile.as_deref().unwrap_or_default()
            ),
        );
    }
    c.mandatory(spec);
    c.lines(spec);
    c.adjustments();
    c.totals(spec);
    c.vat(spec);
    c.payment();
    c.codes();
    match spec.family {
        Family::XRechnung => c.xrechnung(),
        Family::Peppol => c.peppol(business_process),
        _ => {}
    }
    c.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ibans_are_checked_by_their_digits() {
        assert!(iban_ok("DE79000000001234567890"));
        assert!(iban_ok("GB82 WEST 1234 5698 7654 32"));
        assert!(!iban_ok("GB82 WEST 1234 5698 7654 33"));
        assert!(looks_like_iban("DE79000000001234567890"));
        assert!(!looks_like_iban("12345678"));
        assert!(prefixed("DE123456789") && prefixed("EL123") && !prefixed("123456789"));
    }
}
