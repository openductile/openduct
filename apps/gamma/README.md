# Gamma

[Gamma](https://gamma.app) drafts presentations, documents, social posts and web pages with its own AI agent. Here a
brief - and the figures and links it is about - goes to Gamma, the draft is waited for, and it can be exported as a
PDF, a PowerPoint file or PNG images.

## Source

Written by hand from Gamma's API reference, <https://developers.gamma.app>, read on 2026-12-04: Create agent
generation, Get agent generation status, List themes, Export gamma, Get export status, and Error codes. Labels and
descriptions are our own words.

## Signing in

**An API key** (`gamma`): Gamma's account settings, *API key*. Drafts spend the workspace's Gamma credits.

## Actions

- **Draft a presentation or document** (`create_generation`): a brief (`prompt`), the format (`presentation` by
  default, `document`, `social` or `webpage`), about how many cards, guidance, a title, a theme, a folder, a template
  to start from, links to read, and an export to make when done. It starts the job and gives its `generationId`; the
  draft takes a minute or more.
- **Get a draft** (`get_generation`): `pending`, `completed` (the gamma's id, link and title, the agent's summary, the
  export's `exportUrl` when asked for, the credits used) or `failed` (why).
- **Export a gamma** (`export_gamma`: pdf, pptx or png) and **Get an export** (`get_export`: the download link once
  done).
- **List themes** (`list_themes`): the workspace's own and Gamma's standard ones.

The brief is read by Gamma's AI: what it holds goes to Gamma's models.

## Not done

Multi-page gammas and sites, editing gammas with the agent, uploads, folders, sharing, analytics, and the classic
(non-agent) generation endpoints.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action and a refusal.

```sh
openduct app check apps/gamma --bar 80
openduct app test apps/gamma
```
