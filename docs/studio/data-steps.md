# Data steps: merge, compare, what changed since last time, only new, finding the row people meant, date and time, save with the run, Markdown, tokens

The steps on this page shape a run's data from what earlier steps gave. Each reads lists and records through
[formulas](../formula-guide.md) and reaches nothing outside, unless it says so.

## Merge

A merge makes several inputs one. `of` lists them, each a formula; `mode` says how:

| Mode | What it makes |
|---|---|
| `append` (the default) | The lists one after another; a record is one more item |
| `fields` | One record of the records' fields, a later one's value winning |
| `key` | The records of every list joined on one field (`key: id`): records with the same value made one, the others kept as they are |
| `match` | The records of two lists matched on fields, as `join` says (below) |
| `position` | The first items of each list made one record, then the second ones, and so on |
| `combinations` | Every combination of one item of each list, each made one record (sizes and colours into every variant) |
| `choose` | One input as it is: the first that has something, or the one `take: 2` names |

### Matching two lists

`mode: match` takes two lists - the first and the second - and matches their records on `on`: a field both have
(`on: id`), several (`on: [id, region]`), or each field of the first with the field of the second it matches, when
their names differ (`on: { customer_id: id }`). `join` says which records it keeps:

| `join` | Keeps |
|---|---|
| `inner` (the default) | Only the records that match, each pair made one |
| `left` | Every record of the first list, with the fields of the second's it matches (the first enriched) |
| `right` | Every record of the second list, with the fields of the first's it matches |
| `outer` | Every record of both: those that match made one, the others as they are |
| `anti` | Only the first list's records that match none of the second's |
| `unmatched` | The records of either list that match none of the other's: the first's, then the second's |

- Values match as text, so `42` and `"42"` match; a record whose field is blank or missing matches nothing.
- A record that matches several makes one record with each (`matches: all`, the default); `matches: first` takes only
  the first.
- Where both records have a field, the second's value stays (`prefer: last`, the default) or the first's
  (`prefer: first`) - and a blank never wins over a value.

```yaml
# Each order with its customer's e-mail; an order whose customer is not known stays, without one.
- name: orders_with_email
  merge:
    of: ["{{ steps.orders.rows }}", "{{ steps.customers.rows }}"]
    mode: match
    on: { customer_id: id }
    join: left

# The sign-ups not yet in the CRM.
- name: new_people
  merge:
    of: ["{{ steps.signups.rows }}", "{{ steps.crm.body.contacts }}"]
    mode: match
    on: email
    join: anti
```

### Pairing, combinations and the branch that ran

`mode: position` stops at the shortest list unless `unpaired: keep` keeps the longer ones' rest; `mode:
combinations` makes every combination (two lists of 3 and 4 make 12). Both take `prefer` as a match does.

After a branch, only the side that ran has results. `mode: choose` gives the first input that has something - not
blank, not an empty list, record or text - so the steps after it read one value whichever way the run went:

```yaml
- name: reply
  merge:
    of: ["{{ steps.vip_reply }}", "{{ steps.standard_reply }}"]
    mode: choose
```

**Limits.** At most 20 inputs and 10 fields to match on. `append` and `key` keep the first 10,000 items; a match,
pairing or combination that would make more is refused, and says how many it would have made.

## Compare

A `compare` step tells two lists of records apart: `a` and `b` are the lists, and `on` the fields that say two
records are one - a field both have (`on: email`), several, or each field of `a` with the field of `b` it matches
(`on: { email: Email }`), as a merge matches them. The result holds four lists:

| Field | Holds |
|---|---|
| `same` | The records of `a` whose match in `b` has the same values |
| `different` | Each pair that differs, as `{a, b, fields}`: the two records and the names of the fields that differ |
| `only_in_a` | The records of `a` with no match in `b` (and those missing a field `on` names) |
| `only_in_b` | The records of `b` with no match in `a` |

```yaml
# The shop's customers against the CRM's: add the new ones, update the changed ones.
- name: changes
  compare:
    a: "{{ steps.crm.rows }}"
    b: "{{ steps.shop.rows }}"
    on: { email: Email }
    ignore: [updated_at, synced_at]
