# Instantly

Cold email campaigns in [Instantly](https://instantly.ai): their leads, the replies in the inbox (Unibox), the sending
accounts and the block list.

Hosts, paths and fields come from Instantly's own API description, <https://api.instantly.ai/openapi/api_v2.json>
(API v2, version 2.0.0, OpenAPI 3.1; fetched 2026-11-28), and, for the trigger, from its guide to webhook events,
<https://developer.instantly.ai/guides/webhook-events> (read 2026-11-28). They state no licence, so their wording is
not reused: the labels and descriptions here are our own. Written by hand. The vendor's API reference:
<https://developer.instantly.ai>.

## Signing in

- **An API key** (`instantly`): an API v2 key of the workspace, made with the scopes the actions need (campaigns,
  leads, emails, accounts, block list entries, webhooks - or all). It goes as a bearer token.

## Actions

- Campaigns: **List campaigns** (`list_campaigns`), **Look up a campaign** (`get_campaign`), **Start a campaign**
  (`activate_campaign`), **Pause a campaign** (`pause_campaign`), **Look up campaigns' figures**
  (`get_campaign_analytics`).
- Leads: **Add a lead** (`create_lead`), **Add several leads** (`add_leads`), **Find leads** (`list_leads`), **Look up
  a lead** (`get_lead`), **Change a lead** (`update_lead`), **Delete a lead** (`delete_lead`), **Mark a lead's
  interest** (`update_lead_interest_status`), **Move leads** (`move_leads`), **List lead lists** (`list_lead_lists`),
  **Add a lead list** (`create_lead_list`).
- Inbox: **List emails** (`list_emails`), **Look up an email** (`get_email`), **Reply to an email**
  (`reply_to_email`), **Count unread emails** (`count_unread_emails`), **Mark a conversation as read**
  (`mark_thread_as_read`).
- Sending accounts: **List sending accounts** (`list_accounts`), **Look up a sending account** (`get_account`),
  **Pause a sending account** (`pause_account`), **Resume a sending account** (`resume_account`).
- **Add to the block list** (`add_to_block_list`).

Instantly gives statuses as numbers. A campaign: 0 draft, 1 active, 2 paused, 3 completed, 4 running subsequences,
-1 accounts unhealthy, -2 bounce protect, -99 account suspended. A lead: 1 active, 2 paused, 3 completed, -1 bounced,
-2 unsubscribed, -3 skipped. A lead's interest: 1 interested, 2 meeting booked, 3 meeting completed, 4 won, 0 out of
office, -1 not interested, -2 wrong person, -3 lost, -4 no show.

## Triggers

- **Something happens in a campaign** (`campaign_event`): a reply received, unless another event is named
  (`email_sent`, `email_opened`, `email_link_clicked`, `email_bounced`, `lead_unsubscribed`, `lead_interested`...,
  or `all_events`), in every campaign or one. Turning the workflow on adds a webhook to the workspace
  (`POST /api/v2/webhooks`) and turning it off removes it. Instantly does not sign its deliveries; it sends the
  headers a webhook is made with, so the webhook is made with a header `X-OpenDuct-Token` holding a secret of the
  workflow's own, and a delivery without it is refused. A run gets the event as sent: `event_type`, `timestamp`,
  `campaign_id`, `campaign_name`, `lead_email`, `email_account`, and for a reply `reply_subject`, `reply_text`,
  `reply_html` and `email_id` (what **Reply to an email** takes).

## Not done

- Instantly's events carry no id of their own; two deliveries of the same event type, time, lead and campaign are
  taken as one.
- Writing campaigns and their sequences, subsequences, adding sending accounts, warm-up, inbox placement tests,
  tags, lead labels, enrichment and lead search, the AI agents, the automation workflows, and the newer email
  marketing part of the API (`/lifecycle/...`: contacts, broadcasts, journeys).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains. The words of the recorded refusals are made up in the shape the description gives. The registration recording
does not pin the request's body, since the secret in it is made anew each time.

```sh
openduct app check apps/instantly --bar 80
openduct app test apps/instantly
```
