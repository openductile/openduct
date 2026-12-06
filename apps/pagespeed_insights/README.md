# PageSpeed Insights

How fast a web page loads, from Google's [PageSpeed Insights](https://pagespeed.web.dev): its performance score, its
largest paint, layout shift and blocking time as measured now, and how quickly it answers real visitors.

## Source

Written by hand from Google's PageSpeed Insights API pages,
[Get Started](https://developers.google.com/speed/docs/insights/v5/get-started) and
[About PageSpeed Insights](https://developers.google.com/speed/docs/insights/v5/about), and its discovery document
(`https://pagespeedonline.googleapis.com/$discovery/rest?version=v5`, revision 20261202), read on 2026-12-04. Labels
and descriptions are our own words.

## Signing in

**A Google API key** (`pagespeed_insights`): in the [Google Cloud console](https://console.cloud.google.com), turn on
the **PageSpeed Insights API** for a project, then **APIs & Services → Credentials → Create credentials → API key**
(restrict it to that API). Google asks for a key for anything more than a few tries. Pages checked must be public.

## Actions

- **Check a page's speed** (`analyze_page`): on a phone (the default) or a computer. It gives:
  - `score`: Lighthouse's performance score, 0 to 100 (90 and up is good, under 50 poor);
  - measured now, in Google's test: `lcp_ms` (largest contentful paint; good is 2,500 ms or less), `cls` (cumulative
    layout shift; good is 0.1 or less), `tbt_ms` (total blocking time) and `fcp_ms` (first contentful paint);
  - from real Chrome visitors (the Chrome UX Report), when there are enough of them: `inp_ms` (interaction to next
    paint at the 75th percentile; good is 200 ms or less) with its `inp_category` (`FAST`, `AVERAGE`, `SLOW`), and
    `field_overall`. A page with too few visits has none: `inp_ms` is null.
  A check takes up to a minute; one step waits up to two.

## Triggers

None: a workflow on a schedule reads what it needs (see the actions above).

## Not done

- Real visitors' LCP and CLS (the answer's names for them are not in Google's pages), the other Lighthouse categories
  (SEO, accessibility, best practices: the API asks for them as a repeated parameter, which this app cannot send),
  the whole origin's numbers, and the suggestions (opportunities) Lighthouse lists.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - a product page on a phone with
real visitors' INP, a new page on a computer with none, and a page Lighthouse could not load.

```sh
openduct app check apps/pagespeed_insights --bar 80
openduct app test apps/pagespeed_insights
```