- name: add
  for_each:
    items: "{{ steps.changes.only_in_b }}"
    steps:
      - name: customer
        set: { email: "{{ item.Email }}", name: "{{ item.Name }}" }
```

**Which fields are compared.** Every field either record has, except the ones matched on - or only those `fields`
names - and never those `ignore` names. A field one record lacks is blank; numbers compare by size (`3` and `3.0`
are alike), and a text is not a number. `loosely: true` compares every value as its text with the spaces around it
left out, so `41` and `"41"` are alike, and so are a blank, an empty text and a missing field.

**Records with the same key.** Two records of `a` with the same key are matched with those of `b` in their order;
one left over is only in its list.

**How a field is compared.** `rules` says it for a field, or a path into one (`address.city`): text without
capitals counting, numbers within an amount or a share, a list whose order does not matter, an address, a colour.

```yaml
# The shop's products against the supplier's list: only real differences.
- name: products
  compare:
    a: "{{ steps.shop.rows }}"
    b: "{{ steps.supplier.rows }}"
    on: sku
    rules:
      price: { as: number, within: 1% }      # 1% of the earlier value (b's) either way is alike
      name: { as: text, case: false }
      colours: set                           # order doesn't matter
      image_url: url
      swatch: { as: colour, within: 3 }
```

| `as` | Alike when |
|---|---|
| `text` | Their text is the same, the spaces around it left out; `case: false` lets capitals differ |
| `number` | They are the same number (`12.5` and `"12.50"`); `within: 0.5` an amount apart, `within: 1%` a share of the earlier value |
| `set` | Two lists hold the same items, in any order, each once |
| `list` | Two lists hold the same items in the same order |
| `url` | The addresses are the same with what only tracks a visit or busts a cache left out (`utm_...`, `gclid`, `fbclid`, `v`, `ver`, `cb`, `_`, `ts`...), the scheme and host in small letters, the query in order and no `#part` |
| `colour` | They are the same colour, written as hex (`#0b5fbf`, `#fff`), `rgb()`, `rgba()` or a CSS name; `within: 3` lets them be that far apart, measured in Oklab so that black is 100 from white and 2 is hard to see |
| `json` | Every part is alike, lists item by item: a change names its path (`tags[2]`) |

A record with no rule is compared field by field; `ignore` may name a path into it (`address.updated_at`).

**Limits.** At most 10,000 records in each list, 10 fields to match on and 200 fields named.

## What changed since last time

With `against: last_time` instead of `b`, a `compare` step keeps the list between runs and compares each run's list
with the one before: a brand's colours and fonts read each morning from a set of websites, competitors' prices, a
supplier's price list, stock levels, the settings of a system. Each item is told apart by `on`, compared field by
field as above, and the result says what is new, what changed (before and after), what is gone and what could not
be read.

```yaml
# Each morning: what changed on each site's brand since yesterday.
- name: drift
  compare:
    a: "{{ steps.read.items }}"
    against: last_time
    on: site
    fields: [brand_name, logo_url, primary_colour, palette, heading_font, body_font]
    ignore: [checked_at]
    rules:
      palette: set
      primary_colour: { as: colour, within: 3 }
      logo_url: url
    failed: "{{ item.error != null }}"   # a site that could not be read is not "changed to blank"
    keep: { in: state, history: 30 }
    gone_after: 3
- name: alert
  if:
    when: "{{ steps.drift.counts.changed > 0 }}"
    then:
      - name: tell
        email: { credential: mail, to: brand@shop.example, subject: Brand changes, text: "{{ steps.drift.summary }}" }
```

| Field | Holds |
|---|---|
| `first_run` | True on the first run: its items are kept quietly as what the next run compares with, and none is new (`report_first: true` tells them as new) |
| `new` | The items no earlier run kept |
| `changed` | Each changed item as `{key, item, before, changes, summary}`: `changes` is a list of `{field, before, after}`, `summary` the same in words |
| `unchanged` | The keys of the items alike |
| `missing` | The items not in this run's list, not gone yet, each as `{key, item, runs}`: the copy kept, and how many runs in a row it has been missing from |
| `gone` | The copies of the items missing `gone_after` runs in a row (1 unless said): told once, then forgotten |
| `failed` | Each item `failed` says could not be read, as `{key, item, error, last}`: `last` is the copy kept, which stays as it was. An item with a blank key, or a key an earlier item of the list has, is failed too |
| `counts` | How many of each: `{new, changed, unchanged, missing, gone, failed}` |
| `summary` | All of it in words: a line per changed item ("acme.com: primary colour #0B5FBF → #1A73E8; heading font Inter → Roboto"), then the new, the gone and those not read. Empty on a quiet run |

