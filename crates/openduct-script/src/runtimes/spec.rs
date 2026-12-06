// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! The packages a step names, each at one exact version (`requests==2.32.3`, `dayjs@1.11.13`), checked when the
//! workflow is read: a name never becomes an option of pip or npm, an address, a path, a range or a tag.

/// The most packages a step names.
pub const MAX_PACKAGES: usize = 50;

/// What runs a step's code: this machine's Python or Node.js.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Python,
    Node,
}

impl Kind {
    /// `python` or `node`, as a step's `runtime` says it.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "python" => Some(Self::Python),
            "node" => Some(Self::Node),
            _ => None,
        }
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Node => "node",
        }
    }

    /// The step kind it runs: `python` or `javascript`.
    #[must_use]
    pub const fn language(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::Node => "javascript",
        }
    }

    /// The name a person knows it by.
    #[must_use]
    pub const fn shown(self) -> &'static str {
        match self {
            Self::Python => "Python",
            Self::Node => "Node.js",
        }
    }

    /// The runtime a step of `language` runs on, other than the built-in one.
    #[must_use]
    pub fn of_language(language: &str) -> Option<Self> {
        match language {
            "python" => Some(Self::Python),
            "javascript" => Some(Self::Node),
            _ => None,
        }
    }

    fn example(self) -> &'static str {
        match self {
            Self::Python => "requests==2.32.3",
            Self::Node => "dayjs@1.11.13",
        }
    }
}

/// One package at one version.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Package {
    /// As the index knows it: for Python lower case with `-` for runs of `-`, `_` and `.`.
    pub name: String,
    /// Python's extras (`requests[socks]`), as written.
    pub extras: Vec<String>,
    pub version: String,
}

impl Package {
    /// As pip or npm is given it: `requests[socks]==2.32.3`, `dayjs@1.11.13`.
    #[must_use]
    pub fn written(&self, kind: Kind) -> String {
        match kind {
            Kind::Python if self.extras.is_empty() => format!("{}=={}", self.name, self.version),
            Kind::Python => format!("{}[{}]=={}", self.name, self.extras.join(","), self.version),
            Kind::Node => format!("{}@{}", self.name, self.version),
        }
    }
}

fn exact(kind: Kind, text: &str) -> String {
    let name: String = text
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@' | '/'))
        .collect();
    let name = name.trim_end_matches('@');
    let example = kind.example();
    if name.is_empty() {
        format!("{text:?}: a package and its exact version, as {example}")
    } else {
        format!("{text:?}: give one exact version, as {example}")
    }
}

/// PEP 503: lower case, each run of `-`, `_` and `.` one `-`.
fn normalized(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut run = false;
    for c in name.chars() {
        if matches!(c, '-' | '_' | '.') {
            if !run {
                out.push('-');
            }
            run = true;
        } else {
            out.push(c.to_ascii_lowercase());
            run = false;
        }
    }
    out
}

fn python_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && bytes.first().is_some_and(u8::is_ascii_alphanumeric)
        && bytes.last().is_some_and(u8::is_ascii_alphanumeric)
}

/// A version as PEP 440 writes one exactly: `2.32.3`, `1!2.0`, `2.0rc1`, `2.9.0.post0`, `1.0+local.1`. No `*`.
fn python_version(version: &str) -> bool {
    version.len() <= 64
        && version.chars().next().is_some_and(|c| c.is_ascii_digit())
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '!' | '+' | '-' | '_'))
        && !version.contains("..")
        && !version.ends_with(['.', '+', '-', '_'])
}

fn python(text: &str) -> Result<Package, String> {
    let wrong = || exact(Kind::Python, text);
    let (left, version) = text.split_once("==").ok_or_else(wrong)?;
    if version.starts_with('=') || !python_version(version) {
        return Err(wrong());
    }
    let (name, extras) = match left.split_once('[') {
        None => (left, Vec::new()),
        Some((name, rest)) => {
            let inside = rest.strip_suffix(']').ok_or_else(wrong)?;
            let extras: Vec<String> = inside.split(',').map(|e| e.trim().to_owned()).collect();
            if extras.iter().any(|e| !python_name(e)) {
                return Err(wrong());
            }
            (name, extras)
        }
    };
    if !python_name(name) {
        return Err(wrong());
    }
    Ok(Package {
        name: normalized(name),
        extras,
        version: version.to_owned(),
    })
}

fn npm_part(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 214
        && !part.starts_with(['.', '_'])
        && part
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '.' | '_' | '~'))
}

fn number(part: &str) -> bool {
    !part.is_empty()
        && part.len() <= 16
        && part.chars().all(|c| c.is_ascii_digit())
        && (part == "0" || !part.starts_with('0'))
}

