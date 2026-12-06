# Data steps: merge, compare, only new, save with the run, Markdown, tokens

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

**Limits.** At most 10,000 records in each list, 10 fields to match on and 200 fields named.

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
| `new` (the default) | Items whose key no earlier run passed | The last `remember` keys (1,000 unless said, at most 10,000), the oldest forgotten first |
| `higher` | Items whose key is a number higher than any passed before | The highest |
| `later` | Items whose key is a date or a time later than any passed before (`2026-12-04`, `2026-12-04T09:30:00Z`) | The latest |

**Where it is kept.** With the workflow's state - the same on every node of a cluster, through restarts - under the
step's name, or under `history: orders` when several steps should share one. Each key is kept as a short fingerprint
(12 characters), never as itself. Two runs at once never both pass an item. A run that a crash makes run again - the
same event - passes again what it passed the first time, so the steps after it are not left without the items they
may not have finished; this is kept for a workflow's last 8 runs.

**Starting again.** `clear: true` forgets a history (`only_new: { clear: true, history: new_orders }`), and so does
*Clear* beside the workflow under *Kept by workflows* on the **Tables** page, with the rest of what it keeps. A test run and
a preview read what is remembered and keep nothing, and say so.

**Limits.** At most 10,000 items a run and 10,000 keys remembered; a key may not be blank. The workflow's state holds
at most 256 KiB, so 10,000 keys leave room for its other values.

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
