# DataForSEO

Search-marketing data from [DataForSEO](https://dataforseo.com): Google's results and autocomplete suggestions for a
search, how often keywords are searched and how hard they are to rank for, what a site ranks for and who competes with it, the links that point
to it, and a check of one page - for rank tracking, keyword research, a competitor report or a weekly site check.

Written by hand, in our own words, from DataForSEO's own API description,
<https://github.com/dataforseo/OpenApiDocumentation> at commit f80d358027ae (`openapi_specification.yaml`, OpenAPI
3.0.1; the repository names no licence, so it was read for the facts only and nothing was copied), and its
[errors](https://docs.dataforseo.com/v3/appendix/errors/) and [Sandbox](https://docs.dataforseo.com/v3/appendix/sandbox/)
pages (read 2026-11-28), and its [Live Google Autocomplete Advanced](https://docs.dataforseo.com/v3/serp/google/autocomplete/live/advanced/)
page (read 2026-12-13). The description has 448 addresses;
these are 17 of the ones that answer at once ("live"). `openduct app from-openapi` was not used: every request's body
is a list of tasks, which the app writes as a list of one.

## Signing in

- **The API login and password** (`dataforseo`): in DataForSEO, **API Access** shows the API login and the API
  password made for the account (not the password of the website). They are sent as HTTP basic.
- **The same, on the Sandbox** (`dataforseo_sandbox`): the same login and password asked of
  `sandbox.dataforseo.com`, which answers with made-up data and costs nothing: for trying a workflow out.

## Actions

Google's results, read now:

- **Search Google** (`google_search`, the default): each part of the results page as a record - `type` says which
  (organic, paid, people_also_ask, ai_overview ...), with its place (`rank_group`, `rank_absolute`), `title`, `url`
  and `description`. A place (`location_name` or `location_code`) and a language are needed.
- **Search Google News** (`google_news_search`) and **Search Google Maps** (`google_maps_search`).
- **Get Google's autocomplete suggestions** (`google_autocomplete`): the searches Google suggests as a keyword is
  typed, each its `suggestion` with its place (`rank_group`); with the cursor elsewhere in the keyword
  (`cursor_pointer`) and as another client (`client`). `relevance` and `suggestion_type` come with the chrome clients,
  `highlighted` with gws-wiz, psy-ab and gws-wiz-local. A place and a language are needed.

Keywords:

- **Get keywords' search volume** (`keyword_search_volume`): Google Ads' figures, up to 1,000 keywords.
- **Suggest keywords** (`keyword_suggestions`), **Find related keywords** (`related_keywords`), **Get keywords'
  figures** (`keyword_overview`, up to 700) and **Get keywords' difficulty** (`keyword_difficulty`, up to 1,000).

A site:

- **List the keywords a site ranks for** (`ranked_keywords`), **Get a site's search standing**
  (`domain_rank_overview`) and **Find a site's search competitors** (`competitor_domains`).
- **Get a site's backlink summary** (`backlinks_summary`), **List a site's backlinks** (`list_backlinks`) and
  **List the sites that link to a site** (`list_referring_domains`): these need DataForSEO's Backlinks subscription.
- **Check a page for search engines** (`check_page`): one page's title, headings, score and checks.

- **Check the account** (`get_account`): the balance and limits. The answer also holds the login; the step leaves
  it out.

None changes anything, so a preview runs it for real - and **each is billed** to the account's balance as
DataForSEO prices it (by results asked for, or by keyword). Lists give one page: `limit` and `offset` ask for more.
A request may take up to two minutes.

DataForSEO answers 200 almost always and says what went wrong inside the answer: a code of 40000 or more, of the
answer or of its task, fails the step with DataForSEO's message - but "no search results" (40102) gives none.

## Not done

- Tasks sent now and collected later (`task_post`, `tasks_ready`, `task_get`) and their callbacks: only live
  requests.
- The other search engines (Bing, YouTube, Yahoo, Baidu ...), Merchant, App Data, Business Data, Content Analysis,
  Domain Analytics, AI Optimization, and the lists of places and languages.
- `filters` and `order_by`, several tasks in one request, and the next page asked for by itself.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API description and the autocomplete page with made-up results (`tests/`):
every action, autocomplete with the cursor moved and the chrome client, a search on the Sandbox, a search with no results, a task refused inside a 200 answer (40501), and a wrong login refused (401) in the
words of DataForSEO's errors page.

```sh
openduct app check apps/dataforseo --bar 80
openduct app test apps/dataforseo
```
