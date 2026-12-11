# Google Business Profile

Reviews of a business on Google Search and Maps, the business's replies to them, the posts on its profile, its
details, and how often it was seen and chosen, through Google's Business Profile APIs: the My Business API v4 (reviews
and posts), and the Account Management, Business Information and Performance APIs (v1).

Written by hand from Google's reference pages, <https://developers.google.com/my-business/reference/rest> (reviews:
`accounts.locations.reviews`; posts: `accounts.locations.localPosts`; fetched 2026-11-27, CC BY 4.0). Labels and
descriptions are our own words. The accounts, locations and performance actions from those APIs' discovery
documents (revision 20261206, read 2026-12-07): <https://developers.google.com/my-business/reference/accountmanagement/rest>,
<https://developers.google.com/my-business/reference/businessinformation/rest>,
<https://developers.google.com/my-business/reference/performance/rest>.

## Your OAuth client at Google (made by whoever adds the credential)

1. Google gives the Business Profile APIs only to projects it has approved: in the
   [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and ask for access with
   Google's [access request form](https://developers.google.com/my-business/content/prereqs). Once approved, turn on
   the **Google My Business API**, the **My Business Account Management API**, the **My Business Business
   Information API** and the **Business Profile Performance API**.
2. **APIs & Services → OAuth consent screen**: set it up, with the scope
   `https://www.googleapis.com/auth/business.manage`.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in the credential's form in OpenDuct (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret**: the credential's form asks for them.

## Connecting an account

Under Credentials, add a Google Business Profile credential and **Connect**, as a person who owns or manages the
business's profile.

## Actions

Each action names the business by its account's id and its location's id - the numbers in
`accounts/<account id>/locations/<location id>`, as Google's Business Profile tools show them.

- **List reviews** (`list_reviews`), **Look up a review** (`get_review`): with the stars (`ONE` to `FIVE`), the words,
  who wrote it, and any reply.
- **Reply to a review** (`reply_to_review`), **Delete a review's reply** (`delete_reply`).
- **List my accounts** (`list_accounts`), **List locations** (`list_locations`), **Look up a location's details**
  (`get_location`): the ids, and each location's name, phone, address, website, categories, opening hours (and
  special hours), description and whether it is open.
- **Count a location's views and actions by day** (`get_daily_metrics`): between two days, how often the profile was
  seen in Search and Maps, on computers and phones, and the calls, website visits, direction requests, messages and
  bookings from it. Google leaves out a day with nothing to count.
- **List the searches that found a location** (`list_search_keywords`): month by month, the words people searched,
  each with how many used them (or that it was fewer than Google's threshold).
- **List posts** (`list_posts`), **Look up a post** (`get_post`), **Add a post** (`create_post`: words, a button -
  Book, Order, Shop, Learn more, Sign up or Call - and a photo by its public address), **Delete a post**
  (`delete_post`).

## Triggers

- **A new review** (`new_review`): each review written of the location, asked for every fifteen minutes.

## Not done

- Changing a location's hours, phone, address or attributes (read only here), event and offer posts, and photos of
  the location.
- Where a business ranks for a search: Google's APIs give how often a profile was seen and the searches that found
  it, not its place among others.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from Google's documented requests and answers (`tests/`), with made-up reviews.

```sh
openduct app check apps/google_business_profile
openduct app test apps/google_business_profile
```