`same`, `different`, `only_in_a` and `only_in_b` are there too, as with two lists: the items alike, the changed ones
with their copy kept as `b`, the new ones and the gone ones.

**What is kept.** Each item's key fields and the fields compared - those `fields` names, or all but those `ignore`
names - so a field ignored is never kept. An item compared alike keeps the copy kept before: a colour that drifts a
little each run is compared each time with the one last told, so a drift past `within` is told. `failed` is a formula
over `item`: true (the item's `error` is the reason, when it has one), or a text saying why.

**History.** `keep: { history: 30 }` keeps each item's last 30 versions - what changed and when - with the copy (10
unless said, at most 100; 0 keeps none).

**Where it is kept.** With the workflow's state, under `compare.` and the step's name - the same on every node of a
cluster, through restarts - so renaming the step starts again with a quiet first run. The list may take up to 192 KiB
of the state: the oldest versions are left out first, and a list larger than that is refused, saying so. Or in a data
table, `keep: { table: brand_snapshots }`: one row for each item, its key in a `key` column (text) and what is kept
in a `snapshot` column (JSON), which the table must have - a row may hold up to 64 KiB, its oldest versions left out
first. *Clear* under *Kept by workflows* on the **Tables** page starts the state's list again; deleting the rows does
for a table's.

**When it is kept.** When the step runs, as `only_new` keeps its keys: a run that fails at a later step has still
moved the list on. Two runs at once never both take one change for new. A run that a crash makes run again - the
same event - compares with what it compared with the first time, so it is told the same. A test run and a preview
read what is kept, keep nothing, and say so; an installation that keeps no record values refuses the step.

## Only new

An `only_new` step passes on the items of a list that no earlier run of the workflow passed: a poll of an API that
answers the last 50 orders each time, a sheet read every hour, a feed. `key` says what tells one item from another
(`{{ item.id }}`); without it, the whole item is the key. The result is the list of new items, in their order; an
item twice in one list is passed once.

```yaml
# Each hour, the orders not handled yet.
- name: new_orders
  only_new:
    items: "{{ steps.orders.body.orders }}"
    key: "{{ item.id }}"
```

`keep` says what is new:

| `keep` | Passes | Remembers |
|---|---|---|
| `new` (the default) | Items whose key no earlier run passed; with `forget_after`, also those no run has seen for that long | The last `remember` keys (1,000 unless said, at most 10,000), the oldest forgotten first |
| `higher` | Items whose key is a number higher than any passed before | The highest |
| `later` | Items whose key is a date or a time later than any passed before (`2026-12-04`, `2026-12-04T09:30:00Z`) | The latest |

**Forgetting after a while.** `forget_after: 30d` forgets a key no run has seen for 30 days, so its item passes
again: a job ad or a listing taken down and put up again later, a customer who comes back. Seen means offered to the
step, not only passed: a listing that stays up for weeks is in every run's list, so it is not passed again every 30
days while it stays - only once it has been gone for 30 days and comes back. It is written as other times are (`45m`,
`12h`, `30d`), at least `1m` and at most `3650d`, and is counted to the minute. `remember` still caps how many keys
are kept: with `forget_after`, the key seen longest ago goes first. `keep: higher` and `later` remember only the
highest key, which is never forgotten, and refuse it.

```yaml
# Each morning, the job ads not seen in the last 30 days.
- name: new_ads
  only_new:
    items: "{{ steps.search.body.results }}"
    key: "{{ item.url }}"
    forget_after: 30d
```

A workflow given `forget_after` after it has been running does not pass again what it already remembers: those keys
count as seen by the first run with the setting, and are forgotten 30 days after it unless seen again.

