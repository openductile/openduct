# Hugging Face

What is new and rising on the [Hugging Face Hub](https://huggingface.co): models, datasets and Spaces for a topic,
one of them in full with what its card says, and the papers the community puts forward each day - for a morning
digest of a field, or a workflow started by each new model.

Written by hand, in our own words, from the Hub's own reference, read 2026-12-19: the API page
<https://huggingface.co/docs/hub/api> and the description it points to
(<https://huggingface.co/.well-known/openapi.json>), the rate limits page
<https://huggingface.co/docs/hub/rate-limits>, and the Hub's Python client, which that page names as the wrapper of
these addresses (`huggingface/huggingface_hub`, Apache-2.0), for the lists' parameters.

## Signing in

Public data needs no account: make a credential of the kind `hugging_face` and leave its token empty. Nothing is sent
with the requests then.

A **user access token** (`hf_...`, made under Settings > Access Tokens; a token that only reads is enough) is worth
adding when:

- a repository is private, or gated and your account has been let in;
- the workflow asks often: the Hub counts requests over 5 minutes, 500 from an address without a token and 1,000
  with a free account's (more on its paid plans), and answers 429 past that. A request answered 429 is sent again
  after a wait.

## Actions

- **Find models** (`find_models`, the default): by words in the name, an author, a task (`text-generation`,
  `feature-extraction` ...) and tags (`gguf`, `license:apache-2.0`, a library, a language); the trending first, or by
  `likes`, `downloads`, `newest` or `updated`. Each has its `id`, `author`, `task`, `library`, `downloads`, `likes`,
  `trending_score`, `tags`, `created_at`, `updated_at` and `url`.
- **Find datasets** (`find_datasets`) and **Find Spaces** (`find_spaces`): the same, by words, author and tags. A
  dataset's task is a tag (`task_categories:question-answering`); a Space has what it is built with (`sdk`) and no
  downloads to sort by.
- **Get a model** (`get_model`), **Get a dataset** (`get_dataset`), **Get a Space** (`get_space`): one of them in
  full, as the Hub gives it - tags, files (`siblings`), and what its card says in `cardData` (licence, languages,
  base model, datasets).
- **The day's papers** (`daily_papers`): the latest, or those of a `date`; the newest first or the trending. Each has
  its `id` (the arXiv number), `title`, `summary`, `authors`, `upvotes`, `comments`, `published_at` and `url`.

The lists give one page, 20 unless `limit` says; `all_pages: true` reads on, up to 10 pages. Every action only reads,
so a preview runs it for real.

## Triggers

- **A new model** (`new_model`): each model published that matches the words, author, task or tags given, the newest
  100 asked for every hour.
- **A new paper of the day** (`new_daily_paper`): each paper as it is put forward, asked every hour.

The first poll of each notes what is there and runs nothing.

## Not done

- Running a model (the Hub's Inference Providers): that is a model's credential for the AI steps, not this app.
- Creating or changing repositories, discussions, collections, and downloading a repository's files.
- A model's files with their sizes, and one revision of a repository.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges written from the reference with made-up repositories and people (`tests/`): each action; a list
read over two pages by the Link header, and one page when not asked for more; a sort Spaces do not have, refused
unsent; a request with a token and one without; a repository not found (404); and both triggers (a first poll, and a
new item run).

```sh
openduct app check apps/hugging_face --bar 80
openduct app test apps/hugging_face
```
