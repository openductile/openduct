# Memberstack

Members of a [Memberstack](https://www.memberstack.com) site: listed, found by email, added and changed, free plans
given and taken back, and members whose plans change as a trigger.

## Source

Written by hand from Memberstack's Admin REST API pages,
<https://developers.memberstack.com/admin-rest-api/quick-start> and
<https://developers.memberstack.com/admin-rest-api/member-actions>, and its webhook page, read as markdown on
2026-12-04. Labels and descriptions are our own words.

## Signing in

**A secret key** (`memberstack`): in the Memberstack dashboard, **Dev Tools**: `sk_sb_...` works on the site's test
mode (up to 50 test members), `sk_...` on its live members. The key reaches every member of the site: keep it to
workflows that need it.

## Actions

- **List members** (`list_members`): every member, oldest first (or `DESC`, newest first), each with `auth.email`,
  `customFields`, `metaData` and `planConnections` (each plan's `planId`, `planName`, `type` and `status`); every page.
- **Get a member** (`get_member`, the default): by id (`mem_...`) or email; null when there is none.
- **Add a member** (`create_member`): email, password (left out for a site that signs in without one), free plans,
  custom fields by key.
- **Change a member** (`update_member`): email, the custom fields given (the others stay), email verified.
- **Give a free plan** (`add_free_plan`) and **Take back a free plan** (`remove_free_plan`). Paid plans are bought by
  the member at checkout and cannot be given here.

A plan's `status` is `ACTIVE`, `TRIALING`, `REQUIRES_PAYMENT`, `REQUIRES_AUTHENTICATION` or `CANCELED`; only `ACTIVE`
and `TRIALING` let the member use it. A plan set to end at the end of its period stays `ACTIVE` until then.

## Triggers

- **A new member, or a member's plans changed** (`member_changed`): every member is listed every 10 minutes; a member
  not seen before, or whose plans or their statuses changed, runs once, with `email`, `customFields`,
  `planConnections`, and `has_access` (the ids of the plans they may use now). The first poll notes the members there
  are and runs nothing. Sites of more than 5,000 members are listed only in part.

## Not done

- **Memberstack's webhooks.** They are signed the Svix way: over the message id header, its time and the body.
  OpenDuct's webhook triggers sign over the body, a time, the address and the method, not another header's value: the
  trigger polls instead.
- Deleting members, member JSON, teams, data tables, and paid plans' checkout.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - members over two pages, a member
by email and none, a member added and changed, a free plan given and taken back, a paid plan refused, and a cancelled
plan through the trigger.

```sh
openduct app check apps/memberstack --bar 80
openduct app test apps/memberstack
```
