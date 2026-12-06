# Venafi TLS Protect Cloud

TLS certificates in Venafi TLS Protect Cloud - now [CyberArk Certificate Manager, SaaS](https://developer.venafi.com/tlsprotectcloud/reference) -
found, requested, renewed, downloaded and retired from a workflow: "every certificate that runs out in 30 days, to
the team's channel each Monday".

Made by `openduct app from-openapi` from the service's own API description, then finished by hand:
<https://api.venafi.cloud/v3/api-docs/outagedetection-service> (OpenAPI 3.0.1, version v1, fetched 2026-11-28),
which is what the official reference at <https://developer.venafi.com/tlsprotectcloud/reference> shows for
certificates, certificate requests and applications. The description names no licence, so names, labels and
descriptions are our own words.

## Signing in

- **An API key** (`venafi_cloud`): your API key for the service, sent in the `tppl-api-key` header, and your
  region's API host, as the reference lists them: `api.venafi.cloud` (US) or `api.eu.venafi.cloud` (EU). Requests
  go to `https://<host>/outagedetection`.

## Actions

- Certificates: **List certificates** (`list_certificates`, the default), **Search certificates**
  (`search_certificates`: a filter such as `validityEnd` before a date, in an order of your choice), **Look up a
  certificate** (`get_certificate`), **Download a certificate** (`download_certificate`: PEM text, with its chain
  if asked), **Retire certificates** (`retire_certificates`), **Bring back retired certificates**
  (`recover_certificates`), **Delete retired certificates** (`delete_certificates`), **Check certificates where
  they are installed** (`validate_certificates`).
- Requests: **Request a certificate** (`request_certificate`: a new one or a renewal), **List certificate
  requests** (`list_certificate_requests`), **Look up a certificate request** (`get_certificate_request`), **Send
  a certificate request again** (`resubmit_certificate_request`).
- Applications: **List applications** (`list_applications`), **Look up an application** (`get_application`),
  **Look up an application by name** (`get_application_by_name`), **Add an application** (`create_application`),
  **Change an application** (`update_application`), **Remove an application** (`delete_application`), **Look up an
  application's issuing template** (`get_issuing_template`).

## Not done

- Certificates as DER or in a keystore (binary answers), and importing raw certificates.
- The service's other API descriptions: issuing templates and certificate authorities, users and teams, machines
  and machine identities, the activity log, and notifications.
- The less used inputs of an application and a certificate request (IP ranges and ports for discovery, key
  storage, usage metadata).
- A trigger: the service's own notifications go to e-mail, Slack, Teams or a webhook connector set up in its
  pages; Search certificates on a schedule asks instead.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the description's schemas (`tests/`): what each request must send, and an answer that fits;
the download and the search were written by hand from the same description. The description gives the shape of a refusal
(`errors`, each with a `code` and a `message`) but no example of its words: the recorded refusal uses the description's
own text for that answer ("Certificate was not found.").

```sh
openduct app check apps/venafi_cloud
openduct app test apps/venafi_cloud
```
