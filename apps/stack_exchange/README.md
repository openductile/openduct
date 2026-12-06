# Stack Exchange

Questions and answers of [Stack Overflow](https://stackoverflow.com) and the other Stack Exchange sites (Server
Fault, Super User and the rest): a search of the questions people ask, a question read with its answers - for a
daily list of questions you can help with, or an alert when your subject comes up.

Written by hand, in our own words, from the Stack Exchange API's own documentation, version 2.3,
<https://api.stackexchange.com/docs> (read 2026-12-05): advanced search, questions and their answers, sites, the
common wrapper, errors, throttles and authentication.

## Signing in

One credential (`stack_exchange`), for reading only, with a key or without:

- **No key**: leave it empty. Requests share the daily allowance of the address they come from with every other
  program on it, which is small; a shared server can run out of it.
- **An app key**: register an app at <https://stackapps.com/apps/oauth/register> (its name, a description, a domain
  of yours) and copy the **Key** it shows. It is sent as `Authorization: Bearer`, as the API's authentication page
  asks, and gives the app its own allowance: 10,000 requests a day by default. Without a key, no `Authorization` is
  sent at all.

Neither reads anything private: no person signs in, and nothing is written.

## Actions

- **Search questions** (`search`, the default): questions that match the words given - in the title or the text -
  with one of some tags, asked since or before a time, answered (`accepted`) or not, open or closed (`closed`), with
  at least so many answers. The newest first unless `sort` says `activity`, `votes` or `relevance`. Each comes with
  its text (HTML), tags, link, score, views, answers and asker. `site` is `stackoverflow` unless it names another
  (the name in its address: `serverfault`, `superuser`, `dba`...). 30 a page unless `page_size` says, up to 100;
  five pages at most.
- **Read questions** (`get_questions`): up to 100 questions by their ids, separated by `;`.
- **Read a question's answers** (`list_answers`): the answers, the highest scored first, each with its text, score
  and whether the asker accepted it.
- **List the sites** (`list_sites`): every site, with the name a step's `site` takes (`api_site_parameter`).

Every action only reads, so a preview runs it for real.

## Using what it gives

The API's terms ask that wherever its content is shown, Stack Exchange is shown as where it came from: keep each
question's link (and the site's name) beside it. Questions and answers are their authors' under CC BY-SA. A workflow
that searches once a day for a handful of words stays far inside every limit.

## Not done

- The API may ask a program to wait before it asks the same again (`backoff` in an answer): this app does not read
  it yet, so keep searches few and far apart.
- Posting a question, an answer or a comment, voting, and anything a signed-in person sees only (their inbox).
- Comments, tags, users and the other routes.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the API's documentation with made-up questions, answers and people (`tests/`): every
action, a search without a key (no `Authorization` sent), one with a key on another site over two pages, the sites with
the key left blank, and a refusal (400).

```sh
openduct app check apps/stack_exchange --bar 80
openduct app test apps/stack_exchange
```
