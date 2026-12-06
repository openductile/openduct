# Gitea

[Gitea](https://about.gitea.com), the self-hosted Git service, on gitea.com or your own server: repositories found
and read, issues listed, opened and commented on, a commit's status set, and a run for each push to a branch.

## Source

Written by hand from Gitea's API description (`templates/swagger/v1_json.tmpl` in go-gitea/gitea, the same one each
Gitea serves at `/api/swagger`) and its documentation, <https://docs.gitea.com/development/api-usage> and
<https://docs.gitea.com/usage/webhooks>, read on 2026-12-04. Labels and descriptions are our own words.

## Signing in

- **Access token**: in Gitea, **Settings** → **Applications** → **Generate New Token**, with the permissions the
  workflow uses: *repository* (read, and write to set statuses and add the webhook - adding a webhook also needs
  admin rights on the repository) and *issue* (read and write). Sent as `Authorization: token ...`.
- **Your own Gitea** (optional): its address, such as `https://git.example.com`; gitea.com when empty.

## Actions

- **Find repositories** (`search_repos`): by words in the name (or description); up to 250.
- **Get a repository** (`get_repo`): by owner and name.
- **List issues** (`list_issues`): open, closed or all; with labels, words, of a type (`issues` or `pulls`), or
  changed since a time; up to 250.
- **Open an issue** (`create_issue`): with its text, assignees (user names), labels (ids) and a due date.
- **Comment on an issue** (`comment`): on an issue or pull request, by its number.
- **Set a commit's status** (`set_commit_status`): `pending`, `success`, `error`, `failure`, `warning` or
  `skipped`, under a name such as `deploy`, with a description and link.

## Triggers

- **A push to a branch** (`push`): each push to a repository - to branches matching a filter (`main`,
  `release/*`), or to any - with `ref` (`refs/heads/main`), `after` (the new commit), `compare_url`, `commits`,
  `head_commit`, `repository` and `pusher`. Turning the workflow on adds a webhook of type Gitea to the repository,
  with a secret of its own; each delivery's `X-Gitea-Signature` is checked against it, and one that does not match
  runs nothing. Turning the workflow off removes the webhook.

## Not done

- Pull requests, releases, branches and files, organizations and users, and webhook events other than pushes.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with a made-up shop repository - repositories found,
one read on a Gitea of one's own, issues with a label, one opened and one commented on, a commit marked pending, a
repository not found, a signed push, a forged one, and the webhook added and removed.

```sh
openduct app check apps/gitea --bar 80
openduct app test apps/gitea
```
