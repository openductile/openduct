// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The code lists an e-invoice's codes are checked against, with a plain name for those a person reads: document
//! types (UNTDID 1001), VAT categories (UNTDID 5305), payment means (UNTDID 4461), units of measure (UN/ECE
//! Recommendation 20, and Recommendation 21's packages written with an X before them), currencies (ISO 4217),
//! countries (ISO 3166-1, with EN 16931's 1A for Kosovo and XI for Northern Ireland) and attachments' media types.

use std::collections::HashMap;
use std::sync::OnceLock;

/// The document types EN 16931 allows, each with its plain name: (code, name, a credit note).
const TYPES: &[(&str, &str, bool)] = &[
    ("71", "request for payment", false),
    ("80", "debit note related to goods or services", false),
    ("81", "credit note related to goods or services", true),
    ("82", "metered services invoice", false),
    ("83", "credit note related to financial adjustments", true),
    ("84", "debit note related to financial adjustments", false),
    ("102", "tax notification", false),
    ("130", "invoicing data sheet", false),
    ("202", "direct payment valuation", false),
    ("203", "provisional payment valuation", false),
    ("204", "payment valuation", false),
    ("211", "interim application for payment", false),
    ("218", "final payment request based on completion of work", false),
    ("219", "payment request for completed units", false),
    ("261", "self-billed credit note", true),
    ("262", "consolidated credit note - goods and services", true),
    ("295", "price variation invoice", false),
    ("296", "credit note for price variation", true),
    ("308", "delcredere credit note", true),
    ("325", "proforma invoice", false),
    ("326", "partial invoice", false),
    ("331", "commercial invoice which includes a packing list", false),
    ("380", "commercial invoice", false),
    ("381", "credit note", true),
    ("382", "commission note", false),
    ("383", "debit note", false),
    ("384", "corrected invoice", false),
    ("385", "consolidated invoice", false),
    ("386", "prepayment invoice", false),
    ("387", "hire invoice", false),
    ("388", "tax invoice", false),
    ("389", "self-billed invoice", false),
    ("390", "delcredere invoice", false),
    ("393", "factored invoice", false),
    ("394", "lease invoice", false),
    ("395", "consignment invoice", false),
    ("396", "factored credit note", true),
    ("420", "optical character reading payment credit note", true),
    ("456", "debit advice", false),
    ("457", "reversal of debit", false),
    ("458", "reversal of credit", true),
    ("527", "self-billed debit note", false),
    ("532", "forwarder's credit note", true),
    ("553", "forwarder's invoice discrepancy report", false),
    ("575", "insurer's invoice", false),
    ("623", "forwarder's invoice", false),
    ("633", "port charges documents", false),
    ("751", "invoice information for accounting purposes", false),
    ("780", "freight invoice", false),
    ("817", "claim notification", false),
    ("870", "consular invoice", false),
    ("875", "partial construction invoice", false),
    ("876", "partial final construction invoice", false),
    ("877", "final construction invoice", false),
    ("935", "customs invoice", false),
];

/// A document type's plain name and whether it is a credit note; `None` for a code EN 16931 does not allow.
pub(crate) fn document_type(code: &str) -> Option<(&'static str, bool)> {
    TYPES
        .iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, name, credit)| (*name, *credit))
}

/// The VAT categories: (code, plain name, the letters EN 16931's rules for it are named with).
const VAT: &[(&str, &str, &str)] = &[
    ("S", "standard rate", "S"),
    ("Z", "zero rated", "Z"),
    ("E", "exempt from VAT", "E"),
    ("AE", "reverse charge", "AE"),
    ("K", "intra-community supply", "IC"),
    ("G", "export outside the EU", "G"),
    ("O", "outside the scope of VAT", "O"),
    ("L", "Canary Islands general indirect tax (IGIC)", "IG"),
    ("M", "Ceuta and Melilla tax (IPSI)", "IP"),
    ("B", "transferred VAT (Italy)", "B"),
];

