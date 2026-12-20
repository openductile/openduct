// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Reading an `invoice_check` step: the invoice's record, and what it is checked against.

use std::str::FromStr;

use rust_decimal::Decimal;
use serde_json::{Map, Value as Json};

use super::super::Reader;
use super::only;
use crate::data::invoice_check::{InvoiceCheckStep, Rounding};

impl Reader {
    pub(super) fn invoice_check(&self, s: &Map<String, Json>, at: &str) -> Result<InvoiceCheckStep, String> {
        only(
            s,
            at,
            &[
                "invoice",
                "text",
                "sources",
                "calculated",
                "own_companies",
                "supplier_currencies",
                "file",
                "date_order",
                "rounding",
                "tolerance",
            ],
        )?;
        let tree = |name: &str| {
            s.get(name)
                .filter(|v| !v.is_null())
                .map(|v| self.tree(v, &format!("{at}.{name}")))
                .transpose()
        };
        let invoice = tree("invoice")?
            .ok_or_else(|| format!("{at}.invoice: the invoice's record, as {{{{ steps.read.json }}}}"))?;
        let rounding = match s.get("rounding").filter(|v| !v.is_null()).map(Json::as_str) {
            None | Some(Some("either")) => Rounding::Either,
            Some(Some("per_line")) => Rounding::PerLine,
            Some(Some("per_total")) => Rounding::PerTotal,
            Some(_) => return Err(format!("{at}.rounding: per_line, per_total or either")),
        };
        let tolerance = match s.get("tolerance").filter(|v| !v.is_null()) {
            None => Decimal::ZERO,
            Some(v) => Decimal::from_str(v.as_str().map_or_else(|| v.to_string(), str::to_owned).trim())
                .ok()
                .filter(|t| !t.is_sign_negative() && *t <= Decimal::ONE)
                .ok_or_else(|| {
                    format!("{at}.tolerance: how far a sum may be off, from 0 (to the cent) to 1")
                })?,
        };
        let date_order = match s.get("date_order").filter(|v| !v.is_null()).map(Json::as_str) {
            None => None,
            Some(Some(order)) if openduct_value::written::is_order(order) => Some(order.trim().to_owned()),
            Some(_) => return Err(format!("{at}.date_order: day_first or month_first")),
        };
        Ok(InvoiceCheckStep {
            invoice,
            text: s
                .get("text")
                .filter(|v| !v.is_null())
                .map(|v| self.template(v, &format!("{at}.text")))
                .transpose()?,
            sources: tree("sources")?,
            calculated: tree("calculated")?,
            own_companies: tree("own_companies")?,
            supplier_currencies: tree("supplier_currencies")?,
            file: tree("file")?,
            date_order,
            rounding,
            tolerance,
        })
    }
}
