# Facebook Custom Audiences

Customer-list audiences in a [Meta](https://www.facebook.com/business) ad account - people from your own records
(paying customers, members) that ads can be shown to, or kept from: listed, added, and people put in or taken out by
the SHA-256 hashes of their emails and phones, never the addresses themselves.

## Source

Written by hand from Meta's Marketing API pages, Graph API **v27.0** (the version Meta's Custom Audiences guide uses),
read on 2026-12-04: the [Custom Audiences guide](https://developers.facebook.com/docs/marketing-api/audiences/guides/custom-audiences),
the [Custom Audience](https://developers.facebook.com/docs/marketing-api/reference/custom-audience/) and
[users](https://developers.facebook.com/docs/marketing-api/reference/custom-audience/users/) references, the ad
account's [customaudiences](https://developers.facebook.com/docs/marketing-api/reference/ad-account/customaudiences/)
edge, and the [permissions](https://developers.facebook.com/docs/permissions/) and
[access levels](https://developers.facebook.com/docs/graph-api/overview/access-levels/) pages. Labels and descriptions
are our own words.

## Signing in

**A system user's access token and an ad account** (`facebook_custom_audiences`). In Meta's Business settings, make a
Business app (developers.facebook.com), add a **system user**, give it the ad account, and **Generate new token** for
the app with the `ads_management` permission. Give the ad account's id (the number after `act_`); the Graph API version
can be left as it is (`v27.0`). The ad account must have accepted Meta's Custom Audience terms (Ads Manager asks once),
or Meta refuses with "Custom Audience Terms Not Accepted".

**Meta's review.** `ads_management` with Standard Access - what a new Business app has - works only for people with a
role on the app: a business sending its own customers to its own ad account through its own app and system user. To
offer this to other businesses (their ad accounts, through one app), the app needs **Advanced Access** to
`ads_management`, which takes Meta's **App Review** (with screencasts of the use) and **Business Verification**.

## Actions

- **List audiences** (`list_audiences`): each with its id, name, kind (`subtype`), about how many people it matches
  (`approximate_count_lower_bound` and `_upper_bound`), and `operation_status` and `delivery_status`.
- **Add a customer-list audience** (`create_audience`): empty, with where the people come from (from them, the
  default).
- **Put people in an audience** (`add_people`, the default) and **Take people out of an audience** (`remove_people`):
  `people` is a list of `{ email_sha256, phone_sha256 }`, each a SHA-256 hash in lower-case hex, up to 10,000 a time.
  Meta matches on the hash of the email trimmed and in lower case, and of the phone as digits only with its country
  code (`+49 151 0000000` → `491510000000`). The hashes are worked out in the workflow before this step:
  `sha256(Lower(Trim(email)))`, `sha256(regex_replace(phone, "[^0-9]", ""))`. Anything that is not a 64-character hash
  is left out, so a plain address is never sent. The answer says how many were received and how many were not valid.
  Meta takes up to 24 hours to apply changes.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Uploads over 10,000 people in one session, other identifiers (names, birthdays, mobile ad ids), website and
  engagement audiences, lookalikes, sharing, and deleting audiences.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - two customers put in by their
hashes with a plain email left out, one taken out, the audiences listed, one added, and Meta's refusal when the terms
are not accepted.

```sh
openduct app check apps/facebook_custom_audiences --bar 80
openduct app test apps/facebook_custom_audiences
```
