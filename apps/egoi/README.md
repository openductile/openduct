# E-goi

Contacts, lists, tags, segments and email campaigns in [E-goi](https://www.e-goi.com).

Hosts, paths and fields come from E-goi's own API description, the one its reference page
<https://developers.e-goi.com/api/v3/> carries (Marketing API V3, OpenAPI 3.0.0; read 2026-11-28). It states no
licence, so its wording is not reused: the labels and descriptions here are our own. Written by hand.

## Signing in

- **An API key** (`egoi`): the API key of the E-goi account. It goes in the header `Apikey`.

## Actions

- **Look up the account** (`get_account`).
- Lists: **List the lists** (`list_lists`), **Add a list** (`create_list`), **List a list's fields** (`list_fields`),
  **List a list's segments** (`list_segments`).
- Contacts: **List a list's contacts** (`list_contacts`), **Look up a contact** (`get_contact`), **Find a contact in
  every list** (`search_contacts`: by email or phone), **Add a contact** (`create_contact`), **Change a contact**
  (`update_contact`), **Unsubscribe contacts** (`unsubscribe_contacts`), **Start an automation for contacts**
  (`start_automation`).
- Tags: **List tags** (`list_tags`), **Add a tag** (`create_tag`), **Tag contacts** (`attach_tag`), **Take a tag off
  contacts** (`detach_tag`).
- Campaigns: **List campaigns** (`list_campaigns`), **Write an email campaign** (`create_email_campaign`), **Send an
  email campaign** (`send_email_campaign`: now or later; to the whole list, segments, tags or one contact), **Look up
  an email campaign's figures** (`get_email_report`), **List email senders** (`list_email_senders`), **List
  automations** (`list_automations`).
- Suppression: **List the suppression list** (`list_suppressions`), **Add to the suppression list**
  (`add_suppressions`).

A contact comes as E-goi gives it: its own fields under `base` (`value.base.email`), the list's extra fields under
`extra`, its tags' ids under `tags`. Lists read 100 a page. E-goi takes tagging and suppression requests in and does
them shortly after (`result: success`).

## Triggers

- **An address is newly suppressed** (`new_suppression`): each address or number newly on the suppression list -
  an unsubscribe, a hard bounce, one added by hand - asked for every five minutes, newest first.

## Not done

- A trigger for new contacts: `GET /lists/{id}/contacts` has no order, so a poll could not tell what is new in a
  large list. E-goi's own webhooks (`POST /webhooks`: email sends, opens and clicks) are described without a
  signature or secret, so no webhook trigger is offered either.
- Campaigns of other channels (SMS, voice, push, web push, RSS), campaigns from a template, a web page or a file,
  bulk imports and exports, forgetting contacts, e-commerce (catalogs, products, orders, carts), advanced reports,
  smart links, senders' and users' management, Track & Engage.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API description's requests and answers (`tests/`), with made-up people on reserved
domains. The words of one recorded refusal are the description's own (`A unique field is already being used`); the
other's are made up in the shape it gives.

```sh
openduct app check apps/egoi --bar 80
openduct app test apps/egoi
```