/// A VAT category's plain name and its rules' letters; `None` for a code EN 16931 does not allow.
pub(crate) fn vat_category(code: &str) -> Option<(&'static str, &'static str)> {
    VAT.iter()
        .find(|(c, _, _)| *c == code)
        .map(|(_, name, rules)| (*name, *rules))
}

/// The payment means a person meets most, by their plain name; any code of UNTDID 4461 (1 to 97, and ZZZ) is allowed.
const PAYMENT_MEANS: &[(&str, &str)] = &[
    ("1", "not defined"),
    ("10", "cash"),
    ("20", "cheque"),
    ("30", "credit transfer"),
    ("31", "debit transfer"),
    ("42", "payment to a bank account"),
    ("48", "bank card"),
    ("49", "direct debit"),
    ("54", "credit card"),
    ("55", "debit card"),
    ("57", "standing agreement"),
    ("58", "SEPA credit transfer"),
    ("59", "SEPA direct debit"),
    ("68", "online payment service"),
    ("97", "clearing between partners"),
    ("ZZZ", "mutually defined"),
];

/// A payment means' plain name (`payment means 21` for one without a name here); `None` when not a code of the list.
pub(crate) fn payment_means(code: &str) -> Option<String> {
    if let Some((_, name)) = PAYMENT_MEANS.iter().find(|(c, _)| *c == code) {
        return Some((*name).to_owned());
    }
    let n: u32 = code.parse().ok().filter(|_| !code.starts_with('0'))?;
    (1..=97).contains(&n).then(|| format!("payment means {code}"))
}

/// Currencies (ISO 4217): those in use, and a few withdrawn lately that older invoices still name.
const CURRENCIES: &str = "AED AFN ALL AMD ANG AOA ARS AUD AWG AZN BAM BBD BDT BHD BIF BMD BND BOB BOV BRL BSD BTN \
     BWP BYN BZD CAD CDF CHE CHF CHW CLF CLP CNY COP COU CRC CUC CUP CVE CZK DJF DKK DOP DZD EGP ERN ETB EUR FJD FKP \
     GBP GEL GHS GIP GMD GNF GTQ GYD HKD HNL HRK HTG HUF IDR ILS INR IQD IRR ISK JMD JOD JPY KES KGS KHR KMF KPW KRW \
     KWD KYD KZT LAK LBP LKR LRD LSL LYD MAD MDL MGA MKD MMK MNT MOP MRU MUR MVR MWK MXN MXV MYR MZN NAD NGN NIO NOK \
     NPR NZD OMR PAB PEN PGK PHP PKR PLN PYG QAR RON RSD RUB RWF SAR SBD SCR SDG SEK SGD SHP SLE SLL SOS SRD SSP STN \
     SVC SYP SZL THB TJS TMT TND TOP TRY TTD TWD TZS UAH UGX USD USN UYI UYU UYW UZS VED VES VND VUV WST XAD XAF XAG \
     XAU XBA XBB XBC XBD XCD XCG XDR XOF XPD XPF XPT XSU XTS XUA XXX YER ZAR ZMW ZWG ZWL";

/// Countries (ISO 3166-1 alpha-2), with 1A (Kosovo) and XI (Northern Ireland), as EN 16931's list has them.
const COUNTRIES: &str = "1A AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO \
     BQ BR BS BT BV BW BY BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER \
     ES ET FI FJ FK FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN \
     IO IQ IR IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH \
     MK ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM PN \
     PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF TG TH TJ \
     TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS XI YE YT ZA ZM ZW";

pub(crate) fn currency(code: &str) -> bool {
    code.len() == 3 && CURRENCIES.split(' ').any(|c| c == code)
}

pub(crate) fn country(code: &str) -> bool {
    code.len() == 2 && COUNTRIES.split(' ').any(|c| c == code)
}

