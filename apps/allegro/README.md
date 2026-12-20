# Allegro

Selling on [Allegro](https://allegro.pl), the Polish marketplace: your offers and orders listed and looked up, a
parcel's tracking number added to an order, the carriers listed and your account read.

## Source

Written by hand from Allegro's REST API description ("Allegro REST API", latest) at
<https://developer.allegro.pl/swagger.yaml> and its tutorial on authentication and authorization at
<https://developer.allegro.pl/tutorials/authentication-and-authorization-m09BlVyo7iY> (served in Polish), read on
2026-12-19. Labels and descriptions are our own words.

## Signing in

- **Sign in with Allegro** (`allegro`): register an application at <https://apps.developer.allegro.pl>, with the
  redirect address the credential's form shows, and type its Client ID and Client Secret into the credential.
  **Connect** sends you to Allegro to approve reading your offers, orders and profile and changing your orders.
  The access token lasts 12 hours and is renewed with the refresh token, which Allegro replaces each time.
- **An access token you got yourself** (`allegro_token`): for a token made another way (Allegro's device flow,
  say). It lasts 12 hours and is not renewed.

Every request says `Accept: application/vnd.allegro.public.v1+json`.

## Actions

Lists follow Allegro's `offset`, 100 at a time, up to 1,000 records.

- **List my offers** (`list_offers`): by words in the title (`name`) or `publication_status`.
- **Look up an offer** (`get_offer`).
- **List orders** (`list_orders`): by `status` or the buyer's login. Allegro calls an order a checkout form.
- **Look up an order** (`get_order`).
- **Add a tracking number to an order** (`add_shipment_tracking`): `carrier_id` from List carriers; for a carrier
  not listed give `OTHER` and its name.
- **List carriers** (`list_carriers`).
- **Look up my account** (`get_account`). What Check asks.

## Limits

- Not verified against Allegro: its tutorial shows the code traded for a token either with the client as HTTP
  basic or, when PKCE guards the code, with the client's id in the form. OpenDuct sends both PKCE and the client
  as HTTP basic.
- Allegro's API description asks that an application run on one Client ID and not have each of its users register
  their own. A credential here holds the client of an application you registered yourself, for your own use.
- Allegro's sandbox (`allegro.pl.allegrosandbox.pl`) and its other marketplaces' sign-in pages are not reached.
- Making and changing offers, a tracking number for some of an order's items only, an order's status, invoices,
  messages, disputes, returns and refunds are not done.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action (orders over two pages) and a refusal (401, in the description's
shape for a token), with made-up data shaped as the description's schemas and a token already in hand.

```sh
openduct app check apps/allegro --bar 80
openduct app test apps/allegro
```
