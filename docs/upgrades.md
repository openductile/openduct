# Upgrading a cluster

A cluster is upgraded one broker at a time, with clients producing and consuming throughout, and can be rolled
back the same way. Two things make that safe: every format OpenDuct keeps or sends says its version, and new
behaviour waits until every broker can handle it.

## One broker at a time

1. Stop one broker (SIGTERM: it hands over the partitions it leads, then finishes what is in flight).
2. Start it again with the new release, same workspace or data directory, same settings.
3. Wait until `openduct health --ready` exits 0 on it - it has joined the cluster and caught up - then the next
   broker. `openduct cluster status` shows it holding and leading its share again once its partitions are handed
   back.

While brokers of two releases run side by side, they speak the newest protocol both know: a release speaks its
own protocol between brokers and the one of the release before it. Two releases apart do not talk - upgrade
through each release in turn.

A single node is upgraded the same way; back it up first (`openduct backup`, [backup and restore](backup.md)), so
the release before can be put back with what it kept. To have nothing start during it, hold new runs first and wait until nothing
is running; what comes in meanwhile is kept and runs once runs are released (see
[holding runs](studio/installation.md#an-upgrade-without-losing-anything)).

## Feature levels

Each release supports a **feature level**. Every broker registers its release and level with the cluster when it
starts, and the cluster moves to a new level only once **every** broker supports it. A behaviour new in a release -
a new kind of log entry, a new message between brokers, a newer file format - starts only at its level, so a
broker still on the release before never receives anything it cannot read.

The level never goes down. A broker whose release is older than the level in use:

- is refused by every other broker at every connection, so it is sent nothing;
- serves nothing itself: requests to it are answered "upgrade this broker".

So a rollback is possible while the cluster has not moved to the new level - that is, until the last broker is
upgraded. After that, roll forward.

| Level | What starts at it |
|---|---|
| 1 | Everything up to the first release. |
| 2 | A topic's own settings beside `retention.ms` (`retention.bytes`, `max.message.bytes`, `message.timestamp.type`, `min.insync.replicas`). Until the last broker is upgraded, setting one answers `INVALID_CONFIG` and nothing changes. |
| 3 | Log compaction: `cleanup.policy` with `compact`, `delete.retention.ms`, `min.compaction.lag.ms`; and `segment.ms` closing segments by time. |
| 4 | Transactions: a partition's log holds a transaction's records and its commit and abort markers. |

## Formats on disk

| What | Where | Format |
|---|---|---|
| Partition segments | `partitions/.../store/live-*/<offset>.log` | Kafka record batches in checksummed frames |
| Replicated logs | `controller/raft/`, `partitions/.../raft/` | each entry's first byte is its format; the active segment has zeros prepared past its entries (cut back on every start) |
| Votes, commit and purge marks | `.../raft/vote`, `committed`, `purged` | JSON with `format` |
| Snapshots | `.../snapshots/snap-*/snapshot.json`, `state.json`, `producers.json`, `tiered.json` | JSON with `format` |
| The broker's identity | `broker.json` | JSON with `format` |

A release reads every format of the release before it; a file of a newer format is refused with "written by a
newer OpenDuct" rather than misread. A release writes a newer format only once the cluster's feature level allows
it, so the release before can read everything while a rollback is still possible.

## Workflows that behave differently

### A write that may have arrived is not tried again (Unreleased)

Before, `retry: {attempts, wait}` tried a step again after any error but a credential that was missing or refused,
a timeout included. A `POST` whose answer was lost on the way back - the post was made, the answer never came - was
then sent again, and a service that ignores the key OpenDuct sends posted it twice.

Now a step whose request changes something (`POST`, `PATCH`, or an app's action marked `write: true`) and may have
arrived (sent whole, then no answer in time, a connection reset or closed, an answer cut off, a 500, a 502, a 504 or
an unknown 5xx) is not tried again. It fails at once, and its error ends with *the request was sent and may have
arrived, so it was not sent again* ([a write is never repeated blindly](studio/runs.md#a-write-is-never-repeated-blindly)).
These are tried again as before:

- a request never sent: a name that does not resolve, a connection refused, a TLS handshake that failed;
- an answer a next try can mend, a 429 and a 503 among them;
- a `GET`, `HEAD`, `OPTIONS`, `PUT` or `DELETE`, an app's action not marked as a write, and a model asked;
- an app's write whose service honours the key OpenDuct sends, as its app now says: Stripe, Mollie, Chargebee,
  PayPal's orders, PrintNode's print jobs, Resend's emails, Loops' transactional emails and events, Zendesk's new
  tickets, and Xero's `POST`s ([apps](apps.md#a-service-that-honours-a-requests-key));
- a step that says a repeat does no harm: `retry: {attempts: 3, wait: 10s, after_may_have_arrived: true}`.

**What to check.** A step whose `POST` only reads or works something out - a search, a transcription, a
conversion, a model asked through an HTTP step - is no longer tried again after a timeout. Where sending it twice
does no harm, add `after_may_have_arrived: true` to its `retry`. A workflow that reads `steps.<name>.error` after
`on_error: continue` can now read `steps.<name>.error_kind` too.

**Templates.** 825 steps in 518 of the templates in `templates/` set `retry` on a request that changes something.
Most post a message (Slack, Telegram, Teams, ntfy, Discord), create or change a record (HubSpot, Notion, Airtable,
Jira, Shopify) or send a text (Twilio, WhatsApp). 24 of them use an action whose service honours the key and are
tried again as before. The rest now fail at once when the post may have arrived, rather than post it twice. 72 are
HTTP `POST`s; about half of those only read or convert (OCR, transcription, scraping, a model asked).

**Run again.** Running records again from CatchErr asks first when a record's failed step may have arrived. The API
(`POST /api/workflows/<id>/failed/run`) answers 409, and runs nothing, unless it says
`"confirm_may_send_twice": true`.

**Mixed releases.** A history, a journal or a record set aside by this release carries the new fields
(`error_kind`, `error_status`, `may_send_twice`) and the headers `openduct-error-kind` and
`openduct-may-send-twice`. The release before reads past them. A record set aside before the upgrade carries no
kind: it shows as `failed`, and is run again without asking.
