# Apps

An app is how OpenDuct talks to a service - Stripe, Slack, QuickBooks - from a workflow. Each app is a folder in
[`apps/`](../apps) holding a definition file, a README, and recorded tests. The definition is data, not code: one
engine runs every app. So anyone can add one, and an app can do nothing but what its file says: it reaches only its
own hosts, gets secrets only from a credential, and reads nothing on the server.

A workflow step names the app, the action and the credential, then the action's inputs:

```yaml
steps:
  - name: welcome
    slack: { credential: team-slack, channel: "#sales", text: 'New customer {{ value.email }}' }
  - name: customer
    stripe: { action: create_customer, credential: shop-stripe, email: '{{ value.email }}' }
```

A step's result is what the action gives; a list action gives every record of every page, up to its most.

An app can be written by hand (below), or made from the vendor's API description or MCP server
([Making an app from an API description](#making-an-app-from-an-api-description)) and then finished by hand. A
workspace can add apps of its own in the studio ([Custom apps](#custom-apps)).

## Build an app, step by step

[The tutorial](tutorials/build-an-app.md) builds a real one, ntfy, step by step.

1. **Start it.** `openduct app new my_crm` makes `apps/my_crm/` with a definition, a README and a recorded test that
   already pass.
2. **Describe the service** in `apps/my_crm/app.yaml`: its hosts and base address, how it signs in, and one action
   at a time. The service's API reference says what each needs.
3. **Check it** as you go: `openduct app check apps/my_crm` - every name, host, template and expression, each mistake
   with where it is.
4. **Try an action for real**, with a credential of your own in a file only you may read:

   ```sh
   printf 'api_key=...\n' > my-key.env && chmod 600 my-key.env
   openduct app try apps/my_crm list_contacts --credential-file my-key.env            # shows the request
   openduct app try apps/my_crm list_contacts --credential-file my-key.env --send     # sends it
   ```

   `--send` runs the action as a workflow step runs it: a token fetched or renewed as its sign-in needs, every page
   of a list. For a sign-in at the vendor, give the credential file a refresh token and the client of your app at the
   vendor (`client_id=`, `client_secret=`); a token the vendor renews is written back into the credential file, since
   vendors that give a new refresh token each time take the old one no more. (`--registration-file reg.env` still
   reads a client kept apart, for a credential connected before its client was its own.)

5. **Record it.** For each action, a file in `tests/` says what it sends and what the service answered (take the
   answer from `try --send` or the API reference, with any real data changed). `openduct app test apps/my_crm` runs
   them with no account and no network - what CI runs on every pull request.
6. **Use it.** `openduct start --apps-dir apps` adds your apps to the studio. To share it, open a pull request with
   the folder; it is reviewed against the checklist below.

## The definition

```yaml
format: 2
app: shop                        # the id: lowercase letters, digits, '_' (a step is named after it)
name: Shop                       # as people know it: what messages say
category: commerce
description: Customers and orders.
docs: https://shop.example/docs/api
hosts: [api.shop.example]        # the only hosts its addresses may name ("*.shop.example" for any subdomain)
base_url: https://api.shop.example/v1
base_url_field: base_url         # optional: a credential field that, given, replaces base_url (a self-hosted copy)
sign_in:
  - id: shop                     # a credential kind: unique among all apps
    label: An API key
    fields:
      - { name: api_key, label: The API key, secret: true }
      - { name: base_url, label: Another address, optional: true }
    headers: { Authorization: 'Bearer {{ credential.api_key }}' }
default_action: create_customer  # optional: for a step that names no action
check: list_orders               # optional: what Check asks, beside a credential (see below)
error: value.error.message        # what a refusal says (an expression over the answer)
idempotency_key:                 # optional: the service honours the key a write carries (see below)
  header: Idempotency-Key
  docs: https://shop.example/docs/api/idempotency
actions:
  create_customer:
    label: Create a customer
    write: true                  # it changes something: a preview shows it and does not send it
    method: POST                 # or GET, PUT, PATCH, DELETE, or another the service takes (WebDAV's PROPFIND, MKCOL)
    path: /customers
    body: form                   # json (the default), form, multipart, raw or none
    inputs:
      - { name: email, label: Email, required: true }
      - { name: name, label: Name }
    send: { email: '{{ input.email }}', name: '{{ input.name }}' }
    result: value                # the step's result (by default the whole answer)
  list_orders:
    label: List orders
    method: GET
    path: /orders
    query: { limit: "100", status: '{{ input.status }}' }
    inputs:
      - { name: status, label: Only orders of this status }
    items: value.data            # a list action: the records of one page
    next: "value.has_more ? {'starting_after': value.data[size(value.data) - 1].id} : null"
    max_pages: 10
    output: { id: text, total: number, paid: boolean }   # what each record holds (optional)
```

- **An input** is `{name, label}`, and may say `required: true`, a `description` (a longer help) and its `kind`:
  `text` (the default), `number`, `boolean`, `list` or `record`.
- <a id="recipient-inputs"></a>**An input that names a person reached** says whom: `recipient: phone`, `email`,
  `chat` (a chat, a channel, a room, a user's key, an audience's id) or `attendees` (a calendar event's guests).
  An input that has the service tell the people named (a calendar's invitations) says `notifies: true`. Both are
  for the send guard of a development or test workspace: it reads the recipients before anything is sent and holds
  the send if one is not on the workspace's test list. It takes attendees who are not on the list off the event, and
  turns a `notifies` input off ([testing safely](studio/testing-safely.md)). Lists, texts separated by commas and
  records (by their `email`, `phone`, `id`...) are all read:

  ```yaml
  inputs:
    - { name: to, label: The number it goes to, required: true, recipient: phone }
    - { name: cc, label: Copies to, kind: list, recipient: email }
    - { name: attendees, label: Who is asked, kind: list, recipient: attendees }
    - { name: tell_guests, label: Send them an invitation, kind: boolean, notifies: true }
  ```

  The send guard holds a write action of a messaging, e-mail, chat, communication or notifications app that marks
  no recipient, and any action whose marked recipients are left empty (the service then sends to whom it knows),
  because it cannot tell whom that action reaches. `openduct app check` fails such an app when an
  input of a write action looks like a recipient (`to`, `cc`, `bcc`, `chat_id`, `phone`, `recipient`...) and none is
  marked. In other apps it says so in its to-do list, for an action named `send...`.
- <a id="one-line-inputs"></a>**An input its service reads as one line** says what becomes of a line break in it. It is
  settled before the request is made, whoever gave the value - a form, an e-mail, an agent:

  | Setting | A line break in it | For |
  |---|---|---|
  | `one_line: true` | The step is refused, and nothing is sent | What names something: an address, a message's id |
  | `one_line: joined` | It becomes one space; one at the start or the end is left out | Words a person wrote: a subject |

  A header that mail folds over several lines, each after the first beginning with a space, is one line, and is read
  as one. Mark each input your action writes into a line of its own making, such as a header of a message:
  `"Subject: " & input.subject & Char(13) & Char(10)`. The message's text, after the empty line, is not meant: line
  breaks belong there.
- **A list action** follows `max_pages` pages (10 unless it says, 1 to 100).

- **A field is text, with formulas between `{{` and `}}`**, as everywhere in OpenDuct (`/orders/{{ input.id }}`); the
  file says `format: 2` at its top. In a formula, `input` is the step's inputs, `credential` the credential's fields,
  `page` what `next` gave. `result`, `items`, `next` and `error` read the answer as `value` (and `status`, `input`, and
  `page`: what was asked for the page just read, null for the first - for a service that says nothing of a next page,
  such as WooCommerce's `size(value) < 100 ? null : {'page': (page == null ? 1 : int(page.page)) + 1}`). With `input` a
  result can say what the service does not: a deletion answered with nothing gives `result: "{'id': input.id, 'deleted':
  status == 204}"`. A field that is one `{{ }}` alone gives its value as it is: a number stays a number. (`result`,
  `items`, `next` and `error` are [expressions](expressions.md), written without braces.)
- **A name that means nothing where it is written is refused** when the definition is read (`openduct app check`
  says where): a request's own text - `path`, `query`, `headers`, `send` - reads `input`, `credential` and `page`
  and nothing else; a sign-in's reads `credential`; what reads an answer never reads `credential`.
- **A field left empty** - an optional input not given - is left out of a JSON body and of the query.
- **Lists and records in the query.** A `query` entry that is one `{{ }}` giving a list is sent once for each value -
  `ids: "{{ input.ids }}"` is `ids=1&ids=2` - and under a name written with brackets, as in a form, with them:
  `"ids[]": "{{ input.ids }}"` is `ids[]=1&ids[]=2`. One giving a record is sent field by field, each field's name in
  brackets after the entry's, so a parameter's name can come from an input: Strapi's
  `filters: "{{ {input.field: {'$eq': input.value} } }}"` is `filters[status][$eq]=open` (a space between the
  record's closing brackets: `}}` ends the template). Names and values are encoded as the address is made. Null, an empty list and an empty record send nothing; a list in a list, and a
  record more than 4 deep, fail the step. A service that takes JSON text in a parameter says so:
  `"{{ json.encode(input.filter) }}"`.
- **An input not given is not there at all**, and an expression that reads it is null as a whole: a default is
  `has(input.status) && input.status != null ? input.status : 'draft'`, not `input.status == null ? ...`.
- **A credential field not given is null too** - an optional one left out or left blank, secret or not - so a
  sign-in sends what goes with an optional key only when there is one: `Authorization: '{{ If(IsBlank(credential.key),
  Blank(), "Bearer " & credential.key) }}'`, and a header that works out empty is not sent. A test run, which reads no
  secret, shows a key that is set as `•••` and leaves out one that is not, as the real run does.
- **A packed answer** - gzip, deflate or br, which every request asks for - is read unpacked, at most 10 MiB; one
  packed another way fails the step. An action or a sign-in that names an `Accept-Encoding` of its own reads the
  answer as it came.
- **What it gives.** `output` names the fields of the step's result - of each record, for a list - with their kinds
  (text, number, boolean, list or record), at most 60. It changes nothing a run does; it is what the quality report
  counts, and what the builder can offer later steps.
- **A file.** `response: file` keeps the answer as a file of the run - named as the answer or its address names it,
  of the type it says - passed by reference to the steps after it, as an HTTP step's is (Telegram's voice notes,
  `download_file`; see [files between steps](studio/files.md)). Not with `items` or `then`. A recording of such an
  action gives the file's `{name, type, size}` as its result, its recorded body the file's bytes; in a test run, the
  action's example is a small stand-in file of that name and type.
- **An answer in XML** - its content type `application/xml` or `text/xml`, or any answer of an action that says
  `response: xml` (one whose type is XML underneath, `image/svg+xml`, is read so only then) - is read into records,
  and `result`, `items`, `error` and `output` read it as they read JSON. `value` is a record of one field, the root
  element by its name. An element that holds only text is that text, and null when it holds none; one with
  attributes or elements in it is a record of them by their names (a namespace's prefix left out: `<x:name>` is
  `name`), and its own text, if any, is its field `text`. An element repeated is a list of them, in order; one alone
  is itself, which `items` takes as a list of one. An attribute with the name of an element in the same element is
  `@name`, and text where `text` is taken `#text`. Every value is text, as in XML: `int(value.response.count)` for a
  number. So `<response><meetings><meeting id="m1"><name>Weekly</name></meeting>...</meetings></response>` gives
  `items: value.response.meetings.meeting`, each `{id: m1, name: Weekly}`. `response: text` keeps an XML answer as
  its text. An answer that says it is XML and is not stays text; one of an action that says `response: xml` fails
  the step, unless the app refused it (a status of 400 or more).
- **Too many requests.** A request the app answers 429 is sent again after the wait it gives (`Retry-After`), else
  after 5, 15 and 40 seconds - three times at most, a minute at most each. A recording shows the same request again
  after its 429 answer.
- **Waiting.** A request may take 30 seconds. An action of a service that answers only when its work is done says
  how long it may wait, in seconds, up to 300: `timeout: 300` (Apify's run-and-wait).
- **No sign-in.** An app whose API is open to all (Hacker News) leaves `sign_in` out: a step of it names no
  credential, and its requests carry nothing of one. It still has a credential kind of the app's own name, which
  holds nothing, for a trigger to name.
- **Sign-ins.** Fields go on requests as `headers`, `query`, or `basic: {username, password}` (the password
  left out when a vendor takes none); or in each request's body, JSON or a form, for a service that takes its key
  there - `body: { auth_token: "{{ credential.auth_token }}" }` (Vero) - beside what the action sends, and not on a
  request that has no body. `sign: {over: query, key: "{{ credential.api_key }}", header: api-auth-signature}`
  signs each request: the HMAC-SHA256 of its query exactly as it is sent (nothing, when it has none), with the key
  as its text, in that header as Base64 (`encoding: hex` otherwise) - Unleashed's. The key itself is not sent. A webhook app's
  credential is its address: `url_field: url`. OAuth 2.0: `oauth2: {authorize, token, scopes}` - each credential
  holds the client of its own app at the vendor (see the app's README).
- **Pages.** `next` gives the next page's query parameters (a record, taking the place of the action's own of the
  same name), or its whole address (text; it must be on the app's hosts), or null when there are no more. Besides
  `value`, `status` and `page`, it may read the answer's `headers` (names in lowercase) and `links`, its Link header's
  addresses by rel: Shopify's `next: links.next`. It reads the step's `input` too, for a list that stops at what the
  step asked for: `has(input.limit) && input.limit != null && size(value.items) >= input.limit ? null : ...`.
- **An action on another host.** An app whose API is on more than one host - uploads on one, search on another -
  lists them all in `hosts`, and an action there says `base_url: https://upload.example.com/v3`: its `path` follows
  that address, in place of the app's own and of one the credential gives. It must be https and one of `hosts`, and
  is signed in as any other request of the app's.
- **What differs by sign-in** - Slack's bot token posts to its API, its webhook to the webhook's address - goes in
  `by: {<sign-in id>: {path, url, send, headers, result, error, refuse}}`.
- **Addresses from a credential.** `base_url` may name the credential's fields - Shopify's
  `https://{{ credential.shop }}.myshopify.com/admin/api/2026-10`, Zendesk's `https://{{ credential.subdomain }}.zendesk.com/api/v2`
  - and the address is still checked against `hosts` (`*.myshopify.com`) as each request is made. A sign-in may have
  a `base_url` of its own (PayPal's sandbox). A self-hosted service (WooCommerce) has none of its own:
  `base_url_field` names the field the whole address is in.
- **Any method the service takes**, in capitals: besides GET, POST, PUT, PATCH and DELETE, WebDAV's `PROPFIND` (a
  folder's files, with `headers: { Depth: "1" }`), `MKCOL` (a new folder), `MOVE` and `COPY` (where to in a
  `Destination` header) - Nextcloud's and ownCloud's files. CONNECT and TRACE are refused. Only POST, PUT and PATCH
  send the step's inputs as the body when there is no `send`; any method sends what `send` writes.
- **Empty fields, at any depth**, are left out of a JSON body, as is a record left empty by that. A record `send` writes
  empty on purpose is sent as it is, for a service that asks for one (`send: { query: {} }`). A field the service
  requires even when it comes empty - Dify's chat `inputs` - is named in `keep_empty: [inputs]` (one inside another as
  `options.inputs`): not given, null or an empty record, it is sent as `{}`, and given, as it is. An empty list is sent
  as it is. `{{ uuid() }}` is a new identifier each time, for a request the service must tell from every other (an
  idempotency key). An input the action needs that comes empty when it runs - a value the event did not have - fails the
  step with its name, rather than sending an address such as `/forms//responses`.
- **A next page given as a whole address** (Calendly, Twilio, Microsoft Graph, Zendesk) is asked as it is: the action's
  query is not added again. One given as a path - `next: value.next` giving `/v2/orders?cursor=b` - is asked of the
  server the list was asked of (the app's, or the credential's own). `page_in: body` puts a next page's values in the
  body instead, JSON (Notion) or a form, each in the place of the body's own of that name: a cursor the body keeps
  inside a record is given with that record whole (`{'paging': {'size': 100, 'cursor': value.cursor}}`).
- **Refusals.** An answer of 400 or more fails the step with the app's name, the status, and what `error` says (or the
  answer's own `error.message`, `message` or `description`). An answer below 400 for which `error` gives text fails
  the step too (Slack answers 200 with `ok: false`).
- **A refusal that means none found.** Some services refuse a search that matches nothing (openFDA answers 404, "No
  matches found!"). A list action says which refusal that is, and such an answer is then an empty list - no records, no
  next page - not a failed step: `none_found: { status: 404, when: "value.error.message == 'No matches found!'" }`.
  `status` is one status or a list of them, each 400 to 599 and never 401, 403 or 429. `when` is optional: an expression
  over the answer, as `error` is, and the answer is none found only when it is true - so a wrong address or a wrong
  search word, which answer the same status in other words, still fail the step. Without `when`, every answer of that
  status is none found. Only for an action with `items`; a poll that lists with it gets no items.
- **Refused before it is sent.** `refuse:` is an expression over the step's `input` alone, giving the words the step
  fails with before anything is sent, or null - so a file larger than the service takes is not sent only to be
  refused: `refuse: "input.file.size > 1048576 ? 'the file is more than 1 MB, the most the free plan takes' : null"`.
  One under `by:` takes the place of the action's for a credential of that sign-in (a plan that takes larger files).
  It never reads the credential, whose secrets its words would show. A recording of a refusal of its has no
  exchanges: `exchanges: []`, with `error:`.
- **A header of the request's own** takes the place of the sign-in's of the same name, and is sent once; one under
  `by:` takes the place of the action's. So a request can be signed with something other than the credential's own
  key - SeaTable's API token is traded for a base's token, which signs the request in `then:`:
  `headers: { Authorization: "Token {{ input.previous.access_token }}" }`. It still goes only to the app's hosts.
- **Several requests.** `then:` lists up to three requests made after the action's own, in order, each written as an
  action is (`method`, `path` or a whole `url`, `query`, `body`, `send`, `headers`, `result`, `error`); each reads the
  step's inputs and `input.previous` (what the request before gave) and `input.answers` (what each gave, the action's
  own first). A whole `url` is checked against the app's hosts. The last one's result is the step's. Slack's upload:
  an upload address asked for, the bytes sent to it, the upload finished.
- **Rows by column names.** A service that keeps a row as a list of cells in its columns' order (a sheet, a
  workbook's table) can take a record of column names instead: `header_row:` names the request that reads the rows,
  the header row first (`read:`, written as an action is; its `result` is the rows, each a list of cells), and the
  input holding the record (`record:`, `row` by default). The record is put in the header's order - a name matches
  its column exactly, else ignoring case and the spaces around it; a name the header does not have is refused,
  naming it and the columns there are - and the request after the read sees `input.header`: `columns`, `cells` (a
  column the record does not name is null) and `made` (the header was empty, so it is made of the record's names, in
  its order). With `key:` (the input naming a column) it also has `row_number`, the first row whose cell there is
  the record's value, ignoring case and spaces (the header is row 1; null for none), and `matches`; `found:` is the
  request sent in its place when a row has the key - update the row, else add it. Google Sheets' `add_row_by_name`
  and `update_or_add_row`. A recording's first exchange is the read.
- **Waiting on a job.** A service that starts work and says later that it is done (a render, an export, a transcription)
  is asked until it is: a request under `then:` with `until:` - an expression over that request's result - is made again
  every `every` seconds (1 to 60; 5 by default), at most `tries` times (30 by default; ten minutes in all at most),
  until `until` is true. Its result is then the step's, or what the next request reads. A job that is not done in time
  fails the step; one the service says has failed does too, in the service's words, when `error` says so:

  ```yaml
  render:
    label: Render a video
    write: true
    method: POST
    path: /renders
    then:
      - method: GET
        path: "/renders/{{ input.previous.id }}"
        until: "value.status in ['done', 'failed']"
        every: 5
        tries: 60
        error: "value.status == 'failed' ? value.reason : null"
  ```

  A recording has one exchange for each time it is asked. A test run asks nothing.
- **A body as it is.** `body: raw` sends `send` as it is: text's bytes, or a run's file (an input of kind `record`
  holding a file an earlier step gave), its bytes read where the run keeps them. A test run sends none.
- **A form with a file.** `body: multipart` sends `send`'s fields as the parts of a `multipart/form-data` form: a run's
  file as a file part, with its name and type; anything else as text (a list as one part for each item, a field left
  empty not at all) - `send: { purpose: assistants, file: "{{ input.file }}" }`, with `file` an input of kind `record`.
  At most 100 parts, and the run's limits on its files hold (10 MB a file). A test run writes the parts with no bytes.

- **What Check asks.** Beside a credential - on the Credentials page and in a step's window - *Check* asks the app
  for something, through a preview (nothing is ever written), and says whether the credential works: `check:` names
  the action it asks, one that reads and needs nothing given, and the lighter the better (Gmail's lists its labels,
  never an email). Without `check:`, the first such action is asked; an app with none is checked only by signing
  in. What the answer holds is never shown or kept: only whether it came, and the service's words when it did not.

## Signing in with OAuth 2.0

Some services let a person sign in at the service itself rather than hand over a key (Google, Microsoft 365,
QuickBooks, Xero). The sign-in goes through the person's own app at the vendor, and the credential holds its client,
as any other credential holds its key - nothing of it is the installation's:

1. **Your app at the vendor.** In the vendor's developer pages, whoever adds the credential makes an app (an "OAuth
   client") and gives it, as its redirect address, the one the credential's form shows -
   `<--studio-url>/oauth/callback`, such as `https://flows.example.com/oauth/callback`, with a Copy button. The vendor
   gives a client id and a client secret. Each app's README says where in the vendor's pages this is, and which
   permissions (scopes) to allow.
2. **The credential connects**: under Credentials, add one of the app's kind, type in the **Client ID** and **Client
   secret**, and **Connect**. They are kept as the credential, sealed (the secret is never shown again), and the
   person is sent to the vendor's sign-in page; back from it, the tokens are kept beside them. Each credential has its
   client: two credentials may use the same one, or each its own.
3. **Tokens are refreshed** with the credential's client as they run out, and once more if the vendor stops taking
   one; the new token is kept.

A credential connected before its client was its own goes on through the installation's earlier registration with
the vendor; changing it asks for a client of its own.

**More access later.** An app may have more than one way in, each asking for other permissions (Gmail's `gmail`, which
reads and sends, and `gmail_sorting`, which sorts mail too). A connection moves from one to another in place: changing
it in Credentials lists them under **Access**, and **Connect again** signs in at the vendor once more with the client it
has (`POST /api/oauth/start` with `"update": true`). Back from the vendor, it is the same credential, under the same
name, of the other way in; until then it stays as it was. A refresh cannot add access: the vendor asks the person again.

**The callback address** comes from the studio's settings, never from a request: `--studio-url` (`OPENDUCT_STUDIO_URL`)
followed by `/oauth/callback`. Without it, it is `http://localhost:<port>/oauth/callback` - for a studio on this machine
alone, listening on `127.0.0.1` or every address (`https://` when the studio serves HTTPS itself) - and a studio reached
any other way (another address, a proxy with `--studio-secure-cookies`) shows no address in the credential's form and
refuses **Connect** until `--studio-url` is set. A request that names another host - a forged `Host` or
`X-Forwarded-Host` - changes nothing, so no one can have a vendor send a person's code to an address of their choosing.

**The state** that goes to the vendor and back is `o1.<installation>.<expires>.<sealed>.<signature>`: it names the
installation (`--installation-id`, a host name's first label; sixteen hex digits from the installation's key when
not given), lasts ten minutes, seals who started it with the PKCE verifier (unreadable on the way), and is signed
with a key of the installation's own (HMAC-SHA256). The callback takes a state once, from the person who started
it; one changed on the way, started at another installation, too late, or used before is refused, saying which.
Installations that give vendors one shared callback address are told apart by it: a state taken to the wrong one is
refused. (Each node of a cluster remembers the states it took; the vendor takes a code only once in any case.)

In the definition:

```yaml
sign_in:
  - id: google_sheets
    label: Sign in with Google
    oauth2:
      authorize: https://accounts.google.com/o/oauth2/v2/auth
      token: https://oauth2.googleapis.com/token
      scopes: [https://www.googleapis.com/auth/spreadsheets]
      extra: { access_type: offline, prompt: consent }   # what else the sign-in address takes
    headers: { Authorization: 'Bearer {{ credential.access_token }}' }
```

**What a vendor wants beside the client.** Some vendors give an app a second value that every call must carry (Google
Ads' developer token, eBay's RuName). `oauth2: {registration: [{name: developer_token, label: The developer token,
secret: true}]}` asks for it in the credential's form, beside the Client ID and secret, and keeps it sealed with them;
the sign-in's text reads it as any field of the credential: `headers: { developer-token: "{{ credential.developer_token
}}" }`. (A credential connected before reads it from the installation's earlier registration.)

**A redirect_uri that is not an address.** eBay registers the callback address under a name of its own, the RuName,
and is sent that name as `redirect_uri` - in the sign-in address and in the code's exchange - in place of the
address. `redirect_uri: "{{ credential.runame }}"`, with `registration: [{name: runame, label: The RuName}]`, sends
it: the admin gives eBay the callback address shown under Settings as the RuName's "auth accepted URL", and enters
the RuName beside the client id and secret. It reads the credential's fields alone; one that comes empty stops the
sign-in before the person is sent anywhere.

A sign-in where a person signs in has no `fields` (but see a service at an address of the customer's own, below): its
token is OpenDuct's to keep (`access_token`, `refresh_token`, `expires_at`). PKCE guards the code, and the state is
sealed so only the studio that started a sign-in can finish it.

Some vendors say more on the way back: `callback_fields: {realm_id: realmId}` keeps QuickBooks' company id from the
callback; `after_connect: {url, keep: {tenant_id: "value[0].tenantId"}}` asks once connected and keeps what it says
(Xero's organisation); and `keep: {api_domain: value.api_domain}` keeps fields of the token answer itself, on
connecting and on every renewal - the address an account's requests go to (Pipedrive's `api_domain`, Salesforce's
`instance_url`). All are kept in the credential beside the token, and read as its fields: a `base_url` may begin
with one - `"{{ credential.api_domain }}/api/v2"` - and each request's address is then checked whole, to be https
and one of the app's `hosts`, so an answer cannot send the token anywhere else.

**Client credentials** (PayPal and the like): the workspace's own client id and secret are traded for a token
whenever one is needed - no sign-in page:

```yaml
    fields:
      - { name: client_id, label: Client ID }
      - { name: client_secret, label: Secret, secret: true }
    oauth2: { grant: client_credentials, token: "https://api-m.paypal.com/v1/oauth2/token", client_auth: basic }
    headers: { Authorization: 'Bearer {{ credential.access_token }}' }
```

`client_auth: basic` sends the client id and secret as HTTP basic; by default they go in the form. `token_body: json`
sends the token request's names and values as JSON, for a vendor whose token address takes nothing else (Raindrop.io);
`client_id_name: client_key` gives the client's id under the vendor's own name, in the sign-in address and in the form,
for a vendor that takes no other (TikTok's); a grant of a vendor's own that asks with other names (Zoom's
`account_credentials`) is written as a [`login:`](#a-token-for-a-name-and-a-password). A store's own token address may
name the credential's fields - Shopify's `https://{{ credential.shop }}.myshopify.com/admin/oauth/access_token` - and is
then checked against the app's `hosts` before anything is sent, so a field cannot send the secret elsewhere.

**A service at an address of the customer's own** - an instance (ServiceNow, BambooHR), a server of one's own
(Nextcloud, Zammad, HaloPSA) - has its sign-in page and its token address there, and its client is registered there
too. Such a sign-in has fields, and its addresses name them:

```yaml
    fields:
      - { name: instance, label: "The instance's name: acme for acme.service-now.com" }
      - { name: client_id, label: The client ID }
      - { name: client_secret, label: The client secret, secret: true }
    oauth2:
      authorize: "https://{{ credential.instance }}.service-now.com/oauth_auth.do"
      token: "https://{{ credential.instance }}.service-now.com/oauth_token.do"
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
```

The person types the fields in, then **Connect**: they are kept as the credential, sealed, and the tokens join them
on the way back. The client is always the credential's: a sign-in that declares no `client_id` and `client_secret`
fields gets the two, asked first. A self-hosted service names its whole address - `authorize: "{{ credential.url }}/oauth/authorize"`
with `base_url_field: url`. Each address is filled in as it is used, and must then be https and either one of the
app's `hosts` or the address the credential itself gives; any other is refused before the person, or the client's
secret, is sent to it. The request for a token goes through the same guard as a workflow's own requests, so an
address on the studio's own network is refused unless the operator allows it.

## A token for a name and a password

A service that gives a token for what the credential holds - a user name and a password (Taiga, FileMaker's Data
API), an account's id with a client's id and secret (Zoom's server-to-server apps) - is signed in to with `login:`.
The token is kept in the credential as an OAuth token is (`access_token`, `expires_at`), asked for when there is
none, again as it runs out, and once more when the service no longer takes it (a `401`):

```yaml
sign_in:
  - id: taiga
    label: A user name and password
    fields:
      - { name: username, label: The user name }
      - { name: password, label: The password, secret: true }
    login:
      url: https://api.taiga.io/api/v1/auth      # where the token is asked for (POST unless method: says)
      send: { type: normal, username: "{{ credential.username }}", password: "{{ credential.password }}" }
      # body: json (the default), form or none; query:, headers: and basic: {username, password} as a request has
      token: value.auth_token                    # where the answer has the token
      # expires_in: value.expires_in             # how long it lasts, in seconds, when the answer says
      lasts: 12h                                 # how long otherwise: 1m to 30d, an hour by default
      # keep: { user_id: "string(value.id)" }    # what else of the answer the credential keeps
    headers: { Authorization: "Bearer {{ credential.access_token }}" }
```

- `url` is https, and one of the app's `hosts`. It may name the credential's fields - a server of one's own,
  `"{{ credential.url }}/fmi/data/vLatest/databases/{{ credential.database }}/sessions"` with `base_url_field: url` -
  and is then checked as it is filled in, as an OAuth token address is: https, and one of the app's hosts or the
  address the credential itself gives. The password goes nowhere else, and through the same guard against the
  studio's own network as any request.
- With no `send`, a JSON body is an empty record (`{}`), which FileMaker's sign-in asks for.
- `token`, `expires_in` and `keep` read the answer (`value`, `status`, `headers`), never the credential. A refusal
  says the service's own words (its `message`, `error_description` or the like), never what was sent.
- A test run asks for no token.

## A token the app signs itself

Some services take no key on a request, but a short-lived token signed with it (a JWT). `jwt:` in a sign-in makes one as
each request is built - nothing is asked of the service - and the sign-in's own text reads it as `credential.jwt`:

```yaml
sign_in:
  - id: ghost_admin
    label: An Admin API key
    fields:
      - { name: site, label: Your site's name }
      - { name: admin_key, label: "The Admin API key (id:secret)", secret: true }
    jwt:
      algorithm: HS256                                   # or RS256, ES256: the key is then a PEM private key
      key: "{{ credential.admin_key.split(':')[1] }}"
      key_encoding: hex                                  # how a shared secret is written: text (default), hex, base64
      header: { kid: "{{ credential.admin_key.split(':')[0] }}" }   # beside alg and typ
      claims: { aud: /admin/ }                           # beside iat and exp
      lasts: 5m                                          # 1s to 1h; 5m by default
      # jti: true                                        # an id of its own on each token (Vonage)
    headers: { Authorization: "Ghost {{ credential.jwt }}" }
```

- **HS256** signs with a shared secret; **RS256** with an RSA private key (PEM: `BEGIN PRIVATE KEY`, or `BEGIN RSA
  PRIVATE KEY`; 2048 bits or more) and **ES256** with a P-256 one (PEM, PKCS #8: `BEGIN PRIVATE KEY`). A key pasted
  from a JSON key file, its line ends written `\n`, reads too.
- `alg` and `typ` in the header, and `iat` and `exp` among the claims, are the kit's to write; a claim that comes
  empty is left out. `header`, `claims` and `key` read the credential's fields and nothing else.
- The key is never sent and never shown: a key that does not read fails the step saying so, without it. A test
  run, which reads no secret, signs nothing and shows `•••` where the token would go.
- **A token traded for another.** `oauth2: {grant: jwt_bearer, token: <address>, scopes: [...]}` beside `jwt:` sends
  the signed token to the token address (`grant_type=urn:ietf:params:oauth:grant-type:jwt-bearer`, RFC 7523) and
  keeps the access token it gives, asking again as it runs out - a Google service account, with `claims: {iss:
  "{{ credential.client_email }}", scope: ..., aud: https://oauth2.googleapis.com/token}` and `lasts: 1h`. Its
  requests read `credential.access_token`.

## Signing in to AWS

An AWS service signs nothing in with a token: each request is signed with AWS Signature Version 4 - an access key,
its secret, and a session token when the keys are temporary - for the service and region it goes to. `aws:` in a
sign-in does that as the request is sent, after everything else is on it:

```yaml
sign_in:
  - id: amazon_ses
    label: An access key
    fields:
      - { name: access_key_id, label: Access key ID }
      - { name: secret_access_key, label: Secret access key, secret: true }
      - { name: session_token, label: Session token (temporary keys only), secret: true, optional: true }
      - { name: region, label: "Region (us-east-1, eu-west-1, ...)" }
    aws:
      service: ses                                     # the name AWS signs the service by
      region: "{{ credential.region }}"                # or one region, for a service that has one
      access_key: "{{ credential.access_key_id }}"
      secret: "{{ credential.secret_access_key }}"
      session_token: "{{ credential.session_token }}"  # optional
```

- **What is signed.** The method, the path, the query, the request's own headers (an action's `X-Amz-Target`), the
  body's type and the SHA-256 of the body, as AWS's documentation and its signature test suite give them. A
  service's path is normalized and encoded again; S3's (`service: s3`) is signed as it is sent, with
  `x-amz-content-sha256`. The request carries `x-amz-date`, `x-amz-security-token` (temporary keys) and
  `authorization`; the query goes in the address encoded as it was signed.
- **The body's type.** An action's own `Content-Type` header (`application/x-amz-json-1.0`, which AWS's JSON APIs
  take) is the one sent with its body, and the one signed.
- **Not beside it.** A sign-in that signs for AWS has no `oauth2`, `login`, `jwt`, `basic` or `sign`. A run's file
  is not sent as the whole body of such a request: its bytes come after the signature is made.
- **Test runs and recordings.** A test run, which reads no secret, signs nothing and shows `•••` as `authorization`.
  A recording gives the time its requests are made at - `at:` in seconds since 1970 - and may then record their
  `x-amz-date` and `authorization`.

## A request the app has no action for

An `http` step may name an app's credential. The request is then signed as the app's own actions are - its headers,
a key in the query, a user name and password, AWS's signature, with an OAuth token renewed first when it is running out - so a
workflow reaches a part of the vendor's API the app does not cover yet:

```yaml
- name: all_day
  http:
    method: POST
    url: https://www.googleapis.com/calendar/v3/calendars/primary/events
    credential: google_calendar
    json: { summary: Out, start: { date: "2026-12-01" }, end: { date: "2026-12-02" } }
```

Such a credential goes only where the app goes: to one of the app's `hosts`, or to the address the credential itself
names (a site of your own), over https. Any other address is refused before anything is sent. `url` may also be a path
from the app's address (`/calendars/primary/events`); a token the vendor no longer takes (an answer of 401) is renewed
and the request sent once more. More in [the HTTP step](studio/http.md#with-an-apps-own-credential).

A test run needs no credential for an app whose address its credential gives (a Salesforce org, a WordPress site):
it sends nothing, and shows the request to a stand-in address ending in `.test`.

## A service that honours a request's key

A step whose request changes something (a `POST` or a `PATCH`, or an action marked `write: true`) and that may have
arrived - sent whole, then no answer in time, a connection reset, a 500, a 502 or a 504 - is not tried again on its
own. The service may have done it already, and doing it again would do it twice
([a write is never repeated blindly](studio/runs.md#a-write-is-never-repeated-blindly)).

Some services keep the key a request carries and do a repeat of the same key once, giving the first answer again.
For such a service, the app says so, and its steps are tried again as their `retry` says:

```yaml
idempotency_key:
  header: Idempotency-Key                     # the header the service takes the key in
  docs: https://resend.com/docs/dashboard/emails/idempotency-keys   # the service's page that says it honours it
  actions: [create_email, batch_email]        # optional: only these; left out, every action of the app
```

- **The key.** In a workflow's run, a request that sends a `POST` or a `PATCH` carries a key of OpenDuct's
  (`od-` and 32 hex digits): the same each time that step of that run is tried, and a new one for each step, each
  loop item and each run. It goes in the header the app names, in place of `Idempotency-Key`. An action that names
  the header in its own `headers` (a key from its inputs) sends its own. A test run, and a step that says
  `idempotency_key: false`, send no key, and are not tried again.
- **Which requests.** `actions` lists the actions the service honours the key for; each must be a write. Without
  `actions`, every action counts, and so does an [`http` step signed in with the app's credential](#a-request-the-app-has-no-action-for).
- **Tried again, and still asked about.** A key lets the step's own tries go again at once. A service keeps a key
  only for a while, so a run whose write may have arrived still asks before it is run again from CatchErr.
- **Only from the service's own documentation.** `docs` is required, and is the https page where the service says
  it honours the key and in which header. A service that takes its key in the body or the query (a field such as
  `idempotency_key` or `requestid`) is not declared this way: its action sends the key in its `send` or `query`, from
  an input, and the step's `retry` stays as it is.

## An action that sends e-mail

An action that sends e-mail says so, and marks the inputs that hold the addresses it goes to:

```yaml
actions:
  send_email:
    write: true
    sends: email                 # sent once with a step's `once`, never to an address on the suppression list
    inputs:
      - { name: to, label: To, required: true, recipient: email }
      - { name: cc, label: Cc, recipient: email }
```

- `sends: email` is only on a write, and only with at least one input marked `recipient: email` (a text of
  addresses separated by commas, or a list).
- A step of such an action may say `once`, `once_for` and `on_suppressed`, as [the `email`
  step](studio/email-and-messengers.md#sending-e-mail-once-and-never-to-an-address-that-bounced) does: the
  workspace's ledger and suppression list are checked before the request goes, an address on the list is taken out
  of every recipient input, and a send to nobody left is not made.

## Recorded tests

```yaml
description: A customer created
action: create_customer
credential: { api_key: sk_test_1 }       # its fields; sign_in: names which, the first by default
input: { email: ann@example.com }
exchanges:                               # one for each request (a list: one for each page)
  - sent:                                # each part optional; what is given must match
      method: POST
      url: https://api.shop.example/v1/customers
      query: { limit: "100" }             # a name sent more than once has the list of its values
      headers: { authorization: Bearer sk_test_1 }   # x-debug: null - a header that must not be sent
      body: { email: ann@example.com }   # JSON, a form as its names and values, a multipart form as its parts
    answer: { status: 200, body: { id: cus_1 } }
result: { id: cus_1 }                    # or error: words the refusal must hold (exchanges: [] - refused unsent)
# at: 1796461200                         # when the requests are made, for a sign-in that signs with the time (AWS)
```

A recording's `result` is also the action's **example answer**: a test run, which sends nothing, answers the action
with it, so the steps after it read the same shape as in a real run. An action with several recordings answers with
the one made with the step's own inputs; failing that, one made with the credential's sign-in, then the one whose
inputs are most like the step's (the values they share, then the words of their texts: a QuickBooks query of
payments is answered with the recorded query of payments), then the one named after the action. Made-up values that look like the service's own make the test runs of
workflows that use the app more telling. An action with no recording answers a test run with the request it would
send.

## Triggers

An app can also start workflows: `triggers:` in its definition, beside `actions:`. A trigger either **polls** - asks
the app every so often for a list and starts a run for each item it has not seen before - or takes the app's own
**webhook** deliveries, each checked against the signature the app puts on it. A workflow names one as its trigger:

```yaml
trigger:
  gmail: { when: new_email, credential: shop-mail, q: "in:inbox from:orders@example.com", every: 5m }
```

An app's `triggers:` may hold at most 20. `when` names the trigger (it may be left out when the app has one), `credential` the
credential; the rest are the
trigger's inputs, plain values (there is no event yet to work them out of). A poll also takes `every` (1m to 1d; the
trigger's own by default) and `max_items` (how many items one poll starts runs for, 1 to 500; 50 by default). A run's
`value` is the item, or what the app sent; `trigger.id` tells it from the others, `trigger.app` and `trigger.when` say
what started it.

A trigger may also say who sent each event, `key:` (an expression over `value`, the event as its run gets it), and
its words, `text:`. A workflow's runs from it then go one after another for each sender, and a sender's quick
messages can be gathered into one run with their words joined (`gather`, see
[Messages that come in bursts](studio/triggers.md#messages-that-come-in-bursts)). WhatsApp's `new_message` says
`key: value.from`.

### A poll

```yaml
triggers:
  new_order:
    label: A new order
    inputs:
      - { name: status, label: Only orders of this status }
    poll:
      action: list_orders               # an action of the app's that lists (it has items)...
      input: { status: '{{ input.status }}' }
      # ...or a request of its own, written as an action is: method, path, query, items, next, error ...
      id: item.id                       # what tells one item from another (over item and index)
      newest_first: true                # the app lists the newest first: listing stops at a page with one seen
      each: { action: get_order, input: { order_id: '{{ item.id }}' } }   # each new one read in full (optional)
      event: "{'id': item.id, 'total': item.total}"                       # what a run gets (by default, the item)
      every: 5m                         # how often it asks unless the workflow says (1m to 1d)
```

- **What is new.** An item is new when its `id` was not seen before; with `version` (an expression: `item.updated_at`,
  or `item` for the whole of it) an item seen before whose version changed is new again ("a row changed"). A version
  that is null or empty text is none: an item with none is new once, so a trigger can tell changes only when an
  input asks - `version: "input.changes == true ? item.updatedAt : ''"`. New items run oldest first, up to
  `max_items` a poll; the rest are left for the next one.
- **The first poll starts from now.** It notes what is there, and runs nothing. So does the first poll after the
  trigger is changed to look elsewhere - another search, table, folder, feed or account: what it had seen where it
  looked before does not make all that is there new. How often it asks, and how many items it takes, change nothing.
- **A cursor**, for an app that is asked "what came after this": `cursor` is worked out after each poll over `items`
  (those dealt with, oldest first) and `cursor` (the one before), and the requests read it as `input.cursor` -
  Telegram's `items[size(items) - 1].update_id + 1`, Slack's newest `ts`. One that gives null, or (when nothing was
  dealt with) cannot be worked out, keeps the one before. `input.now` is the poll's time, for an app asked "what
  changed since".
- **Rows under a header.** `header_row: true` makes the first item the names of the rest: each row after it is a
  record of them, with its `row_number` (Google Sheets).
- **What is seen is kept**, for each workflow, in the same batch as the runs it starts (on the workflow's own topic):
  a restart or a node's loss neither runs an item twice nor passes one by, and in a cluster one node polls at a time.
  The newest 5,000 items are remembered; a poll lists at most 2,000, pages together.
- A trigger's requests read `input`: the trigger's settings (each declared input, null when not given) and, beside
  them, `cursor`, `now`, `item` (for `each`) and `workflow`. What reads their answers - `items`, `next`, `result` -
  reads the same `input`: `items: "value.events.filter(e, e.at <= input.now)"` leaves out what is dated after the
  poll.

### A webhook

```yaml
triggers:
  paid:
    label: A payment
    inputs:
      - { name: events, label: Which events, required: true }
    webhook:
      signature:
        header: shop-signature          # the header the signature comes in
        pairs: { signature: v1, time: t }   # it holds names and values: t=1700000000,v1=5257a8...
        # separator: ";"                # what is between them, when not a comma (Paddle's ts=...;h1=...)
        signed: "{time}.{body}"         # what is signed, in order (the body alone by default): see below
        encoding: hex                   # or base64
        # prefix: "sha256="             # what comes before the signature, when it is the whole header
        # time_header: shop-timestamp   # a header the time is in (seconds; time_unit: milliseconds or text)
        # algorithm: hmac_sha256        # hmac_sha1, or token: the header is the secret itself
        # tolerance: 5m                 # how old a delivery may be, when it carries its time (at most 1h)
      secret: webhook_secret            # the credential field(s) the signing secret is in
      id: value.id                      # what tells one delivery from another: one seen again is not run again
      only: "value.type in input.events.split(',')"   # the others are answered, and nothing runs
      event: value.data                 # what a run gets (or events: a list, each item a run)
      register:                         # requests that give the app the address when the workflow is turned on
        - method: POST
          path: /webhooks
          send: { url: '{{ input.address }}', secret: '{{ input.secret }}' }
      keep: { webhook_secret: input.secret, webhook_id: value.id }   # kept, sealed, for this workflow
      unregister:                       # and take it away when it is turned off
        - { method: DELETE, path: '/webhooks/{{ input.registered.webhook_id }}' }
```

- **Signed, or refused.** A delivery with no signature, one that does not match, and one signed longer ago than the
  trigger allows (or later than now) are refused with `401`, and run nothing. A delivery whose `id` was seen before
  by the node is answered and not run again. The signature is checked over the body exactly as it came.
- **The secret** is a field of the credential: one kept on registering this workflow (`<field>@<workflow>` in the
  credential, sealed with it) comes before one a person entered (a webhook made in the app's own pages).
- **Registering.** `register`, `unregister` and `renew` are at most 3 requests each, and one delivery's `events`
  start at most 100 runs. `register` requests read `input.address` (the workflow's hook, as the studio is reached),
  `input.secret` (a random secret made for it, for an app that is told the secret it signs with), `input.workflow`
  and `input.previous` (what the request before gave). `keep` is worked out over the last answer (`value`) and
  `input`. A registration the app refuses keeps the workflow off, in the app's words. An app whose webhooks are set
  up in its own pages has none: `setup` says what to do there, shown beside the address.
- **Checks of the address.** `challenge: {when, answer}` answers a signed request that asks for something back
  (Slack's `url_verification`, Discord's PING); `confirm: {token, field, answer}` answers a GET whose token must equal a credential
  field (Meta's `hub.challenge`); `ping` passes an unsigned request that only checks the address (WooCommerce's).
- **What is signed.** `signed` is text with the delivery's parts in it: `{body}` (as it came), `{time}`,
  `{address}` (the whole address it was sent to), `{method}`, `{header.<name>}` (another header's value),
  `{query.<name>}` (a value of the address's query, decoded), `{field:<expression>}` (a value of the body's) and
  `{form}` (a form's fields sorted by name, each name then its decoded value with nothing between). A delivery that lacks a header or a query value named there, or is
  not a form, is refused. Mercado Pago's: `signed: "id:{query.data.id};request-id:{header.x-request-id};ts:{time};"`. Mandrill's and Twilio's: `{algorithm: hmac_sha1, encoding:
  base64, signed: "{address}{form}"}`.
- **The key.** The key is the secret's text unless `secret_encoding` says it is written as `hex` (Close) or `base64`:
  the key is then the bytes it stands for, and `secret_prefix` names what comes before them. A secret that is not
  written so fails the delivery with `500`, as the credential's mistake.
- **Several signatures in one header** - a secret being changed, a scheme's versions - are told apart by
  `separator` (`","`, `";"` or `" "`): each one written with the trigger's `prefix` is checked, the others are passed
  over, and one must match. With `pairs`, `separator` is what is between the names and values instead. Standard Webhooks (Bird, Loops), whose header holds `v1,<base64>` entries with spaces
  between and whose secret is `whsec_` and Base64:

  ```yaml
  signature:
    header: webhook-signature
    time_header: webhook-timestamp
    signed: "{header.webhook-id}.{time}.{body}"
    encoding: base64
    prefix: "v1,"
    separator: " "
    secret_encoding: base64
    secret_prefix: whsec_
  ```
- **Ed25519.** `algorithm: ed25519` checks a signature (hex, or `encoding: base64`) over what `signed` names with the
  public key the secret field holds, in hex - Discord's: `{header: x-signature-ed25519, algorithm: ed25519,
  time_header: x-signature-timestamp, signed: "{time}{body}"}`.
- **HMAC-SHA512.** `algorithm: hmac_sha512`. `key_encoding: hex` is another way of writing `secret_encoding: hex`
  (with any HMAC, and with `jwt_hs256`), and `{header:x-nonce}` of writing `{header.x-nonce}`.
- **HMAC-MD5.** `algorithm: hmac_md5` (RFC 2104), Patreon's: `{header: x-patreon-signature, algorithm: hmac_md5}`.
- **The body as Base64.** `{body_base64}` in `signed` is the body written as Base64, which Follow Up Boss signs:
  `{header: fub-signature, signed: "{body_base64}"}` with its system key as the secret.
- **A digest with the secret in it.** `algorithm: sha1` or `sha256` is a plain digest - no HMAC - of what `signed`
  names, which must hold `{secret}`, the secret itself (and only such a digest may). Cloudinary's, the body, the
  time and the API secret run together: `{header: x-cld-signature, time_header: x-cld-timestamp, algorithm: sha1,
  signed: "{body}{time}{secret}", tolerance: 1h}`.
- **The app's own key.** `algorithm: ecdsa_p256_sha256` (ECDSA on P-256, the signature in ASN.1) and `rsa_sha256` (or
  `rsa_sha1` where an app still signs with it; PKCS#1 v1.5, a key of 2048 bits or more) check a signature over what
  `signed` names with the public key the secret field holds, as the app hands it out: PEM, or Base64 alone
  (`BEGIN PUBLIC KEY`, or `BEGIN RSA PUBLIC KEY`). Usually with `encoding: base64`.
- **A signed token.** `algorithm: jwt_hs256` takes the header's value (after `prefix`, as `"Bearer "`) as a JWT
  signed with the secret: its signature is checked, that it names HS256 and nothing else, and - when it carries
  them - `exp` and `nbf`, give or take `tolerance`. What its claims say is the trigger's own to read.
- **A signature in the body.** `signature_field:` (an expression over the body) says where the signature is when no
  header carries it, and `{field:<expression>}` in `signed` reads a value of the body's: `{signature_field:
  value.signature.signature, signed: "{field:value.signature.timestamp}{field:value.signature.token}"}`. The age of
  such a delivery is not checked: use `only` to refuse an old one where the body carries its time.
- **A secret in the body.** `algorithm: body_token` with `token:` (an expression over the body, giving the secret or a
  list of them, each of which must be the trigger's) checks an app that puts the secret it was given in each
  delivery - Microsoft Graph's `clientState`: `token: "value.value.map(n, n.clientState)"`. It takes no header.
- **A check answered back.** `echo:` (an expression over `query`, `headers` and the body) answers an unsigned request
  that asks for something back as plain text - Graph's `?validationToken=` - and runs nothing; it is answered even
  while the workflow is being turned on, as Graph checks the address then. Up to 2 KB, and refused when it holds
  `<`, `>`, quotes or `&`, which a page would read as markup.
- **The answer to a delivery that runs.** `answer:` (an expression over the delivery) is what the app is answered
  with once its runs are kept: JSON, or text. Discord wants an interaction answered within three seconds -
  `{'type': 5}`, the bot is thinking - and the workflow answers it fully later.
- **Registrations that run out.** `renew:` (requests, as `register`'s) and `renew_every: 20m` keep a registration
  going: made once in a cluster at each time (a schedule's), reading `input.registered` and `input.now` (the time, as
  RFC 3339: `{{ Text(DateAdd(DateTimeValue(input.now), 55, "minutes")) }}`). When they fail - the app has let the registration
  go - the address it was registered at is registered again, when `keep` keeps it as `address`. Graph's
  subscriptions: made for 55 minutes, renewed every 20.

### Recorded tests of triggers

A recording with `trigger:` is of a trigger; `openduct app test` runs it as it runs the actions':

```yaml
trigger: new_order                       # a poll: what it asks, what the app answered, the runs it starts
credential: { api_key: sk_test_1 }
seen: { cursor: null, items: [[o1, ""]] }   # what the polls before saw (each id, and its version); none: the first poll
exchanges: [ ... ]
runs: [ { id: o2, total: 12 } ]          # each run's value, oldest first (ids: their ids; cursor: the next cursor)
```

```yaml
trigger: paid                            # a delivery, signed as the app signs it
credential: { api_key: sk_test_1, webhook_secret: whsec_1 }
input: { events: payment.succeeded }
delivery: { headers: { shop-signature: "t=1700000000,v1=..." }, body: '{"id": "evt_1", ...}', at: 1700000010 }
runs: [ ... ]                            # or answer: (a challenge), passed: true, refused: words
```

An item's version in `seen` is `""` for none - a trigger with no `version`, or one whose version is null or empty
text for that item - and otherwise the first 16 hexadecimal digits of the SHA-256 of the version written as JSON
(`"2026-11-01T10:00:00Z"`, quotes included).

`register: true` (or `unregister: true`) with `workflow`, `address`, `exchanges` and `kept` records registering;
`confirm: <query>` with `answer` records a GET check. A recording registers with the secret `recorded-secret` (what
`input.secret` is, in place of a random one) and at the time 2023-11-14T22:13:20Z, so what it sends of them and what
it keeps can be recorded; `renew: true` records a renewal, and one that registers again does so with the same secret. A delivery
that runs, of a trigger with `answer`, records both its `runs` and its `answer`. Make each recording's signature as the app's documentation
says, with a tool of your own - not with OpenDuct - so the recording checks the definition against the app.

## Making an app from an API description

Most vendors publish an OpenAPI (or Swagger) description of their API. `openduct app from-openapi` reads one and
writes an app's folder - its definition, a README and recorded tests - checked as it is made:

```sh
openduct app from-openapi https://vendor.example/openapi.json --name vendor          # or a file: ./openapi.yaml
openduct app check apps/vendor --bar 80
openduct app test apps/vendor
```

`--title`, `--category`, `--docs`, `--source` and `--base-url` say what the description does not; `--out` writes the
folder elsewhere (`apps/<name>` unless said) and `--force` writes over one that is there. `openduct app list` lists
the apps this build carries, `openduct app new --dir` starts one in another folder, and `openduct start
--apps-dir` (`OPENDUCT_APPS_DIR`) reads apps from a folder of your own.

- **It reads** OpenAPI 3.0 and 3.1, and Swagger 2.0, as JSON or YAML: at most 32 MB (10 MB fetched from an
  address), nested at most 100 deep, at most 3 million values, 5,000 operations; YAML aliases are refused. A
  description at an address is fetched as an HTTP step fetches one: an address on this machine's own network is
  refused unless `--allow-private-network`. `$ref`s are followed within the description; one into another file is
  listed as not done.
- **Where it reaches**: the first https server the description names (a server variable at its default, said in the
  README); `--base-url` gives another. Its host is the app's only host.
- **How it signs in**, from the security schemes: an API key in a header, the query or a cookie; a bearer token; a
  user name and password; OAuth 2.0's authorization code (a person signs in at the vendor, with the scopes the
  actions need, and the README says how to make your app at the vendor) and client credentials. Keys and
  tokens come first. OpenID Connect, the implicit and password grants, mutual TLS and digest are listed as not done.
  A description that names no scheme needs `--sign-in bearer`, `basic`, `header:<name>` or `query:<name>`: nothing
  is guessed.
- **Which operations become actions**: up to `--actions N` (25 by default, at most 100), chosen as below;
  `--only tag,...` keeps those with one of the tags, `--choose name,...` names them exactly.
- **Each action** gets its inputs from the path, the query, the headers and the JSON or form body, named plainly
  (`folderId` is `folder_id`); a body of one record (`{data: {...}}`) and JSON:API's `attributes` are opened so their
  fields are inputs; a field that may take one value (an enum of one, `const`), and a required parameter with a
  default (Klaviyo's `revision`), is sent as that value. Its label is the operation's summary, its description the
  description's first sentence, its `output` the answer's fields. Anything but GET is a write.
- **Pages**, when the description shows them: the `Link` header; a next page's address in the answer; a cursor the
  answer gives back (`next_cursor`, `pages.next.starting_after`, ...); the last record's id while the answer says
  `has_more`; a page number; an offset. The page size is the most the description allows, up to 100. A list whose
  description shows no way to the next page reads one.
- **Recorded tests**, one for each action and a refusal, made from the description's schemas with values that fit
  them (an enum's first, a format's example, `ann@example.com` for an e-mail - never the vendor's own example
  people): what each request must send, worked out from the description and not from the definition, and an answer
  that fits. A list whose pages are followed is recorded over two pages. `openduct app test` passes them with no
  account; they do not prove the vendor answers so - try it live with `openduct app try --send`.
- **Not done** - file uploads (multipart), XML and other bodies, callbacks and webhooks, cookies, lists in the query
  sent once for each value, nested fields of a form, deprecated operations - is listed in the README, never
  guessed. The vendor's webhooks become a trigger written by hand ([Triggers](#triggers)).

The app is a start: read its README's Not done, rename what reads oddly, add `result:` where the answer is wrapped,
and record a refusal in the vendor's own words. Made again with `--force`, its definition, README and the recordings
it made are written over; recordings written by hand stay.

### Which operations become actions

Each operation is scored: what it does (list 60, look up 50, create 50, change 40, read 35, another action 25,
remove 15), a summary 10, a description 5, 3 for each other operation on the same first part of its path (up to
18), less 6 for each path parameter beyond the fewest. Deprecated operations, file uploads and XML bodies are not
offered. The main resources come first - those with the most operations, then those the description names first -
each giving up to a fifth of the actions (at least 3), one of each kind (list, look up, create, change, remove)
before a second of any; what room is left goes to the best of the rest. An action is named for what it does and to
what (`list_files`, `get_file`, `copy_file`), qualified by what it is under when two would be alike
(`list_folder_comments`), then by the operation's id.

## Making an app from an MCP server

A vendor's MCP server already lists its tools, each with a schema of its arguments. `openduct app from-mcp` makes an
app whose actions are those tools:

```sh
printf 'token=...\n' > mcp-token.env && chmod 600 mcp-token.env
openduct app from-mcp https://mcp.vendor.example/mcp --name vendor_mcp --token-file mcp-token.env
openduct app test apps/vendor_mcp
```

Each tool is an action that names it with `mcp:`; its inputs are the tool's arguments, its output the tool's output
schema, and a tool the server marks as only reading is not a write. Such an action makes no request of its own: the
engine calls the tool through the MCP client the `mcp` step uses (either protocol version, through the run's
effects: the private-network rule, test runs and previews hold), signed in with the one header - or the user name and
password - its sign-in makes. Its result is the tool's structured answer, else its text read as JSON, else its text;
a tool that answers with an error fails the step in its words.

```yaml
base_url: https://mcp.vendor.example/mcp     # the server's MCP address
actions:
  open_issue:
    label: Open an issue
    write: true
    mcp: create-issue                        # the tool, as the server names it
    inputs: [{ name: title, label: Title, required: true }]
    send: { title: '{{ input.title }}' }     # its arguments (by default, the inputs as they are)
```

Its recordings say what the tool is called with and what it answered:

```yaml
action: open_issue
credential: { token: test-token }
input: { title: Typo on the About page }
call: { tool: create-issue, arguments: { title: Typo on the About page }, headers: { authorization: Bearer test-token } }
answer: { structuredContent: { id: B-7 } }   # or content: [{ type: text, text: ... }], isError: true
result: { id: B-7 }                           # or error: words the refusal holds
```

Signing in to an MCP server at the vendor (OAuth) is not done: the app takes a token the server accepts.

## How finished an app is: the quality report and the bar

`openduct app check` says, for each app, how many actions it has and how many of them have a description, an
output and a recorded test, whether a refusal is recorded, how it signs in and which hosts it reaches - and a score
out of 100:

| What | Points |
|---|---|
| Actions with a description | 20, in proportion |
| Actions with an output | 20, in proportion |
| Actions with a recorded test | 30, in proportion |
| A recorded refusal | 10 |
| Hosts declared | 5 |
| An https link to the vendor's API reference (`docs`) | 5 |
| A README | 5 |
| Every sign-in labelled | 5 |

**The bar is 80.** An app that OpenDuct ships meets it - `openduct app check apps/<id> --bar 80` fails below it - and
`openduct app test` passes. Whoever finishes a generated app holds it to the same bar; the score says what is left
(`to do: ...`). The score measures what a definition says, not whether the vendor answers as it does: the README's
Tested section says that.

## Custom apps

The apps in `apps/` (and an installation's `--apps-dir`) are in every workspace. A workspace can also have apps of its
own - a custom app - made in the studio's **Apps** page ("Add an app") with the same generator: from an API
description's address, an uploaded description file, an MCP server's address, or an app.yaml pasted in. The person
picks the app's name, sees the actions proposed (ranked as above, the best ticked), unticks any, picks the sign-ins,
sees the quality report and what is not done, and saves ([studio](studio.md#custom-apps)).

- **A custom app is its workspace's alone**, kept on the log with the workspace's other records, the same on every
  node. Its steps are offered, and read, in that workspace's workflows only; another workspace can neither see it nor
  name it in a step. Its sign-ins are kinds of credential of its own (the sign-in's id and a mark of the workspace and
  app), sealed as any app's are, which no other workspace may use.
- **It passes the checks a shipped app passes**, and more: it reaches only the hosts it declares (no address from a
  credential), with the private-address rule of every request; secrets come only from credentials; at most 100
  actions, a description of at most 1,000 characters, a definition of at most 512 KB; at most 200 custom apps a
  workspace. Its name is never a step's or an app's OpenDuct carries.
- **It has no triggers yet**, and a sign-in at the vendor (OAuth's authorization code) is for the apps an
  installation adds, since it needs the installation's own registration: a custom app signs in with a key, a token,
  a user name and password, or a client ID and secret.
- **Editors and admins** add, change, export (as `app.yaml`) and remove them; viewers see them. A workflow that a
  workflow runs (`run_workflow`) does not yet find its workspace's custom apps.

The API: `POST /api/apps/custom` (`{from: openapi | mcp | definition, url | text | file, name, title, category,
token (an MCP server's), actions, only, chosen, sign_in, sign_ins, base_url, docs, save}`: a preview, or with
`save: true` the app kept), `GET /api/apps/custom`, `GET`, `PUT` (`{definition, readme}`: its recordings run again)
and `DELETE /api/apps/custom/<id>`, and `GET /api/apps/custom/<id>/app.yaml`.

## Review checklist

- One folder: `app.yaml`, `README.md` (what it does, where to get the credential, which permissions), `tests/`.
- Its `hosts` are the vendor's own; nothing else is reached.
- Every action has a recorded test, and a refusal has one; `openduct app test` passes.
- It meets the bar: `openduct app check apps/<id> --bar 80`.
- The README's Tested section begins with one of two sentences, as it is true: `Not run against a live account;
  tested against recorded exchanges.` or `Run against a live test account on <date> (<which>): <what worked>.`
- Writes are marked `write: true`; an action that sends e-mail is also marked `sends: email`, its recipients' inputs
  `recipient: email`.
- `idempotency_key` only where the service's own documentation says it honours the key, in that header, with `docs`
  naming the page.
- Names and labels in plain words for the person running a business: what it does, not how.
- Answers in tests hold no real person's data.