**Where it is kept.** With the workflow's state - the same on every node of a cluster, through restarts - under the
step's name, or under `history: orders` when several steps should share one (and then the same `forget_after`). Each
key is kept as a short fingerprint (12 characters), never as itself; with `forget_after`, with the minute it was last
seen beside it (5 characters more). Two runs at once never both pass an item. A run that a crash makes run again - the
same event - passes again what it passed the first time, so the steps after it are not left without the items they
may not have finished; this is kept for a workflow's last 8 runs.

**Starting again.** `clear: true` forgets a history (`only_new: { clear: true, history: new_orders }`), and so does
*Clear* beside the workflow under *Kept by workflows* on the **Tables** page, with the rest of what it keeps. A test run and
a preview read what is remembered and keep nothing, and say so.

**Limits.** At most 10,000 items a run and 10,000 keys remembered; a key may not be blank. The workflow's state holds
at most 256 KiB, so 10,000 keys leave room for its other values, with `forget_after` too.

## Finding the row people meant

`match` takes what someone typed - in a chat, a search box, an order line - and finds the rows of a list it most
likely means: a product, a customer, a supplier, a place. Typos, missing accents and other names for the same thing
are allowed for. No model is asked, so the same text always finds the same rows.

```yaml
- name: found
  match:
    text: "{{ value.message }}"
    from: "{{ steps.products.rows }}"        # a list of records: a data table's rows, a SQL step's, a sheet's
    fields: [name, brand, generic, synonyms]  # compared by how alike they are
    exact: [sku, barcode]                     # match only letter for letter, and then outright
    limit: 5                                  # how many matches are given (5 unless said, at most 50)
    least: 0.4                                # the least a row scores to be a match (0.4 unless said)
    clear: { least: 0.6, ahead: 0.15 }        # when the best match is sure enough (these unless said)
```

The result:

| Field | What it holds |
|---|---|
| `matches` | The matches, the best first: each `{ row, score, field }` - the row as it is, its score from 0 to 1, and the field that gave it |
| `best` | The first of them, or nothing |
| `clear` | True when the best scores at least `clear.least` and is at least `clear.ahead` in front of the second: act on it. False: show the matches and ask which was meant |
| `none` | True when nothing matched: say so, and after two such answers hand the chat to a person |

How rows are ranked:

1. **A code typed wins outright.** A row whose `exact` field - a product code, a barcode - is the whole text, or one
   of its words, scores 1, whatever the case.
2. **Otherwise the fields are compared by how alike they are** to the text: the share of three-letter pieces they
   have in common, accents and case aside - `similarity`, the measure of PostgreSQL's `pg_trgm`.
   A row's score is its best field's. *dipirona sodica* is *Dipirona Sódica*; *paracetmol* still finds
   *Paracetamol*, with a lower score.
3. **Whole words count extra.** When every word of a field is among the words typed, or every word typed is among
   the field's, 0.2 is added (up to 1): *novalgina* scores for a row whose brand is *Novalgina* as it does not for
   *Novalginex*.
4. **Numbers must agree.** When the text holds numbers and a row's fields hold numbers, every number typed must be
   one of the row's: *dipirona 500* is never the 1 g one, and *2 litros* never the 500 ml bottle. `1,5` and `1.50`
   are the same number.

**Other names.** A field may hold a list. Keep one - `synonyms` - with what people really type for each row: brand
names, local names, common misspellings. Fill it from real chats over time: each text that found nothing, and what a
person then answered, is a name to add.

Limits: the text up to 10,000 bytes; up to 100,000 rows - and a list a formula gives is at most 1 MiB, which is
some thousands of products with a few fields each. Past that, search in the database itself (PostgreSQL's `pg_trgm`
scores the same way) and give this step what it found. A test run and a preview match as a real run does: the step
reaches nothing outside.

## Checking e-mail addresses

Before a list is mailed, imported or paid to enrich, the **Check e-mail addresses** step (`email_check`) sorts its
addresses into good, risky and bad, with the reasons - with no outside service and no model.

