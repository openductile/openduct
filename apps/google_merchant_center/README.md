# Google Merchant Center

Products in [Google Merchant Center](https://merchants.google.com) with Google's verdict on each - approved, demoted
or turned down, and why - and the price and stock of products sent through the API kept up to date.

## Source

Written by hand from Google's **Merchant API v1**, read on 2026-12-04: the products sub-API's discovery document
(`https://merchantapi.googleapis.com/$discovery/rest?version=products_v1`, revision 20261202), the guides
[Make frequent updates to your products](https://developers.google.com/merchant/api/guides/products/frequent-updates)
and the [compatibility overview](https://developers.google.com/merchant/api/guides/compatibility/overview), and
[Latest updates](https://developers.google.com/merchant/api/latest-updates). The Merchant API is the successor of the
Content API for Shopping, which reached its sunset on 18 August 2026 (Google is degrading it from 1 September 2026):
this app does not use the Content API. Labels and descriptions are our own words.

## Signing in

**Sign in with Google (Merchant Center)** (`google_merchant_center`), as a person with access to the Merchant Center
account. Scope: `https://www.googleapis.com/auth/content` - Google offers no read-only scope for Merchant Center.

### Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Merchant API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scope above.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret** into **Settings → App sign-ins → Google Merchant Center**. One OAuth
   client serves every Google app of this installation.
5. Google asks that each Merchant Center account using the API is linked to the Cloud project once, by
   **developer registration** (`accounts/{ACCOUNT_ID}/developerRegistration:registerGcp`, with a developer's email);
   see the compatibility overview above. Until then, Google refuses the account's requests.

## Actions

- **List products and their issues** (`list_products`, the default): every product as Google shows it - `offer_id`,
  `title`, `link`, `price` (in the currency's units), `currency`, `availability` - with `issues` (Google's
  `itemLevelIssues`: `severity` `DISAPPROVED`, `DEMOTED` or `NOT_IMPACTED`, `description`, `detail`, `attribute`,
  `applicableCountries`, `reportingContext` such as `SHOPPING_ADS` or `FREE_LISTINGS`, and a `documentation` link) and
  `disapproved` (turned down somewhere). Up to 1,000 a page, 20 pages.
- **Get a product** (`get_product`): by offer id, language and feed label.
- **Change a product's price and stock** (`update_price_and_stock`): the price, the availability (`in_stock`,
  `out_of_stock`, `preorder`, `limited_availability`, `backorder`), or both; nothing else changes. Google takes only
  products in an **API data source** this way (one whose products are sent through the API; its id is in Merchant
  Center's data sources): products that come from a file, a website crawl or a shop's own Google channel are kept up to date there
  instead. Do not change the same products also through a supplemental data source.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Adding and deleting products, other attributes, local inventory, promotions, reports, and the account's own issues.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - products with a disapproval and
none, a product by its id, a price and stock change and a stock-only change, and a refused data source.

```sh
openduct app check apps/google_merchant_center --bar 80
openduct app test apps/google_merchant_center
```
