// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

//! A sign-in to AWS: `aws:` signs each request with AWS Signature Version 4 - an access key, its secret, and a
//! session token when the keys are temporary - for the service and region it names. The secret is never sent. The
//! signing is the S3 storage step's ([`openduct_connect::sigv4`]); this puts a request of an app's in its terms.

use chrono::{DateTime, Utc};
use openduct_connect::sigv4;
use openduct_expr::Value;
use serde::Deserialize;

use crate::apps::MASK;
use crate::run::HttpRequest;
use crate::template::{Format, Template};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AwsFile {
    service: String,
    region: String,
    access_key: String,
    secret: String,
    #[serde(default)]
    session_token: Option<String>,
}

/// How a sign-in to AWS signs: the service's signing name (`ses`, `execute-api`, `s3`), and the region and keys as
/// the credential gives them.
#[derive(Debug)]
pub struct AwsSign {
    service: String,
    region: Template,
    access_key: Template,
    secret: Template,
    session_token: Option<Template>,
}

/// Reads a sign-in's `aws:`; `at` is where it is, for messages.
pub(super) fn read(file: AwsFile, at: &str, format: Format) -> Result<AwsSign, String> {
    let service = file.service.trim().to_owned();
    if service.is_empty()
        || service.len() > 64
        || !service
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
    {
        return Err(format!(
            "{at}.service: the name AWS signs the service by (ses, execute-api, s3), not {:?}",
            file.service
        ));
    }
    let template = |text: &str, part: &str| -> Result<Template, String> {
        let t = Template::read(text, "cel", format).map_err(|e| format!("{at}.{part}: {e}"))?;
        super::reads::template(&t, &format!("{at}.{part}"), super::reads::SIGN_IN)?;
        Ok(t)
    };
    Ok(AwsSign {
        service,
        region: template(&file.region, "region")?,
        access_key: template(&file.access_key, "access_key")?,
        secret: template(&file.secret, "secret")?,
        session_token: file
            .session_token
            .as_deref()
            .map(|t| template(t, "session_token"))
            .transpose()?,
    })
}

impl AwsSign {
    /// Signs `request` as it will be sent, at `now`: its query put in the address as signed, and `x-amz-date`,
    /// `x-amz-security-token` (temporary keys), `x-amz-content-sha256` (S3) and `authorization` added. A test run's
    /// keys, which it did not read, sign nothing: `authorization` is •••.
    pub(super) fn sign(
        &self,
        names: &[(String, Value)],
        request: &mut HttpRequest,
        now: DateTime<Utc>,
    ) -> Result<(), String> {
        let render = |t: &Template| super::engine::render(t, names).map(|v| v.trim().to_owned());
        let (access, secret) = (render(&self.access_key)?, render(&self.secret)?);
        request
            .headers
            .retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
        if access.contains(MASK) || secret.contains(MASK) {
            request
                .headers
                .push(("authorization".to_owned(), MASK.to_owned()));
            return Ok(());
        }
        // A session token is for temporary keys only: an optional field, sent when the credential holds one.
        let token = self
            .session_token
            .as_ref()
            .map(render)
            .transpose()?
            .filter(|t| !t.is_empty() && !t.contains(MASK));
        let region = render(&self.region)?;
        for (part, value) in [("access key", &access), ("secret", &secret), ("region", &region)] {
            if value.is_empty() {
                return Err(format!("its AWS {part} is empty: check the credential"));
            }
        }
        // A file's bytes are read after the request is made: a body AWS signs must be there before.
        if let Some((kind, _)) = &request.body
            && (kind == super::follow_ups::FILE_BODY || kind == super::uploads::MULTIPART_BODY)
        {
            return Err(
                "a request signed for AWS sends no run's file as its body: send its content in the body's JSON"
                    .to_owned(),
            );
        }
        // The query goes in the address as it is signed, so what is sent is what was signed.
        let mut url = reqwest::Url::parse(&request.url)
            .map_err(|e| format!("{:?} is not an address: {e}", request.url))?;
        let mut query: Vec<(String, String)> = url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        query.append(&mut request.query);
        let canonical = sigv4::canonical_query(&query);
        url.set_query((!canonical.is_empty()).then_some(canonical.as_str()));
        let host = match (url.host_str(), url.port()) {
            (Some(h), Some(p)) => format!("{h}:{p}"),
            (Some(h), None) => h.to_owned(),
            (None, _) => return Err(format!("{:?} names no host", request.url)),
        };
        let s3 = self.service == "s3";
        let path = sigv4::canonical_path(url.path(), s3);
        // The headers signed: the request's own, and the body's type as it is sent (one the request gives wins).
        let mut extra = request.headers.clone();
        if let Some((kind, _)) = &request.body
            && !extra.iter().any(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        {
            extra.push(("content-type".to_owned(), kind.clone()));
        }
        let payload = sigv4::sha256_hex(request.body.as_ref().map_or(&[][..], |(_, b)| b.as_slice()));
        let signed = sigv4::sign(
            &sigv4::Request {
                method: &request.method,
                host: &host,
                path: &path,
                query: &query,
                region: &region,
                service: &self.service,
            },
            &extra,
            &payload,
            &sigv4::Keys {
                access: &access,
                secret: &secret,
                token: token.as_deref(),
            },
            now,
            s3,
        );
        request.url = url.to_string();
        request
            .headers
            .extend(signed.into_iter().map(|(k, v)| (k.to_ascii_lowercase(), v)));
        Ok(())
    }
}
