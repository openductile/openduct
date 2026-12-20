# The HTTP step

An HTTP step calls any API: a method, an address, headers, a query and a body (JSON, text, a form, a file, or a form
with files - see [files between steps](files.md)), and gives the steps after it the answer: its `status`, `headers`
and `body`. An answer of 400 or more fails the step, unless `fail_on_status: false`. A test sends nothing; with a
`sample:` it answers with that body, as the API would.

An answer packed with gzip, deflate or br is unpacked: a request asks for them (`Accept-Encoding: gzip, deflate, br`),
and the step reads the body as it was before it was packed - at most 10 MiB once unpacked. An answer packed another
way, or whose packing is broken, fails the step and says so. A step that names an `Accept-Encoding` of its own reads
the answer as it came.

```yaml
- name: order
  http:
    method: POST
    url: https://api.example.com/orders
    credential: shop-api
    json: { id: "{{ value.id }}", total: "{{ value.total }}" }
    timeout: 30s
```

## From a cURL command

An API's documentation, and a browser's *Copy as cURL*, give a request as a cURL command. Pasted under the step's
**Paste a cURL command** and taken with **Use it**, it becomes the step's request: its method, address, query,
headers and body (JSON, a form, text, or a form with files), and `-k`, `-x` and `--max-time` as the step's
certificate, proxy and timeout. The step's other settings - its credential, pages, batches, sample - stay.

What a step should not hold is left out, and said: a user name and password (`-u`), an `Authorization` header, a
token. Keep it as a credential and choose it. So is a file of the computer that ran curl (`-d @file`, `-F f=@file`):
choose a step's file for it. Options of curl's own (`-s`, `-L`, `-v`, `-o`) change nothing the step sends.

```
curl -X POST 'https://api.example.com/v1/orders?shop=7' -H 'Authorization: Bearer ...' \
  -H 'Content-Type: application/json' -d '{"id": "A-100", "lines": [1, 2]}'
```

becomes

```yaml
http:
  method: POST
  url: https://api.example.com/v1/orders
  query: { shop: "7" }
  json: { id: A-100, lines: [1, 2] }
  # the Authorization header was left out: keep its token as a bearer credential and choose it
```

## Signing in

`credential:` names a credential of the workspace. Its secret is added to the request at the moment it is sent and
nowhere else: no formula reads it, and no run's history holds it (a test shows it as •••).

| Kind of credential | What it adds to the request |
|---|---|
| `bearer` | `Authorization: Bearer <token>` |
| `header` | A header of the name it gives, with its secret value |
| `query` | A key in the query, of the name it gives (`?api_key=...`) |
| `custom` | Headers and query values of your own, each as JSON: `{"X-Api-Key": "...", "X-Api-Secret": "..."}` |
| `basic` | HTTP basic: a user name and a password |
| `digest` | HTTP digest: the service's challenge answered, the password never sent |
| `oauth2` | `Authorization: Bearer` with a token from any OAuth 2.0 service, kept fresh |
| `oauth1` | Each request signed with OAuth 1.0a |
| An app's own credential | The app's own sign-in, as the app's steps sign in |

A value the credential adds takes the place of the step's own of the same name (a header's in any case).

### HTTP digest

A `digest` credential holds a user name and a password. The request goes first without them; when the service
answers 401 with a digest challenge, it goes again with the answer to it - a hash of the password with the
challenge's nonce, never the password. MD5 (as most devices ask), MD5-sess, SHA-256 and SHA-256-sess are answered,
with the quality of protection `auth` or none; a service that asks only for `auth-int`, or for another way to sign
in, fails the step saying so.

### Any OAuth 2.0 service

An `oauth2` credential is for a service no app covers. It holds the service's token address (`token_url`), the
client id and secret you registered with it, the `scope` (separated by spaces) and, if the service asks, an
`audience`; `client_auth: basic` sends the client id and secret as HTTP basic rather than in the form. Its token is
sent as `Authorization: Bearer`, fetched when it has none or it is about to run out, fetched again after an answer
of 401, and kept in the credential (sealed, like the rest) for the next run. `grant` says how it gets one:

- `client_credentials` (the default): the client id and secret are traded for a token - for a service's API that
  a program calls as itself.
- `authorization_code`: a person signs in at the service. Keep the credential with the service's sign-in address
  (`authorize_url`) too, give the service this studio's address `<studio>/oauth/callback` to send people back to,
  and press **Sign in** beside the credential under Credentials. The code that comes back (guarded with PKCE) is
  traded for tokens with the credential's own client id and secret; the token is refreshed as it runs out, and
  when it can no longer be, the step says to sign in again.

The token address and the sign-in address must be https.

### OAuth 1.0a

