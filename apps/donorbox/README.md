# Donorbox

Donations, donors, recurring plans and campaigns in [Donorbox](https://donorbox.org), the online fundraising forms
for nonprofits, and each new donation as it comes in.

## Source

Written by hand from Donorbox's API guide, <https://github.com/donorbox/donorbox-api> (its README), and its help
articles on custom webhooks and their signature (<https://donorbox.zendesk.com/hc/en-us/articles/4733681068820> and
`/17982194843028`), read on 2026-12-04: basic sign-in with the organisation's login email and the API key,
`GET /api/v1/donations`, `/donors`, `/plans` and `/campaigns` with their filters, `order`, `page` and `per_page` (at
most 100). Donorbox's API reads only. Labels and descriptions are our own words.

## Signing in

**The login email and an API key**: Donorbox's API is a paid add-on on its Standard plan (included in Pro and
Premium). In Donorbox, **Add-ons** → the API add-on → turn it on, then **Set new API Key**; the key is shown once.
The credential takes the organisation's Donorbox login email and that key.

## Actions

- **List donations** (`list_donations`): newest first, by the donor's email or id, by date and by campaign; each with
  its `donor` (`first_name`, `last_name`, `email`, address), `amount` (text, such as `"50.0"`), `currency`,
  `campaign`, `designation`, `recurring`, `join_mailing_list` and the answers to the form's `questions`; up to 1,000.
- **Get a donation** (`get_donation`): one by its id.
- **Find donors** (`find_donors`): by email, name or id, each with `donations_count`, `last_donation_at` and `total`
  by currency.
- **List recurring plans** (`list_plans`): by donor, campaign or start date, each with `type` (`monthly`, ...),
  `amount`, `status` and `next_donation_date`.
- **List campaigns** (`list_campaigns`): each one's goal, total raised and number of donations.

## Triggers

- **A new donation** (`new_donation`): asked for every five minutes (donations dated in the two days before each
  poll, newest first; each runs once). The run's value is the donation, with its donor. Donorbox's own webhooks are
  set up in its pages and signed with a header that holds the time and the signature without names, which a trigger
  cannot read, so new donations are asked for instead.

## Not done

- Events, tickets and ticket purchases, the amount filter, and Donorbox's webhooks (above).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - donations over two pages, one read
by id, a donor found by email, a monthly plan, the campaigns, a wrong key refused, and new donations asked for.

```sh
openduct app check apps/donorbox --bar 80
openduct app test apps/donorbox
```
