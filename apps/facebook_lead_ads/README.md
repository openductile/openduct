# Facebook Lead Ads

The leads your lead ads on Facebook and Instagram collect: each new one as it comes in (a webhook from Meta, checked
against your app's secret), read with every answer, and the leads of a form or an ad. Graph API v27.0.

## Source

Written by hand from Meta's Marketing API documentation (read 2026-12-04, Graph API v27.0): Lead Ads - Retrieving
Leads and Meta Webhooks for Lead Ads (both updated 2026-05-21), Lead Ads (App Review), Graph API Access Levels,
Webhooks Getting Started, the Ad Leads reference and the Pages API overview (Page access tokens). Labels are our own
words.

## Signing in

The way a business signs in for its own Page: a **system user** of its business portfolio, and the Page's token.

1. In Meta for Developers, make an app of the Business type owned by your business portfolio.
2. In Meta Business Suite, **Settings > Users > System users**: add a system user, give it the Page (with leads
   access) and the app, and **Generate new token** for the app with `leads_retrieval`, `pages_manage_metadata`,
   `pages_show_list`, `pages_read_engagement`, `pages_manage_ads` and `ads_management`.
3. With that token, ask for your Pages and their tokens (`GET /me/accounts`, in the Graph API Explorer): the Page's
   `access_token` is the credential's **access token**. Meta's lead ads guide asks for a long-lived Page token, so
   leads can be read without it running out.
4. **App secret** (App settings > Basic) and a **verify token** of your own: only for the trigger.
5. **Graph API version**: v27.0 when empty.

### Meta's App Review

- A permission with **Standard Access** (every app has it) can be granted only by people with a role on the app.
- **Advanced Access** - for anyone else's Page - needs Business Verification and App Review for each permission:
  `leads_retrieval`, `pages_manage_metadata`, `pages_show_list`, `pages_read_engagement`, `pages_manage_ads` and
  `ads_management`.
- Meta's Lead Ads guide also says an app reading lead data must go through App Review with `leads_retrieval` and
  `pages_manage_ads`, then Business Verification: plan for it before going live.

## Actions

- **Read a lead** (`get_lead`, the default): every answer as `answers` (a list of `name` and `value`) and the raw
  `field_data`; when the form keeps Meta's own field names, `email`, `phone_number`, `full_name`, `first_name` and
  `last_name` by themselves (a form with field ids of its own gives them under those names in `answers` only).
- **List the leads of a form or an ad** (`list_leads`): every page; `after` keeps only leads sent after a time.
- **Send a Page's new leads to the app** (`install_on_page`): installs the app on the Page for its `leadgen` news -
  once per Page, with the Page's own token.

## Triggers

- **A new lead** (`new_lead`): each lead, with its `leadgen_id`, `page_id`, `form_id`, `ad_id` and `created_time` -
  the answers are not in it: read them with Read a lead. In the app's **Webhooks** settings choose **Page**, give the
  workflow's address as the callback URL and the credential's verify token, subscribe to **leadgen**, then install
  the app on the Page. Deliveries not signed with the app's secret are refused; other Page news starts no run. A
  delivery's first ten Pages are read (one business's Pages each come in an entry of their own).
- Meta's **Lead Ads Testing Tool** (developers.facebook.com/tools/lead-ads-testing) sends a test lead; it does not
  work while the app is in development mode.

## Not done

- Making lead forms, test leads, the CSV export and custom disclaimer answers.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a lead read, a form's leads over
two pages, the app installed on a Page, a token without `leads_retrieval` refused, and the webhook: Meta's check
answered, a wrong verify token refused, two leads in one delivery, a forged delivery refused and other Page news passed.

```sh
openduct app check apps/facebook_lead_ads --bar 80
openduct app test apps/facebook_lead_ads
```
