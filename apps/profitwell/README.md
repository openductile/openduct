# ProfitWell

Subscription numbers in [ProfitWell Metrics](https://www.paddle.com/profitwell-metrics) (now part of Paddle):
recurring revenue, customers and churn by month and by day, the customers behind them, and subscriptions that are
billed outside the connected billing system.

Hosts, paths and fields come from the vendor's own API reference, "ProfitWell API v2",
<https://profitwellapiv2.docs.apiary.io/> (its API Blueprint read 2026-11-28). It states no licence, so its wording
is not reused: the labels and descriptions here are our own. Written by hand. This API is ProfitWell's own, at
`api.profitwell.com`; it is not Paddle Billing's API.

## Signing in

- **A private API token** (`profitwell`): in ProfitWell, **Account Settings → Integrations → ProfitWell API**, copy
  the private token. It goes on each request as the `Authorization` header, as it is.

## Actions

- Numbers: **Get the numbers by month** (`get_monthly_metrics`), **Get the numbers by day** (`get_daily_metrics`,
  this month or the last), **List the plans with customers** (`list_active_plans`), **Leave a customer out of the
  numbers** (`exclude_customer`), **Look up the account's settings** (`get_company`), **Check the token**
  (`check_token`).
- Customers: **Look up a customer** (`get_customer`), **Find customers** (`list_customers`: by email, or changed in a
  span of time; 5,000 at most a step), **Anonymize a customer** (`anonymize_customer`,
  `anonymize_customer_by_email`).
- Subscriptions added by hand: **Add a subscription by hand** (`create_subscription`), **Change** it
  (`update_subscription`), **End** it (`churn_subscription`), **Undo the end** (`unchurn_subscription`); **Look up a
  user's subscription history** (`get_user_history`), **Change a user's email** (`update_user`), **Delete a user added
  by hand** (`delete_user`).
- Plans added by hand: `list_plans`, `get_plan`, `create_plan`, `update_plan`.
- Traits: **Look up a customer's traits** (`get_customer_traits`), **Set a trait on a customer**
  (`set_customer_trait`), **Remove a trait from a customer** (`remove_customer_trait`).
- **Stop Retain for a customer** (`stop_retain`).

## Triggers

- **A customer added or changed** (`customer_changed`): every fifteen minutes the customers changed in the last day
  are asked for; one not seen before, or seen with an older `updated_on`, starts a run.

## Not done

- Customer login events (`POST https://api.profitwell-events.com/dotjs/v1/customer/event/`): another host, signed
  with the account's public token.
- Removing a whole trait category, and the list of customers who unsubscribed from Retain's emails.
- The reference describes no webhooks.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the reference's requests and answers (`tests/`), with made-up people on reserved domains.
The reference gives the status of a refusal (401 for a token it does not know, 404 for a customer it cannot find) and no
wording for one, so the recorded refusals hold the status alone.

```sh
openduct app check apps/profitwell
openduct app test apps/profitwell
```
