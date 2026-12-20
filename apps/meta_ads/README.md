# Meta Ads

Facebook and Instagram advertising through Meta's Marketing API: campaigns, ad sets and ads listed, their results
read (spend, impressions, reach, clicks, costs, actions), and an ad set paused or resumed.

## Source

Written by hand from Meta's Marketing API reference, <https://developers.facebook.com/docs/marketing-api/reference/>,
read on 2026-12-19: the edges Ad Account Campaigns, Ad Account Adsets, Ad Account Ads, Ad Campaign Group Adsets,
Ad Campaign Group Ads, Ad Set Ads and Ad Campaign Group Insights; the nodes Campaign, Ad Set and Ad; the Insights
guide and Authorization; and the Graph API's Overview, Paginated Results and Handling Errors. Labels and
descriptions are our own words (Meta Platform Terms).

## Signing in

**An access token** of an app of your own at Meta for Developers, with the `ads_read` permission to list and read,
and `ads_management` to pause and resume. Standard access is enough for an ad account of your own; other people's
accounts need advanced access. With it, **the ad account's id**: the number after `act_` in Ads Manager. The token
goes in each request's address as `access_token`, as Meta's reference shows it.

## Actions

- **List campaigns** (`list_campaigns`, the default), **List ad sets** (`list_adsets`: the account's, or one
  campaign's) and **List ads** (`list_ads`: the account's, one campaign's or one ad set's). Without
  `effective_status`, archived and deleted ones are left out; with it (one status or a list), only those.
  Budgets are in the account currency's smallest unit, as text.
- **Get campaign insights**, **Get ad set insights**, **Get ad insights** (`get_campaign_insights`,
  `get_adset_insights`, `get_ad_insights`): between `date_from` and `date_to` (both), or a `date_preset`
  (`last_7d`, `this_month`...), the last 30 days otherwise; `breakdowns` such as `age,gender` gives a record for
  each. Numbers come as text (`"412.37"`); `actions` lists each action type with its count.
- **Pause an ad set** (`pause_adset`) and **Resume an ad set** (`resume_adset`): a POST to the ad set with `status`
  `PAUSED` or `ACTIVE`. Paused, its active ads stop (effective status `ADSET_PAUSED`).

## Limits

- Lists are read 100 at a time by cursor, up to 10 pages.
- Meta throttles by ad account and by app (error codes 4, 17 and 80004), answered as refusals in Meta's words.
- The version is in the address (`v27.0`); Meta retires versions, and an old one is refused (error 2635).

## Not done

Signing in at Meta (a token is pasted), campaigns, ad sets and ads created or changed beyond an ad set's status,
budgets changed, creatives, audiences, account-level insights, asynchronous insight reports, and leads.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (2026-12-19): `tests/`, with made-up data - each action, campaigns over two
cursor pages, and a refusal whose body is the Graph API guide's own example error. Two things the reference leaves open and no
live account has settled:

- The Ad Set page's parameter table says of `status` that statuses other than `ACTIVE` and `PAUSED` "can be used
  for update" and what `PAUSED` does, and its update examples post to `/<AD_SET_ID>`; but its one example that
  pauses sends `campaign_status=PAUSED`, a name its tables do not list. The app sends `status`.
- That page gives no return type for an update; the recorded answer `{success: true}` is the Campaign page's.

```sh
openduct app check apps/meta_ads --bar 80
openduct app test apps/meta_ads
```
