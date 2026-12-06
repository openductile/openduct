# GitHub

Issues, comments and files of [GitHub](https://github.com) repositories.

## Signing in

Two ways:

- **A personal access token** (a GitHub credential): at **Settings → Developer settings → Personal access tokens**, a
  fine-grained token for the repositories it needs, with **Issues** and **Contents** read and write (or **Pull
  requests** read, to list them).
- **Sign in with GitHub** (a GitHub sign-in): the installation's admin registers an OAuth app once, at **Settings →
  Developer settings → OAuth Apps → New OAuth App**, with the callback URL shown under **Settings → App sign-ins**
  (`https://<your studio>/oauth/callback`), and copies its client ID and a client secret there. A workspace then
  **Connects** under Credentials; it asks for the `repo` scope.

## Actions

- **Open an issue** (`open_issue`, the default): title, text (Markdown), labels, for whom.
- **Change an issue** (`update_issue`): its title or text, close it (and why), its labels and assignees (these take
  the place of those it had).
- **Comment on an issue or pull request** (`comment_on_issue`): a comment added to an issue or a pull request (they
  share numbers); its id and link come back.
- **Look up an issue** (`get_issue`): one issue (or pull request) by its number: title, text, state, labels, who
  opened it and who it is for.
- **List issues** (`list_issues`): open, closed or all, by label or since a time; pull requests among them. Every page,
  up to 1,000.
- **Read a file** (`read_file`): a text file under 1 MB, as text, with its `sha`.
- **List a folder's files** (`list_files`): what a folder of a repository holds - files and folders - with each one's
  path, kind, size and sha.
- **Save a file** (`save_file`): a commit writing a text file - a new one, or a new version (give the `sha` Read a
  file gave).
- **Remove a file** (`delete_file`): a commit removing it.
- **List pull requests** (`list_pull_requests`) and **List releases** (`list_releases`): every page.
- **Search issues** (`search_issues`): issues and pull requests as GitHub's search finds them (`repo:`, `is:open`,
  words), best first.
- **Search discussions** (`search_discussions`): discussions as GitHub's search finds them (`org:`, `is:unanswered`,
  `created:>=2026-12-01`, words), best first, up to 100 - each with its title, text, link, repository, category,
  author, whether it is answered, and its upvotes and comments. Through the GraphQL API, which always needs a token:
  for public discussions, a fine-grained token with read access to public repositories is enough.
- **Search code and docs** (`search_code`): files on default branches a code search finds (`org:acme extension:md refund`), with their repository, path and link.
- **List a repository's labels** (`list_labels`) and **Add labels to an issue** (`add_labels`): added to those it has.

Requests ask for the REST API's version `2026-03-10`.

## Triggers

- **A new issue** (`new_issue`): each issue opened in a repository, as GitHub sends it, signed with a secret made for
  the workflow. Turning the workflow on adds the repository's webhook, and turning it off deletes it, so the token
  needs the repository's webhooks (classic: `admin:repo_hook`; fine-grained: Webhooks, read and write). Pull
  requests are not issues here.
- **An issue closed** (`issue_closed`): each issue closed in a repository, with its number, title, text, labels,
  `reason` (`completed` or `not_planned`), who closed it and when; pull requests closed start nothing here. The
  webhook is added and deleted as for a new issue. Tested with recorded deliveries only (added 2026-12-04).
- **A pull request merged** (`pull_request_merged`): each pull request merged in a repository, with its title,
  text, branches, labels, author and who merged it; one closed without merging starts nothing. The webhook is added
  and deleted as for a new issue. Tested with recorded deliveries only (added 2026-12-03).
- **A release published** (`release_published`): each release published, with its tag, name (the tag when it has
  none), notes, whether it is a pre-release, who published it and its address; drafts start nothing until published.
  The webhook is added and deleted as for a new issue. Tested with recorded deliveries only (added 2026-12-03).

Not yet: binary files (pictures and the like), and GitHub's other events (a webhook trigger in a workflow receives
them).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from GitHub's REST API reference (`tests/`), with both sign-ins; the discussion search from
its GraphQL reference (the `search` query of type `DISCUSSION`, read 2026-12-05), with a refusal GraphQL answers
with 200.

