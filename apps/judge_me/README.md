# Judge.me

[Judge.me](https://judge.me) collects product and store reviews for online shops: reviews read, counted, published
or hidden, and answered - in public under the review, or by a private email - and the reviewers who wrote them.

## Source

Written by hand from Judge.me's API description, <https://judge.me/api/docs.yaml> (the reference at
<https://judge.me/api/docs>), read on 2026-12-04: the private API key in `X-Api-Token` with `shop_domain` in the
query, Reviews, Reviewers, Replies, Private replies, Shops and the `{error}` refusal. Labels and descriptions are
our own words.

## Signing in

**A private API key** (`judge_me`): Judge.me's *Settings → Integrations → View API tokens*, with the shop's domain
(such as `your-shop.myshopify.com`).

## Actions

- **List reviews** (`list_reviews`), **Get a review** (`get_review`) and **Count reviews** (`count_reviews`): the
  store's, or one product's or reviewer's, or of one rating.
- **Find a reviewer** (`find_reviewer`, by email or the shop's customer id) and **Get a reviewer** (`get_reviewer`).
- **Publish or hide a review** (`set_review_visibility`): `ok` or `spam`, or archived. Judge.me does not let a
  review's words be changed.
- **Reply to a review in public** (`reply_to_review`) and **by private email** (`reply_privately`).
- **Get the shop's details** (`get_shop`).

## Triggers

- **A new review** (`new_review`): the newest 100 reviews asked for every 15 minutes, each new one once; the first
  poll notes what is there and runs nothing.

## Not done

Review requests: Judge.me's API has no call that sends one - Judge.me sends them itself after fulfilment, or a
workflow sends its own email. Also not done: creating reviews (that is the shop's public form), widgets, products and
orders, reviewer updates and data requests, and webhooks (Judge.me's webhook pages show no signature a shop's own
key could check).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, the trigger and a
refusal. The answers of `count_reviews`, `get_shop` and the replies are not described in Judge.me's description: the
ones recorded are a guess at their shape.me shop.

```sh
openduct app check apps/judge_me --bar 80
openduct app test apps/judge_me
```