```yaml
- name: checked
  email_check:
    addresses: '{{ map(steps.leads.rows, email) }}'   # one address, or a list
    mail_servers: true                                 # look up each domain's mail servers in DNS (on unless false)
- name: good
  list: { items: '{{ steps.checked.results }}', filter: '{{ item.verdict = "good" }}' }
```

Each of `results`:

| Field | What it is |
|---|---|
| `address`, `normalized` | As given, and trimmed with its domain in lower case. The part before the `@` is kept as written: only the domain is the same in any case |
| `form_ok`, `reason` | Whether it has the form of an address, by a practical reading of RFC 5321 and 5322: one `@`; at most 64 characters before it, with no space, no dot at either end and no two dots together; a domain of at most 253 characters with a dot in it, its parts of at most 63 letters, digits and hyphens. A quoted part before the `@` is allowed and rare: `form_ok` with the `reason` saying so |
| `domain` | The domain as DNS takes it: an internationalized one (`bücher.example`) in its ASCII form (`xn--bcher-kva.example`) |
| `mail_servers`, `accepts_mail` | The domain's MX hosts, the preferred first, and whether it takes mail: `true`; `false` when there is no such domain, when it has neither an MX nor an address record, or when it says it takes none (a single MX of `.`, RFC 7505); empty when DNS did not answer in time or was not asked. A domain with no MX and an address of its own takes mail at that address (RFC 5321) |
| `role` | The part before the `@` is a role, not a person: `info`, `sales`, `support`, `admin`, `contact`, `hello`, `office`, `noreply`, `billing`, `jobs`, `careers`, `team`, `marketing`, `webmaster`, `postmaster` and the like, a `+tag` left off and dots, hyphens and underscores aside |
| `disposable` | The domain, or a domain it is under, is a disposable mailbox provider's, by a list that comes with OpenDuct |
| `free_mailbox` | A free mailbox provider's: gmail.com, outlook.com, hotmail.\*, live.\*, yahoo.\*, icloud.com, gmx.\*, web.de, proton.me, yandex.\*, mail.ru, aol.com and the large regional ones |
| `verdict`, `reasons` | `bad`: `form`, `no_such_domain`, `no_mail_servers`. `risky`: `role`, `disposable`, `dns_unsure`, `unusual_form`. `good` otherwise. A free mailbox is not a risk: many real customers write from one |

The step's own result has `results` and how many were `good`, `risky` and `bad`; with one address given, that
address's fields too (`steps.checked.verdict`).

- **What it cannot know:** that a mailbox exists. The step never connects to a mail server to ask (SMTP `RCPT
  TO`): servers that accept every address and greylisting make the answer unreliable, asking gets the asker's
  address blocked, and some providers forbid it. A `good` address is one worth sending a confirmation to.
- **DNS:** each domain is looked up once a step, however many addresses share it, 16 at a time, 2 seconds a lookup
  and a minute in all; what is not answered by then is `dns_unsure`, never `bad`. The system's resolver is asked.
  Mail servers are only read, never connected to. A test run looks nothing up.
- **Personal data:** an address is personal data. Only its domain goes to DNS, nothing goes to a model, and an
  installation that keeps no record values keeps none of these either. At most 10,000 addresses a step.
- **The disposable list** is the community's `disposable-email-domains` (CC0), copied into OpenDuct and refreshed
  by hand before a release: it is never fetched while OpenDuct runs, so a provider newer than the release is not
  on it.

## Date and time

A `datetime` step gives a time, written several ways. `value` is a formula giving the time - a text as
`2026-11-16T09:30:00Z` or `2026-11-16`, a number of seconds since 1970, or a time; without it, the step takes the time
it runs at. `add` and `subtract` move it (`30m`, `2h`, `7d`), `timezone` is the zone it is written in (UTC unless it
says, as `Europe/London`), and `format` writes it once more, in the `%` codes of a date format (`%d %B %Y`).

```yaml
- name: due
  datetime:
    value: "{{ value.sent }}"
    add: 7d
    timezone: Europe/London
    format: "%d %B %Y"
```

With `sent` at `2026-11-16T09:30:00Z` the step gives `iso` `2026-11-23T09:30:00Z`, `utc`, `unix` `1795426200`, `date`
`2026-11-23`, `time` `09:30:00`, `weekday` `Monday`, `timezone` and `formatted` `23 November 2026`; a later step
reads them as `steps.due.date`.

