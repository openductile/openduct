# Tapfiliate

Affiliate programs in [Tapfiliate](https://tapfiliate.com): affiliates and the programs they are in, the sales they
brought in (conversions), their commissions, the customers they referred, and what they are owed.

Hosts, paths and fields come from Tapfiliate's own API description,
<https://developers.tapfiliate.com/api-reference/openapi.json> (REST API 1.6, fetched 2026-11-28). It states no
licence, so its wording is not reused: the labels and descriptions here are our own. Made with
`openduct app from-openapi --choose` and finished by hand. The vendor's API reference:
<https://developers.tapfiliate.com/api-reference/introduction>.

## Signing in

- **An API key** (`tapfiliate`): in Tapfiliate, open your profile settings and copy the API key. It goes on each
  request as the `X-Api-Key` header. The key acts with its user's permissions: approving and disapproving
  commissions needs the **Approve commissions** permission, recording payments **Manage payouts**.

## Actions

- Affiliates: **List affiliates** (`list_affiliates`), **Look up an affiliate** (`get_affiliate`), **Add an
  affiliate** (`create_affiliate`), **Put an affiliate in a group** (`set_affiliate_group`).
- Programs: **List programs** (`list_programs`), **List a program's affiliates** (`list_program_affiliates`), **Add an
  affiliate to a program** (`add_affiliate_to_program`), **Approve an affiliate for a program**
  (`approve_affiliate`), **Disapprove an affiliate for a program** (`disapprove_affiliate`).
- Conversions: **List conversions** (`list_conversions`), **Look up a conversion** (`get_conversion`), **Record a
  conversion** (`create_conversion`), **Change a conversion** (`update_conversion`), **Add a commission to a
  conversion** (`add_commission`).
- Commissions: **List commissions** (`list_commissions`), **Look up a commission** (`get_commission`), **Approve a
  commission** (`approve_commission`), **Disapprove a commission** (`disapprove_commission`).
- Customers: **List customers** (`list_customers`), **Look up a customer** (`get_customer`), **Add a customer**
  (`create_customer`), **Cancel a customer** (`cancel_customer`).
- Money: **List what affiliates are owed** (`list_balances`), **List payments** (`list_payments`), **Record a payment
  to an affiliate** (`create_payment`).

Lists come 25 to a page and are read page after page by the `Link` header, up to 1,000 records a step.

## Triggers

- **A new conversion** (`new_conversion`), **A new affiliate** (`new_affiliate`), **A new customer**
  (`new_customer`): each asked for every five minutes; Tapfiliate lists the newest first.

## Not done

- Tapfiliate's own webhooks ("Triggers" in its dashboard) are set up by hand there and carry no signature or secret
  OpenDuct could check, so the triggers poll instead.
- **Put an affiliate in a group** and **Change a conversion**: the description shows no answer body, so the step's
  result says only that it was done.
- Left out of the description's 78 operations: meta data by key, notes, payout methods, parents (MLM), affiliate
  groups and prospects, clicks, deleting, and a program's commission types, levels and bonuses.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the description's requests and answers (`tests/`), the refusals in the words the vendor's
Errors page gives ("Authentication Failed.", "Group not found", "Duplicate conversion. There is already a conversion for
External id '…'"), with made-up people on reserved domains.

```sh
openduct app check apps/tapfiliate
openduct app test apps/tapfiliate
```