/// A version as semver writes one exactly: `1.11.13`, `2.0.0-rc.1`, `1.0.0+build.5`. No range, no tag.
fn semver(version: &str) -> bool {
    let (core, rest) = match version.find(['-', '+']) {
        Some(at) => version.split_at(at),
        None => (version, ""),
    };
    let parts: Vec<&str> = core.split('.').collect();
    let suffix_ok = rest.is_empty()
        || (rest.len() > 1
            && rest.len() <= 64
            && rest
                .chars()
                .skip(1)
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')));
    parts.len() == 3 && parts.iter().all(|p| number(p)) && suffix_ok
}

fn node(text: &str) -> Result<Package, String> {
    let wrong = || exact(Kind::Node, text);
    // A scoped name starts with @: the version follows the last @.
    let at = text.rfind('@').filter(|at| *at > 0).ok_or_else(wrong)?;
    let (name, version) = (text.get(..at).unwrap_or(""), text.get(at + 1..).unwrap_or(""));
    let named = match name.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, rest)| npm_part(scope) && npm_part(rest)),
        None => npm_part(name),
    };
    if !named || name.len() > 214 || !semver(version) {
        return Err(wrong());
    }
    Ok(Package {
        name: name.to_owned(),
        extras: Vec::new(),
        version: version.to_owned(),
    })
}

/// One package as a step writes it.
pub fn parse(kind: Kind, text: &str) -> Result<Package, String> {
    let text = text.trim();
    match kind {
        Kind::Python => python(text),
        Kind::Node => node(text),
    }
}

/// A step's packages, each checked, none named twice, sorted.
pub fn check(kind: Kind, texts: &[String]) -> Result<Vec<Package>, String> {
    if texts.len() > MAX_PACKAGES {
        return Err(format!("at most {MAX_PACKAGES} packages"));
    }
    let mut out: Vec<Package> = Vec::with_capacity(texts.len());
    for text in texts {
        let package = parse(kind, text)?;
        if out.iter().any(|p| p.name == package.name) {
            return Err(format!("{} is named twice", package.name));
        }
        out.push(package);
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn python_packages_are_exact_versions_and_nothing_else() {
        let p = parse(Kind::Python, "Python_Dateutil==2.9.0.post0").unwrap();
        assert_eq!(
            (p.name.as_str(), p.version.as_str()),
            ("python-dateutil", "2.9.0.post0")
        );
        assert_eq!(
            parse(Kind::Python, "requests[socks,security]==2.32.3")
                .unwrap()
                .written(Kind::Python),
            "requests[socks,security]==2.32.3"
        );
        for ok in ["a==1", "numpy==2.1.0rc1", "x==1!2.0", "x==1.0+local.1"] {
            assert!(parse(Kind::Python, ok).is_ok(), "{ok}");
        }
        for wrong in [
            "requests",
            "requests>=2",
            "requests~=2.0",
            "requests===2.0",
            "requests==2.*",
            "requests==",
            "--index-url=http://x==1",
            "-e git+https://x==1",
            "requests==2.0; python_version<'3'",
            "requests==2.0 --hash=sha256:00",
            "https://example.com/x.whl==1",
            "../x==1",
            "x[y==1",
            "requests == 2.0",
        ] {
            let said = parse(Kind::Python, wrong).unwrap_err();
            assert!(
                said.contains("exact version") || said.contains("a package"),
                "{wrong}: {said}"
            );
        }
    }

    #[test]
    fn node_packages_are_exact_versions_and_nothing_else() {
        let p = parse(Kind::Node, "@scope/thing@2.0.0-rc.1").unwrap();
        assert_eq!(
            (p.name.as_str(), p.version.as_str()),
            ("@scope/thing", "2.0.0-rc.1")
        );
        assert_eq!(
            parse(Kind::Node, "dayjs@1.11.13").unwrap().written(Kind::Node),
            "dayjs@1.11.13"
        );
        for wrong in [
            "dayjs",
            "dayjs@latest",
            "dayjs@^1.11.0",
            "dayjs@~1.11.0",
            "dayjs@1.x",
            "dayjs@1.11",
            "dayjs@01.1.1",
            "dayjs@>=1.0.0",
            "Dayjs@1.0.0",
            "@scope@1.0.0",
            "git+https://example.com/x.git@1.0.0",
            "file:../x@1.0.0",
            "x@npm:y@1.0.0",
            "--registry=http://x@1.0.0",
            ".hidden@1.0.0",
            "a b@1.0.0",
        ] {
            assert!(parse(Kind::Node, wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_list_names_each_package_once() {
        let named = |l: &[&str]| l.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let said = check(Kind::Python, &named(&["Requests==2.0", "requests==2.1"])).unwrap_err();
        assert!(said.contains("twice"), "{said}");
        let sorted = check(Kind::Node, &named(&["zod@3.23.8", "dayjs@1.11.13"])).unwrap();
        assert_eq!(sorted.first().unwrap().name, "dayjs");
        let many: Vec<String> = (0..=MAX_PACKAGES).map(|i| format!("p{i}@1.0.0")).collect();
        assert!(check(Kind::Node, &many).is_err());
    }
}