/// The media types an attached document may be (EN 16931's BR-CL-24).
pub(crate) const MEDIA_TYPES: &[&str] = &[
    "application/pdf",
    "image/png",
    "image/jpeg",
    "text/csv",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "application/vnd.oasis.opendocument.spreadsheet",
];

/// UN/ECE Recommendation 20, revision 17: each code, its name, and `deleted` for one taken out of the list.
const UNITS: &str = include_str!("units.tsv");

/// Recommendation 21's packages a person meets most, written as EN 16931 writes them (X and the code).
const PACKAGES: &[(&str, &str)] = &[
    ("XBA", "barrel"),
    ("XBE", "bundle"),
    ("XBG", "bag"),
    ("XBO", "bottle"),
    ("XBX", "box"),
    ("XCR", "crate"),
    ("XCS", "case"),
    ("XCT", "carton"),
    ("XDR", "drum"),
    ("XKG", "keg"),
    ("XPA", "packet"),
    ("XPK", "package"),
    ("XPP", "piece"),
    ("XPX", "pallet"),
    ("XRO", "roll"),
    ("XSA", "sack"),
    ("XST", "sheet"),
    ("XTU", "tube"),
];

/// What a unit code is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unit {
    /// A unit of the lists, with its plain name.
    Known(String),
    /// A code Recommendation 20 has taken out of its list.
    Deleted(String),
    /// Not a code of either list.
    Unknown,
}

fn units() -> &'static HashMap<&'static str, (&'static str, bool)> {
    static UNIT_NAMES: OnceLock<HashMap<&'static str, (&'static str, bool)>> = OnceLock::new();
    UNIT_NAMES.get_or_init(|| {
        UNITS
            .lines()
            .filter_map(|line| {
                let mut parts = line.split('\t');
                let code = parts.next()?;
                let name = parts.next()?;
                Some((code, (name, parts.next() == Some("deleted"))))
            })
            .collect()
    })
}

/// A unit code: its plain name, or why it is not one.
pub(crate) fn unit(code: &str) -> Unit {
    if let Some((name, deleted)) = units().get(code) {
        return if *deleted {
            Unit::Deleted((*name).to_owned())
        } else {
            Unit::Known((*name).to_owned())
        };
    }
    if let Some((_, name)) = PACKAGES.iter().find(|(c, _)| *c == code) {
        return Unit::Known((*name).to_owned());
    }
    // Recommendation 21: X and two letters or digits - a package, its name not kept here.
    let mut chars = code.chars();
    if chars.next() == Some('X')
        && code.len() == 3
        && chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    {
        return Unit::Known(format!("package ({code})"));
    }
    Unit::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_known_and_named() {
        assert_eq!(document_type("381"), Some(("credit note", true)));
        assert_eq!(document_type("380"), Some(("commercial invoice", false)));
        assert_eq!(document_type("999"), None);
        assert_eq!(vat_category("K"), Some(("intra-community supply", "IC")));
        assert_eq!(vat_category("X"), None);
        assert_eq!(payment_means("58").as_deref(), Some("SEPA credit transfer"));
        assert_eq!(payment_means("21").as_deref(), Some("payment means 21"));
        assert_eq!(payment_means("98"), None);
        assert_eq!(payment_means("030"), None);
        assert!(currency("EUR") && currency("CHF") && !currency("EURO") && !currency("ABC"));
        assert!(country("DE") && country("XI") && country("1A") && !country("UK"));
        assert_eq!(unit("H87"), Unit::Known("piece".into()));
        assert_eq!(unit("C62"), Unit::Known("one".into()));
        assert_eq!(unit("XPP"), Unit::Known("piece".into()));
        assert_eq!(unit("XQQ"), Unit::Known("package (XQQ)".into()));
        assert_eq!(unit("05"), Unit::Deleted("lift".into()));
        assert_eq!(unit("PIECES"), Unit::Unknown);
        assert!(units().len() > 2_000);
    }
}
