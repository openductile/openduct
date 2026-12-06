# LinkedIn Conversions

Conversions sent to [LinkedIn Ads](https://business.linkedin.com/marketing-solutions) from your own records - a won
deal, a purchase, a qualified lead - matched by a hashed email or phone, and the conversion rules they count against.
LinkedIn uses them to report and optimise campaigns in Campaign Manager. (Posting as a person or page is the
`linkedin` app.)

## Source

Written by hand from LinkedIn's Marketing API pages on Microsoft Learn, version `li-lms-2026-11`:
[Conversions API](https://learn.microsoft.com/en-us/linkedin/marketing/integrations/ads-reporting/conversions-api)
(updated 2026-11-16) and
[Conversions - Overview](https://learn.microsoft.com/en-us/linkedin/marketing/conversions/conversions-overview), read on
2026-12-04. Labels and descriptions are our own words.

## Signing in

**An access token from Campaign Manager** (`linkedin_conversions`). LinkedIn lets an advertiser send its own
conversions with a token made in **Campaign Manager**: open the ad account, **Measure → Signals manager**, under
**Sources** choose **Direct API**, then **Generate access token** ([LinkedIn's help](https://www.linkedin.com/help/lms/answer/a1711116)).
No developer app and no review are needed; the token does not run out, and LinkedIn shows it once. The person making it needs a role on the ad account (account billing admin, account manager, campaign
manager or creative manager). Give also the ad account's id; the API version (`202611`) can be left as it is.

Developer apps that send conversions for other companies' ad accounts (`rw_conversions`, `r_ads`) must be vetted by
LinkedIn for the Conversions API product with Standard tier access: that sign-in is not offered here.

## Actions

- **Send a conversion** (`send_conversion`, the default): against a rule's id, when it happened (in the last 90
  days), its value and currency, your own id for it (`event_id`, so one sent twice counts once), and the person as a
  SHA-256 hash - `email_sha256` of the email in lower case without spaces, `phone_sha256` of the phone's digits with
  its country code and no `+`. The hash is worked out in the workflow before this step (`sha256(Lower(Trim(email)))`);
  anything that is not a 64-character hash is left out, so a plain address is never sent, and LinkedIn refuses a
  conversion with nobody to match.
- **List conversion rules** (`list_conversion_rules`): the ad account's rules, with their ids; only those with
  `conversionMethod: CONVERSIONS_API` and `enabled: true` take sent conversions.
- **Add a conversion rule** (`create_conversion_rule`): for the API, of a type (`PURCHASE`, `LEAD`, `QUALIFIED_LEAD`,
  `SALES_QUALIFIED_LEAD` ...), counted on all the account's campaigns (up to 200) or those whose objective fits.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Batches of conversions, names and companies as matching data, linking a rule to chosen campaigns (Campaign Manager
  does it), and lead-form responses.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a won deal sent with a hashed
email, a plain email left out (and LinkedIn's refusal of a conversion with nobody to match), the rules listed, a rule
added, and a refused token.

```sh
openduct app check apps/linkedin_conversions --bar 80
openduct app test apps/linkedin_conversions
```
