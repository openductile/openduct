# HMRC Making Tax Digital

HMRC's Making Tax Digital for VAT, **in HMRC's sandbox only**: a test business's VAT obligations, a submitted
return, liabilities and payments, read. It does not reach HMRC's production service and does not submit a return;
[Not done](#not-done) says why and what it would take.

## Source

Written by hand from HMRC's Developer Hub, read on 2026-12-19:

- VAT (MTD) API 1.0, <https://developer.service.hmrc.gov.uk/api-documentation/docs/api/service/vat-api/1.0>, and
  the API description it links (`.../vat-api/1.0/oas/resolved`): Retrieve VAT obligations, View VAT Return, Retrieve
  VAT liabilities, Retrieve VAT payments, and their errors.
- Authorisation, user-restricted endpoints
  (<https://developer.service.hmrc.gov.uk/api-documentation/docs/authorisation/user-restricted-endpoints>).
- The Reference guide (the `Accept` header, rate limiting).
- Send fraud prevention data, version 3.3 (<https://developer.service.hmrc.gov.uk/guides/fraud-prevention/>), with
  its pages What you need to send (connection methods), Batch process direct, Web application via server, Other
  direct, Other via server and Getting it right.

Labels and descriptions are our own words.

## Signing in

**Sign in at HMRC's sandbox** (`hmrc_mtd_sandbox`). Whoever adds the credential adds a sandbox application on
HMRC's Developer Hub, subscribes it to VAT (MTD), gives it
the callback address the credential's form shows as a redirect URI, and types its client id and secret into the
credential. **Connect** then goes to HMRC's sandbox sign-in page: sign in as a test user (an organisation made with HMRC's
Create Test User API or its page, enrolled for MTD VAT) and grant `read:vat`. A token lasts 4 hours and
is renewed with a single-use refresh token; after 18 months HMRC asks the person to sign in again.

Each action takes the test business's VAT registration number (`vrn`).

## Actions

- **List VAT obligations** (`list_obligations`, the default): between `from` and `to`, or only the open ones
  (`status` `O`, which needs no dates). Each has the `periodKey` a return is read by.
- **Get a VAT return** (`get_return`): the nine boxes of a return already submitted.
- **List VAT liabilities** (`list_liabilities`) and **List VAT payments** (`list_payments`): between two dates,
  from 2017-12-01 at the earliest to today at the latest.

Each takes `test_scenario`, the `Gov-Test-Scenario` the sandbox plays (the API page's test data lists them, such
as `QUARTERLY_NONE_MET`).

## Not done

**HMRC's production service, and submitting a VAT return.** HMRC's page for this API says: "You are required by
law to submit header data for this API. This includes all associated APIs and endpoints." That is the
fraud-prevention data, and it covers reading as well as submitting. The headers describe the **originating
device** - the one that starts the request - and they differ by how the software connects:

- For a request no person starts (a schedule), *batch process direct*: `Gov-Client-Connection-Method`,
  `Gov-Client-Device-ID` (an id made once and kept on the device), `Gov-Client-Local-IPs` (every local address of
  the device, "collected immediately before each request") with `Gov-Client-Local-IPs-Timestamp`,
  `Gov-Client-MAC-Addresses`, `Gov-Client-Timezone`, `Gov-Client-User-Agent` (operating system family and version,
  device manufacturer and model), `Gov-Client-User-IDs` (the operating system's user and the application's),
  `Gov-Vendor-License-IDs`, `Gov-Vendor-Product-Name` and `Gov-Vendor-Version`.
- For a request a person starts in the studio, *web application via server*: the person's browser's
  `Gov-Client-Browser-JS-User-Agent`, `Gov-Client-Screens`, `Gov-Client-Window-Size`, `Gov-Client-Timezone`,
  `Gov-Client-Device-ID`, the public address and port the browser came from (`Gov-Client-Public-IP`, `-Port`,
  `-Timestamp`), `Gov-Client-Multi-Factor`, `Gov-Client-User-IDs`, and the server's `Gov-Vendor-Public-IP`,
  `Gov-Vendor-Forwarded`, `Gov-Vendor-License-IDs`, `Gov-Vendor-Product-Name` and `Gov-Vendor-Version`. HMRC adds
  that when a person's action is kept on a server and sent later, the originating device is still the person's.

HMRC requires every header of the connection method, forbids a placeholder value, tests the values for being
real, and may fine and block a software provider that sends wrong or missing data.

An app's definition is text that reads a step's inputs and a credential's fields. It reads nothing of the machine
it runs on (its addresses at that moment, its MAC addresses, operating system, hardware, signed-in user, the
engine's version) and nothing of the browser of the person who started the run. Typed into a credential, such
values would be claims, not what was collected. So the headers cannot be given truthfully from an app, and this
app does not pretend to.

What it would take is in the engine, not here:

1. A sign-in kind of the engine's own for HMRC (as it has one for AWS's signature) that, as each request is sent,
   collects the sending node's local addresses with their time, MAC addresses, time zone, operating system and
   device details and operating-system user, keeps a device id on the node, and writes the product's name and
   the engine's version - for scheduled runs.
2. For a run a person starts, the studio's page collecting the browser's values and the server noting the public
   address and port the browser came from, carried with the run to the request - and a decision on which
   connection method a run that waits (an approval, a retry) falls under.
3. The product registered with HMRC as a production application, its headers checked with HMRC's Test Fraud
   Prevention Headers API and under **Fraud prevention** on the Developer Hub before any real business uses it.

Also not done: VAT penalties, a penalty's financial details, and VAT customer information.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/` - each action with the API description's own example
answers, the open obligations with a sandbox scenario, a period key with `#` in it, a refusal in HMRC's words, and
a request without dates refused before it is sent. The sign-in at the sandbox has not been gone through.

```sh
openduct app check apps/hmrc_making_tax_digital --bar 80
openduct app test apps/hmrc_making_tax_digital
```
