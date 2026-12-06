# changedetection.io

Your [changedetection.io](https://changedetection.io): the pages it watches with their last check, change, error
and price, what changed on a page or across many in a period, a page added or checked again, and a run for each page
that changes.

## Source

Written by hand from its OpenAPI description, `docs/api-spec.yaml` in `github.com/dgtlmoon/changedetection.io`
(version 0.1.9, read on 2026-12-04; also published at <https://changedetection.io/docs/api_v1/index.html>), and its
API handlers (`changedetectionio/api/Watch.py`) for what a refusal looks like. Labels and descriptions are our own
words.

## Signing in

The address of your changedetection.io with `/api/v1` (`http://changedetection.lan:5000/api/v1`) and its API key,
from **Settings → API**.

## Actions

- **List the watched pages** (`list_watches`): every page (of a `tag`, or only those whose last check failed), in no
  set order: `uuid`, `url`, `link`, `title`, `page_title`, `tags`, `paused`, `last_checked`, `last_changed` (seconds
  since 1970), `last_error`, and for a price watch `processor_state_restock_diff` (`in_stock`, `price`, `currency`,
  `last_price`).
- **A watched page** (`get_watch`): one page by its uuid.
- **What changed on a page** (`get_difference`): the difference between two checks (the one before and the latest
  unless said) as text, lines marked `(added)` and `(removed)`; or `html`, `htmlcolor`, `markdown`.
- **Changes in a period** (`list_changes`): every page that changed between `from` and `to` (of a `tag`, or all),
  newest first, each with its unified `diff`.
- **Watch a page** (`add_watch`): a page's address, title, tag, how often; with `price_watch` its price and stock are
  followed, with an alert below `price_below`.
- **Check a page now** (`recheck`).

## Triggers

- **A page changed** (`page_changed`): every 5 minutes, each page (of a `tag`, or all) whose `last_changed` moved on
  since it was last seen. Pages changed before the workflow was turned on start nothing.

changedetection.io can also call a workflow itself as it finds a change: give the page (or a tag, or all pages) the
notification address `posts://<studio>/hooks/<address>?+X-Openduct-Token=<token>` and a body in JSON with its
tokens - `{"url": "{{watch_url}}", "title": "{{watch_title}}", "price": "{{restock.price}}"}` - and a workflow with a
webhook trigger gets each change (see the template that sends price drops to ntfy).

## Not done

Changing or removing a watch, pausing and muting, snapshots and history, tags, notification addresses, search,
import, system information.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a price watch listed and read, an
unknown uuid (refused), a page's difference, the changes of a period, a price watch added, a page checked now, and the
trigger's run for a changed page.io.

```sh
openduct app check apps/changedetection --bar 80
openduct app test apps/changedetection
```