An `oauth1` credential holds the consumer key and secret, and the token and its secret if the service gave them.
Each request is signed as OAuth 1.0a says - its method, its address and every value it sends (the query's, and a
form body's), with a nonce and the time - by `HMAC-SHA1` (the default), `HMAC-SHA256` or `PLAINTEXT`, and sent in
the `Authorization` header (with the `realm` the credential gives, if any).

### With an app's own credential

A credential made for an app's steps (GitHub, Stripe, a Google sign-in, any app in the catalog) signs an HTTP step in
to any endpoint of that app - also the ones the app's actions do not cover:

```yaml
- name: labels
  http:
    credential: github                 # a credential of the GitHub app
    url: /repos/acme/site/labels       # a path, from the app's address (https://api.github.com)
```

- The app's sign-in is applied as the app's steps apply it: its headers, its query values, a signature, HTTP basic,
  AWS's signature, and what the credential holds beside its client (a developer token). An OAuth
  token is fetched when the credential has none or it is about to run out, fetched again after an answer of 401, and
  kept in the credential for the next run.
- The credential goes only to the app's own hosts (those its app file names), over https. A credential that gives
  an address of its own (a copy of the app on its owner's server) goes to that address too. Any other address is
  refused before anything is sent.
- `url` is the whole address, or a path from the app's address (`/repos/...`).
- A header or query value the step gives under the same name as the sign-in's is replaced by the sign-in's.

## When no answer settles it

A request that fails is *not sent* (the name did not resolve, the connection was refused, the TLS handshake failed),
*answered* with its status, or *may have arrived*: sent whole, then no answer in time, a connection reset or closed,
a 500, a 502 or a 504. A `POST` or a `PATCH` that may have arrived is not tried again under `retry`: the service may
have done it, and a repeat may do it twice. A `GET`, `HEAD`, `PUT` or `DELETE` is tried again as before. The step
says it may be sent again with `retry: { attempts: 3, wait: 10s, after_may_have_arrived: true }`; a step signed in
with an app's credential is tried again when that app says its service honours the key it carries
([apps](../apps.md#a-service-that-honours-a-requests-key)). A failed step's result has `error_kind` (`not_sent`,
`answered`, `may_have_arrived`), `error_status` and `may_send_twice`, for the steps after an `on_error: continue`
([runs](runs.md#a-write-is-never-repeated-blindly)).

## A certificate of the server's own making, and a proxy

`certificate: unchecked` takes whatever certificate the server shows, unchecked - for a device on your network or a
test server with a certificate of its own making. It is said plainly because it is unsafe: whoever sits between
OpenDuct and the server could read and change what the step sends and gets, its credential too. It is that one
step's alone (its token requests and next pages too); every other step goes on checking. `openduct workflow check`
names each step that says it, and each run notes it in OpenDuct's log.

```yaml
- name: printer
  http:
    url: https://10.0.0.20/api/status
    certificate: unchecked     # any certificate taken: anyone between could read and change what is sent
```

`proxy:` sends the step's requests through a proxy: its address (`http://` or `https://`), or `url` and
`credential` - a `basic` credential with the user name and password that sign in to it (never in the address).
A proxy on this machine's own network is refused unless the installation allows it (`--allow-private-network`),
as an address on it is.

```yaml
- name: rates
  http:
    url: https://api.example.com/rates
    proxy: { url: "http://proxy.example.com:3128", credential: office-proxy }
```

## Page after page

An API that gives a long list a page at a time is read whole with `pages:`. After each page, formulas read `page` -
the answer just read - and say where the next page is:

| `page.` | What it is |
|---|---|
| `body`, `headers`, `status` | The page's answer (header names in lowercase) |
| `links` | The addresses its `Link` header gives, by their rel: `page.links.next` |
| `number` | How many pages have been read so far: 1 after the first |

The next page is found one of two ways:

- **By its address**, when the answer gives it: `next: '{{ page.body.next_url }}'` or `next: '{{ page.links.next }}'`.
  The address may be whole or relative to the page just read; it brings its own query.
- **By values that change**: `query`, `headers` or `json` (fields of a JSON body), in place of the step's own of the
  same name - a page number (`'{{ page.number + 1 }}'`), an offset (`'{{ page.number * 100 }}'`) or a cursor
  (`'{{ page.body.next_cursor }}'`). When every one of them comes out blank, there are no more pages.

`items: '{{ page.body.data }}'` says where each page's records are; the step's `body` is then all of them, in one
list (without `items`, a list of each page's body). Reading stops after a page for which `until` holds, a page with
no items or an empty answer, a next page that is the one just read, or at `max` pages (100 unless it says; at most
1,000) - the result then says `more: true`. `wait` pauses between pages (at most 1m). An answer of 429 is waited out
as the service asks, and the page asked again (three times at most).

```yaml
- name: contacts
  http:
    url: https://api.example.com/v1/contacts
    credential: crm
    query: { limit: "100" }
    pages:
      query: { offset: "{{ page.number * 100 }}" }
      items: "{{ page.body.results }}"
      max: 50
```

The result is the last page's `status` and `headers`, `body` (every page's items), `pages` (how many were read) and
`more`. The next page's address stays on the first page's host, so a credential never follows a link elsewhere; an
answer of 400 or more fails the step (unless `until` holds for it, or `fail_on_status: false`, when it is left out).
The pages' items come to 16 MiB at most. A test reads the step's `sample` as its one page and asks for no more.

## Batches

`batch: { size: 10, wait: 2s }` pauses after each 10 requests the step sends in a run - in a loop over 500 contacts,
10 are sent, then a 2-second pause, then the next 10 - for a service that takes only so many requests at once. Pages
count as requests too. A batch holds 1 to 1,000 requests; the pause is at most 10 minutes.

```yaml
- name: each
  for_each:
    items: "{{ value.contacts }}"
    steps:
      - name: add
        http:
          method: POST
          url: https://api.example.com/v1/contacts
          json: { email: "{{ item.email }}" }
          batch: { size: 10, wait: 2s }
```
