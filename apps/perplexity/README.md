# Perplexity

Research a team can check, with [Perplexity](https://www.perplexity.ai): an answer written from the web whose numbered
marks point to its sources, and ranked search results.

Written by hand from Perplexity's own API reference, read 2026-12-05: the Agent API,
<https://docs.perplexity.ai/api-reference/agent-post> (which took the place of the Sonar chat completions during
2026), and the Search API, <https://docs.perplexity.ai/api-reference/search-post>. The labels and descriptions are our
own words.

## Signing in

- **An API key** (`perplexity`): the API console's API Keys page gives a key (`pplx-...`), shown once. It is sent as
  `Authorization: Bearer`. Every answer and search is paid for from the account's credits.

## Actions

- **Answer a question from the web, with sources** (`research`, the default): Perplexity searches, reads and writes an
  answer with marks such as `[web:1]` that point to `sources` (each with its `id`, title, address, passage and dates).
  `effort` sets how hard it works - `fast`, `low` (by default), `medium`, `high`, `xhigh` or `ultra` - or `model`
  names one of Perplexity's models (`perplexity/sonar`, or another provider's as `provider/model`). Only some sites,
  never others (`-site`), the last hour to year, or pages published after a day; at most so many results, steps and
  tokens. The result gives `tokens` and `cost_usd`, what this answer cost, for a workflow that keeps to a budget.
- **Research that takes a while**: `start_research` sets the same question going in the background (a high effort
  reads many pages and may take longer than a step waits) and gives its `id`; `get_research` says `queued` or
  `in_progress` while it works and, once `completed`, gives the answer as `research` does; `cancel_research` stops
  it. A workflow waits between them (a wait step, or a loop until the status is completed).
- **Search the web** (`search`): ranked pages for a search, or up to five at once, each with its title, address,
  passage and dates; from one country, some sites, a stretch of time; `fast` for cheaper, less thorough results.

Answering, checking on research and searching change nothing anywhere, so a preview runs them for real (and spends
credits); starting and stopping research are shown in a preview and not sent.

## Not done

- Answers streamed as they are written.
- Pictures, finance and people searches, pages read by address, and a schema for the answer.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference's own examples.
