# WildApricot

Members, events and invoices of a club or association kept in [WildApricot](https://www.wildapricot.com): contacts
listed and looked up, events and who registered for them, and invoices.

## Source

Written by hand from WildApricot's API description (Swagger 2.0, "Wild Apricot Public API" 7.24.0,
<https://api.swaggerhub.com/apis/WildApricot/wild-apricot_public_api/7.24.0>, shown at
<https://app.swaggerhub.com/apis-docs/WildApricot/wild-apricot_public_api/7.24.0>), read on 2026-12-19. Labels and
descriptions are our own words.

## Signing in

- **An API key** of an authorized application, made in WildApricot's admin pages. It is traded for a token at
  `https://oauth.wildapricot.org/auth/token` (OAuth 2.0 client credentials: the client id is the word `APIKEY`, the
  key its secret, scope `auto`), and the token is renewed as it runs out. The key reaches what the application
  was allowed.
- **The account's id**, a number. **List accounts** gives it (`Id`).

## Actions

- **List accounts** (`list_accounts`): what Check asks.
- **List members and contacts** (`list_contacts`): by `filter` (`Status eq Active`) or `simple_query`. WildApricot
  searches contacts in the background unless told otherwise; the app asks for the answer at once
  (`$async=false`).
- **Look up a member or contact** (`get_contact`): dates such as the member's start and renewal are among
  `FieldValues`, by their `SystemCode` (`MemberSince`, `RenewalDue`).
- **List events** (`list_events`): `filter` takes `IsUpcoming`, `StartDate`, `EndDate`, `Name`, `Tags`,
  `RegistrationEnabled` and `Id`.
- **List event registrations** (`list_event_registrations`): for an event or for a contact; one is needed.
- **List invoices** (`list_invoices`): a contact's or an event's, paid or unpaid, between two dates.

Contacts, events and invoices read 100 a page (`$top`, `$skip`), up to 1,000. With `top` or `skip`, one page.

## Limits

- WildApricot answers 429 to too many requests from one account and asks for a minute's wait.
- A very large contact list is better asked for in WildApricot's two-step way, which is not done.
- Making and changing contacts, events, registrations, invoices and payments, donations, sending e-mail, and the
  store are not done.
- The description gives no most for `$top`; the app asks for 100, as the description's own example does.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds one recording for each action, a request refused before it is sent, and a refusal (400,
`{code, message, details}`), with a made-up club. The recordings start from a token already held: trading the key
for one is not recorded. WildApricot's own article on authentication could not be read: the token request is
OAuth 2.0's client credentials as the description declares it, with the client's id and secret sent as HTTP basic,
and the token's answer is taken to be OAuth 2.0's (`access_token`, `expires_in`). The refusal's words are an
example.

```sh
openduct app check apps/wildapricot --bar 80
openduct app test apps/wildapricot
```
