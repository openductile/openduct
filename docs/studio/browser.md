# A browser, for the sites with no API

Some work lives behind a sign-in page and nothing else: a supplier's portal, a government form, an old admin
screen. The `browser` step opens such a page in a real Chrome or Chromium and acts on it as a person would. (To read
a public page's text, the `web` step is lighter and needs no browser.)

## The browser is yours to run

OpenDuct starts no browser. Whoever runs the installation runs one - on the same machine, or better in a container
of its own - and gives its DevTools address when OpenDuct starts:

```sh
# A browser in a container, its DevTools on this machine's port 9222 only.
docker run -d --name openduct-browser -p 127.0.0.1:9222:9222 chromedp/headless-shell:stable

openduct start --browser ws://127.0.0.1:9222
```

`--browser` (or `OPENDUCT_BROWSER`) takes `ws://host:port` (OpenDuct asks the browser for its connection) or a whole
connection address (`ws://host:9222/devtools/browser/<id>`, a hosted service's `wss://...`). Whoever reaches a
browser's DevTools port controls that browser: keep the port off every network but the one OpenDuct is on. Every
workspace of the installation may use the browser; each step gets a **profile of its own** - a browser context made
for it and thrown away after it - so no cookie or sign-in of one run is there for the next, or for another
workspace. The container above is the documented way to run one; it has not been part of a test here (see *Tested*).

## The step

```yaml
- name: portal
  browser:
    url: https://portal.example.com/login
    actions:
      - type: { into: "#email", text: "{{ value.email }}" }
      - type: { into: "#password", secret: portal.password }   # a credential's field: in no record
      - click: { text: Sign in }
      - wait_for: ".invoices"
      - read: { name: total, selector: ".total" }
      - download: { name: invoice, link: "a.pdf" }
      - screenshot: { name: page, full_page: true }
```

| Action | |
|---|---|
| `open: <address>` | Goes to a page. |
| `click: <selector>` or `click: {text: ...}` | Clicks the element - found by a CSS selector, or by what it says - with the browser's own mouse events, and waits for what the click loads. |
| `type: {into, text}` or `{into, secret: credential.field}` | Types into a field, replacing what it holds (`clear: false` adds to it). A secret comes from a credential and appears in no record. |
| `select: {from, value}` | Chooses an option by its value or its text. |
| `press: Enter` | A key: Enter, Tab, Escape, Backspace, Delete, Space, the arrows, PageUp, PageDown, Home, End. |
| `scroll: {to: <selector>}` or `{by: 800}` | Scrolls to an element, or by pixels. |
| `wait_for: <selector>` or `{selector or text, timeout}` | Waits until it is on the page (10s; at most 2m). |
| `wait: 2s` | Waits (at most 30s). |
| `read: {name, selector, attribute, all}` | An element's text (a field's value; an attribute when named); every match with `all: true`. A password field is never read. |
| `text: <name>`, `fields: <name>` | The page's text; its form fields with their values. |
| `screenshot: <name>` or `{name, full_page}`, `pdf: <name>` | A PNG of the page; the page printed to PDF (a browser run headless). |
| `download: {name, link: <selector>}` or `{name, url}` | Fetches the link's file as the page itself would, signed in as the page is. A link to another site that does not allow it cannot be fetched this way; nor can a file a script makes on a click. |
| `back: true` | The page before. |

The result is `{url, title, read: {<name>: ...}, files: {<name>: a file}, pages, actions, blocked_requests,
dialogs}`. A page's dialog (an alert) is dismissed and its text kept in `dialogs`. Settings beside `url` and
`actions`: `timeout` (60s; at most 10m), `max_pages` (20; at most 100), `width` and `height` (1280 by 800), and
`sample` - what a test run gives. A test run and a preview open nothing: the step gives its sample (or says what it
would do), with empty stand-ins for the files it would make.

**What a page may reach.** Every request a page makes is held until OpenDuct lets it go. Only `http` and `https`
go; and unless OpenDuct was started with `--allow-private-network`, none to a private address: a name is looked up
by OpenDuct and refused when it leads to one, and a page whose own answer the browser says came from one is
refused. A name that leads the browser somewhere it did not lead OpenDuct can still be asked for by a page as one of
its parts (a picture, a script); the page's own answer cannot. Values never become script: the scripts that find
and read elements are fixed, and take what the step names as data.

## `browse`, for an agent

```yaml
tools:
  - name: portal
    description: The customer portal, in a browser.
    browse:
      start: https://portal.example.com
      hosts: [portal.example.com]        # the only hosts its pages may be on
      approve: submit                    # a person approves before a form is sent
      secrets: { password: portal.password }
```

The model is shown the page as text - its address, title, what it says, and everything that can be acted on, each
numbered (`[3] button "Sign in"`) - and acts by number: `open`, `click`, `type`, `select`, `press`, `scroll`, `back`,
`read`. One browser session, with a profile of its own, lasts the agent's step. Settings: `start`, `hosts`,
`max_actions` (30; at most 200), `max_pages`, `timeout` (10m; at most 30m), `secrets` (values the model may have
typed by name without reading them) and `approve` - `none` (the default), `submit` (before a click that sends a
form, and before Enter) or `all` (before every action that changes the page). A person answers in the studio, which
shows what would be done and on which page, with Approve and Refuse (an editor's to answer; `GET /api/approvals`,
`POST /api/approvals/<id>` with `{"approve": true}`); a refusal, or no answer in 15 minutes, goes back to the model.
Nobody is asked unless the tool says so. The model reads text only: it is not
sent pictures of the page.

**Tested** against a headless Chrome started on the test machine (macOS) with a small site served by the test -
sign-in with a stored secret, a script-made row, a fetched file, a picture, a PDF, the private-address rule, an
agent acting by number - and against a stand-in of the DevTools address. Not yet run against a browser in a
container or a hosted browser service. Cookies are not kept between runs.
