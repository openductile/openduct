// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! Which specification an e-invoice says it follows, from its specification identifier (BT-24: UBL's
//! `CustomizationID`, CII's guideline): XRechnung, Peppol BIS Billing 3.0, a Factur-X or ZUGFeRD profile, plain
//! EN 16931, or another specification of it.

/// What the identifier says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Spec {
    /// Its plain name: `XRechnung 3.0`, `Peppol BIS Billing 3.0`, `Factur-X / ZUGFeRD`, `EN 16931`...
    pub(crate) name: String,
    /// The profile, where the specification has them: `MINIMUM`, `BASIC WL`, `BASIC`, `EN 16931`, `EXTENDED`,
    /// `XRECHNUNG`.
    pub(crate) profile: Option<String>,
    pub(crate) family: Family,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Family {
    XRechnung,
    Peppol,
    FacturX,
    En16931,
    /// Another specification of EN 16931, or none it knows.
    Other,
}

impl Spec {
    /// The profiles that are a summary, without lines: Factur-X's MINIMUM and BASIC WL.
    pub(crate) fn summary_only(&self) -> bool {
        self.family == Family::FacturX && matches!(self.profile.as_deref(), Some("MINIMUM" | "BASIC WL"))
    }
}

fn spec(name: &str, profile: Option<&str>, family: Family) -> Spec {
    Spec {
        name: name.to_owned(),
        profile: profile.map(str::to_owned),
        family,
    }
}

/// The specification an identifier names. `hybrid` says the XML came out of a PDF (a Factur-X or ZUGFeRD file).
pub(crate) fn of(id: Option<&str>, hybrid: bool) -> Spec {
    let Some(id) = id.map(str::trim).filter(|i| !i.is_empty()) else {
        return spec("not said", None, Family::Other);
    };
    let lower = id.to_ascii_lowercase();
    if let Some(at) = lower.find("xrechnung_") {
        let version: String = lower
            .get(at + 10..)
            .unwrap_or_default()
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        let extension = if lower.contains("kosit:extension") {
            " (extension)"
        } else {
            ""
        };
        let profile = if hybrid { "XRECHNUNG" } else { "XRechnung" };
        return spec(
            &format!("XRechnung {version}{extension}"),
            Some(profile),
            Family::XRechnung,
        );
    }
    for (needle, name) in [
        (
            "urn:fdc:peppol.eu:2017:poacc:billing:3.0",
            "Peppol BIS Billing 3.0",
        ),
        (
            "urn:fdc:peppol.eu:2017:poacc:selfbilling:3.0",
            "Peppol BIS Self-Billing 3.0",
        ),
    ] {
        if lower.contains(needle) {
            return spec(name, Some(name), Family::Peppol);
        }
    }
    for (needle, profile) in [
        (":1p0:minimum", "MINIMUM"),
        (":2p0:minimum", "MINIMUM"),
        (":1p0:basicwl", "BASIC WL"),
        (":2p0:basicwl", "BASIC WL"),
        ("urn:factur-x.eu:1p0:basic", "BASIC"),
        ("urn:zugferd.de:2p0:basic", "BASIC"),
        ("urn:factur-x.eu:1p0:extended", "EXTENDED"),
        ("urn:zugferd.de:2p0:extended", "EXTENDED"),
    ] {
        if lower.contains(needle) && (lower.contains("factur-x") || lower.contains("zugferd")) {
            return spec("Factur-X / ZUGFeRD", Some(profile), Family::FacturX);
        }
    }
    if lower.contains("urn.cpro.gouv.fr:1p0:extended-ctc-fr") {
        return spec(
            "EN 16931, France's extended profile (EXTENDED-CTC-FR)",
            Some("EXTENDED-CTC-FR"),
            Family::Other,
        );
    }
    if lower == "urn:cen.eu:en16931:2017" {
        return if hybrid {
            spec("Factur-X / ZUGFeRD", Some("EN 16931"), Family::FacturX)
        } else {
            spec("EN 16931", Some("EN 16931"), Family::En16931)
        };
    }
    if lower.contains("urn:fdc:nen.nl:nlcius") {
        return spec("NLCIUS (EN 16931, Netherlands)", None, Family::Other);
    }
    if let Some(rest) = id.strip_prefix("urn:cen.eu:en16931:2017#compliant#") {
        return spec(&format!("EN 16931, as {rest} specifies it"), None, Family::Other);
    }
    if let Some(rest) = id.strip_prefix("urn:cen.eu:en16931:2017#conformant#") {
        return spec(&format!("EN 16931, extended by {rest}"), None, Family::Other);
    }
    spec(&format!("not EN 16931 ({id})"), None, Family::Other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_specification_and_profile_is_named() {
        let x = of(
            Some("urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0"),
            false,
        );
        assert_eq!((x.name.as_str(), x.family), ("XRechnung 3.0", Family::XRechnung));
        let ext = "urn:cen.eu:en16931:2017#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0#conformant#\
                   urn:xeinkauf.de:kosit:extension:xrechnung_3.0";
        assert_eq!(of(Some(ext), false).name, "XRechnung 3.0 (extension)");
        assert_eq!(of(Some(ext), true).profile.as_deref(), Some("XRECHNUNG"));
        let peppol = of(
            Some("urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0"),
            false,
        );
        assert_eq!(
            (peppol.name.as_str(), peppol.family),
            ("Peppol BIS Billing 3.0", Family::Peppol)
        );
        for (id, profile) in [
            ("urn:factur-x.eu:1p0:minimum", "MINIMUM"),
            ("urn:factur-x.eu:1p0:basicwl", "BASIC WL"),
            (
                "urn:cen.eu:en16931:2017#compliant#urn:factur-x.eu:1p0:basic",
                "BASIC",
            ),
            (
                "urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended",
                "EXTENDED",
            ),
            (
                "urn:cen.eu:en16931:2017#conformant#urn:zugferd.de:2p0:extended",
                "EXTENDED",
            ),
            ("urn:zugferd.de:2p0:basicwl", "BASIC WL"),
        ] {
            let s = of(Some(id), true);
            assert_eq!(
                (s.family, s.profile.as_deref()),
                (Family::FacturX, Some(profile)),
                "{id}"
            );
        }
        assert!(of(Some("urn:factur-x.eu:1p0:minimum"), true).summary_only());
        assert!(!of(Some("urn:cen.eu:en16931:2017"), true).summary_only());
        assert_eq!(
            of(Some("urn:cen.eu:en16931:2017"), true).profile.as_deref(),
            Some("EN 16931")
        );
        assert_eq!(of(Some("urn:cen.eu:en16931:2017"), false).family, Family::En16931);
        assert_eq!(of(None, false).name, "not said");
        assert!(
            of(Some("urn:cen.eu:en16931:2017#compliant#urn:x:y"), false)
                .name
                .contains("urn:x:y")
        );
        assert!(of(Some("something else"), false).name.starts_with("not EN 16931"));
    }
}
