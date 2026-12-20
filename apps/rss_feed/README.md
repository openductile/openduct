# RSS Feed

Articles, posts and episodes from any RSS 2.0 or Atom feed: the feed at its address, read into its entries.

## Source

Written by hand from the two standards a feed follows, read on 2026-12-19: the RSS 2.0 Specification
(<https://www.rssboard.org/rss-specification>: `<rss version="2.0">`, its one `<channel>` and the channel's
`<item>`s) and the Atom Syndication Format, RFC 4287 (<https://www.rfc-editor.org/rfc/rfc4287>: `<feed>` and its
`<entry>`s). A feed is a file at an address of its publisher's own, not a vendor's API. Labels and descriptions are
our own words.

## Signing in

There is no key. A credential holds one feed's whole address (`https://example.com/feed.xml`), and the app reaches
that address alone, with a GET. A workflow that reads several feeds has a credential for each.

## Actions

- **Read a feed's entries** (`read_feed`): a list, in the feed's own order. An RSS 2.0 feed gives its items as they
  are written: `title`, `link`, `description`, `pubDate` (`Sat, 19 Dec 2026 18:12:00 GMT`), `guid`, `author`,
  `category`, `enclosure`. An Atom feed gives its entries: `id`, `title`, `updated` and `published`
  (`2026-12-19T18:12:00Z`), `summary`, `content`, `author` (`author.name`), `link`.
- **Read a feed whole** (`get_feed`): the RSS channel (`title`, `link`, `description`, ... and `item`) or the Atom
  feed (`id`, `title`, `updated`, ... and `entry`). What Check asks.

How the XML is read: an element that holds only text is that text; one with attributes is a record of them, with
its own text as `text`. So an Atom link's address is `link.href`, an RSS enclosure's `enclosure.url`, and a guid
written `<guid isPermaLink="false">` is `guid.text` while a plain one is `guid`. An element repeated in an entry
(several links, several categories) is a list. Every value is text. A prefix is left out of a name: `<dc:creator>`
is `creator`, `<content:encoded>` is `encoded`.

## Limits

- **One feed for each credential.** The format lets an app reach only the hosts it names or the address its
  credential gives, so a feed's address cannot come from a step's input. The earlier `read_feed_url` action, and the
  `url` input of `read_feed`, are gone for that reason.
- Entries come as the feed writes them: RSS and Atom name their fields differently (`pubDate` and `updated`,
  `description` and `summary`), and the app does not make one shape of the two.
- RSS 1.0 (RDF) feeds, whose items are outside the channel, are not read: `read_feed` gives an empty list for one.
- A feed has no pages: what the address gives is all there is.
- An answer that is not XML fails the step.

## Tested

Not run against a live account; tested against recorded exchanges.

`tests/` holds an RSS 2.0 feed read into its items (an enclosure, a guid with an attribute), an Atom feed read into
its entries (RFC 4287's own example document), a feed read whole, and a refusal (404, answered with a page), all
at example addresses.

```sh
openduct app check apps/rss_feed --bar 80
openduct app test apps/rss_feed
```