## Save with the run

A `run_data` step keeps a few values with the run - an order's number, a customer's id - and the Runs page finds runs
by them (`order=A-1` in its search). At most 10 names; shown even when a workflow hides its runs' values. See
[runs](runs.md#a-runs-own-data-save-with-the-run).

```yaml
- name: label
  run_data: { order: "{{ value.id }}", customer: "{{ value.customer_id }}" }
```

## Markdown and HTML

A `markdown` step writes a text one way or the other: `to: html` writes Markdown as HTML - CommonMark, with tables,
strikethrough (`~~old~~`) and task lists (`- [x] paid`) - and `to: markdown` writes HTML as Markdown. The result is
the text; a blank stays blank.

```yaml
# An AI step's answer, in Markdown, as the body of an e-mail.
- name: body
  markdown: { to: html, text: "{{ steps.draft.answer }}" }
```

**HTML inside Markdown** is shown as the text it is (`<b>` reads `&lt;b&gt;`), so Markdown from a form, a message or a
model cannot add a script or a form to a page. `raw_html: keep` keeps it, for Markdown of one's own making. A link or
a picture whose address would run a script (`javascript:`, `vbscript:`, `data:`) gets `#` instead, either way.

```yaml
# A web form's message, sent on to a model in fewer tokens than its HTML.
- name: message
  markdown: { to: markdown, text: "{{ value.body_html }}" }
```

**HTML as Markdown** keeps what a reader sees: headings, paragraphs, lists, quotes, code, tables, links and
pictures, bold and italics. Scripts, styles and hidden parts are left out; links are kept as they are written.

**Limits.** A text of at most 2 MiB.

## JSON Web Tokens

A `jwt` step signs a token with a key a credential holds, checks a token that came in, or reads one. The credential
is of kind `jwt`: a `secret` shared with the other side (HS256, HS384, HS512), or a `private_key` to sign with and a
`public_key` to check with (PEM: RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384, EdDSA). A check with only the
private key uses its own public half. The secret and the private key are sealed as every credential's secrets are.

```yaml
# A token for a partner's API, lasting 15 minutes: the next step sends it as Authorization: Bearer.
- name: token
  jwt:
    action: sign
    credential: partner-key
    algorithm: RS256
    claims: { iss: shop.example, sub: "{{ value.account }}", aud: api.partner.example }
    header: { kid: key-2026 }
    expires_in: 15m
```

`sign` gives `token`, `header` and `claims`. `iat` is now unless the claims say; `expires_in` sets `exp`. The header
holds `alg` and `typ` and any field given (`kid`); its `alg` is always the step's.

```yaml
# A webhook's caller sends a token: is it ours, for us, and still good?
- name: caller
  jwt:
    action: verify
    credential: partner-key
    algorithm: RS256
    token: "{{ value.headers.authorization }}"
    issuer: api.partner.example
    audience: shop.example
- name: only_ours
  where: "{{ steps.caller.valid }}"
```

`verify` gives `valid`, `reason` (when it is not), `header` and `claims`. A token is taken only when its header names
the step's algorithm (never `none`), its signature matches the key, it has not expired (`exp`) and is valid already
(`nbf`) - with `leeway` (60s, at most 10m) for clocks that differ - and its `iss` and `aud` are the ones the step names,
when it names them. A token that is not to be taken is `valid: false`, not a failed step, so a branch can answer it;
a credential of the wrong kind, or a key that is not one for the algorithm, fails the step. `Bearer ` before a token
is left out.

`decode` gives a token's `header` and `claims` and checks nothing: for reading which key signed it (`kid`) before
checking, never for trusting what it says.

**Test runs.** A test run reads no secret: `sign` gives a token with a stand-in signature, and `verify` gives
`valid: null` - unless the credential holds a public key, which is no secret, and then it checks. Each says so in the
step's record.

**Limits.** A token, or its header and claims, of at most 16 KiB; `expires_in` of at most 366 days; RSA keys of 2048
to 8192 bits when checking.
