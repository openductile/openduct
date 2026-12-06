# Sendy

Subscribers, lists and campaigns of a [Sendy](https://sendy.co) newsletter installation - software you run on a
server of your own.

Paths, fields and answers come from Sendy's own API page, <https://sendy.co/api> (for Sendy 7.1.8; read 2026-11-28).
Sendy publishes no machine-readable description and states no licence for the page, so its wording is not reused:
the labels and descriptions here are our own. Written by hand.

## Signing in

- **An API key** (`sendy`): the installation's address (such as `https://sendy.example.com`) and the API key shown in
  Sendy's **Settings**. Sendy takes the key as a field of each request, where each action puts it; nothing goes in a
  header. The app reaches only the address the credential gives.

## Actions

Every request is a form POST, as Sendy's API is made, and Sendy answers most of them in plain words with status 200:
an answer that is not the success the page names fails the step in Sendy's words (`Already subscribed.`,
`Invalid list ID.`...).

- Subscribers: **Add a subscriber** (`subscribe`: adds, or changes one already there), **Unsubscribe a subscriber**
  (`unsubscribe`), **Delete a subscriber** (`delete_subscriber`), **Look up a subscriber's status**
  (`get_subscription_status`: Subscribed, Unsubscribed, Unconfirmed, Bounced, Soft bounced or Complained), **Count a
  list's active subscribers** (`get_active_subscriber_count`).
- **List brands** (`get_brands`), **List a brand's lists** (`get_lists`).
- **Write or send a campaign** (`create_campaign`: a draft, sent now, or scheduled).

## Not done

- Values for a list's custom fields on **Add a subscriber**: Sendy takes each as a field named after the custom
  field's tag, beside the others, and a definition cannot join a record of them into the form.
- What **List brands** and **List a brand's lists** hold: the page says only that the answer is JSON with ids and
  names, without showing it, so the actions give the answer as it comes (under `brands` and `lists`), and the shape
  in their recordings is an assumption.
- Triggers: the API has nothing that lists subscribers or what happened, and no webhooks.
- The honeypot field of the subscribe form (`hp`), which is for public forms.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the API page's parameters and answers (`tests/`), with made-up people on reserved domains
and a made-up installation address; the recorded refusals use the page's own words.

```sh
openduct app check apps/sendy --bar 80
openduct app test apps/sendy
```
