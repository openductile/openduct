# CI/CD for workflows

Workflows kept as files in Git, checked and tested in a pipeline, and promoted from one environment to the next. [Deployment](deployment.md) covers running OpenDuct itself.


A workflow is a file, so it can live in a repository, be reviewed in pull requests, and reach the studio through CI:

```sh
openduct workflow check orders.yaml             # in any CI: no studio needed
openduct workflow check orders.yaml --strict    # fails when there is something to look at before it goes live
openduct workflow test orders.yaml              # its sample run, sending nothing
openduct workflow test orders.yaml --cases      # its kept cases: which passed, what differed (fails when one fails)
openduct workflow compare old.yaml orders.yaml --cases orders.cases   # two versions on the same cases
openduct workflow replay orders.yaml --run run.json   # a kept run put through this version again, nothing sent
openduct workflow pull workflows                # the workspace's workflows, a file each (order-alerts.yaml)
openduct workflow diff workflows                # what a push would change, workflow by workflow, step by step
openduct workflow push workflows --dry-run      # the same, as a push would say it
openduct workflow push workflows [--activate] [--prune]
openduct workflow push workflows --draft        # saved as drafts, switched off; a live workflow is refused
openduct workflow rollback "Order alerts" [--to 3]
openduct workflow promote --all --from Test --to Production [--activate] [--dry-run]
```

`--activate` switches the workflows promoted - or pushed, but for a file that says `on: false` - from Draft to Live;
`--dry-run` says what would change and changes nothing.

- **Kept cases** ([kept cases](studio/cases.md)): a push is refused when it would leave on a workflow whose own
  cases (`cases:` in its file) fail; run `openduct workflow test --cases` in the pipeline to find it earlier.
- **Signing in**: the commands that reach a studio take `--studio https://flows.example.com` (or `OPENDUCT_STUDIO`)
  and an API token, from `OPENDUCT_TOKEN` or a file given with `--token-file` (`OPENDUCT_TOKEN_FILE`; its first line;
  only its owner may read it). A token is made by a workspace's admin in the studio, under Settings, API tokens: a role (viewer, editor or
  admin, never above the admin's own), an expiry (90 days unless said, at most a year), optionally the workflows it
  reaches (names, or beginnings as `billing-*`), and how many requests a minute it makes (120 unless said, at most
  1,000; past it the studio answers `429`, saying when to try again). The token goes over HTTPS only, unless the
  studio is on the same machine or `--allow-http` says so; the studio must be started with the name it is reached by
  (`--studio-host`).
- **Pull** writes one file a workflow, named after it, `on: true` in the file of each workflow that runs. A workflow
  keeps the file that names it already; `--prune` removes the folder's files that name no workflow.
- **Push** checks every file first and changes nothing if one is wrong, or if the workspace lacks a credential,
  lookup file, data table or other workflow a file names (it says which, for each workflow). What a workflow names
  only in steps its own settings switch off does not count: with `google_account: '{{ "" }}'` in its first `set`
  step, the steps behind `if: { when: "{{ Not(IsBlank(steps.settings.google_account)) }}" }` cannot run, so the
  credential they use is not needed yet. The push goes ahead and warns, naming what is missing and the steps that
  use it; if they are switched on before it is added, they fail, saying so. Only what is certain counts as switched
  off: a condition (of an `if` or a `switch` case) written as one formula that reads nothing but fixed values a
  top-level `set` step before it gives - a formula that reads nothing, a number, true or false - and calls no
  function whose answer changes from one call to the next (such as `Now()`). New and changed
  workflows are saved as new versions; a new one stays off unless the file says `on: true` or `--activate` is given;
  one that runs goes on running, with its new version; `on: false` turns one off; `--prune` turns off (never
  deletes) the workflows the folder does not have. **`--draft`** saves only drafts: a new workflow, or one that is
  off, gets its new version and stays off; one that runs is refused, because a workflow runs its newest version and
  the change would run at once; a file that says `on: true` is refused too. Nothing is turned on or off, and the
  push is refused whole when one file is: a person looks at the draft and turns it on in the studio. It takes neither
  `--activate` nor `--prune` (the API: `"draft": true` on `POST /api/cicd/push`). An AI coding assistant pushes
  this way: see [workflows as files, with an AI coding assistant](coding-assistants.md). Credentials are named, never carried: each workspace holds its
  own values under the same names, which is how test and production reach different accounts.
- **Other workflows by name**: a file names the workflow a `run_workflow` step runs, an `openduct` step asks the
  studio about, or a `failed` trigger watches, by its name, and a push gives it the id it has where it lands - so
  one folder pushes into any workspace. A name no workflow there has is said when the file is pushed, with the
  other things the workspace lacks.
- **Environments**: in Settings, Environment, a workspace is marked as development, test or production, with an
  order; promotion goes forward (a lower order to a higher one) and copies each workflow's newest definition as a
  new version, after checking the target has everything it names. The CLI's token is the target's; its maker must
  see the source. The editor's **Promote** button does the same for one workflow. A production workspace can take
  changes only by push or promotion: with the switch on, people cannot add, change or delete its workflows in the
  studio (they can still turn one off).
- **A test workspace reaches only its test list.** A workspace marked development or test holds every send to
  anyone not on its test list. Its test sends are marked `[TEST]`, and a step that uses a credential marked as a
  production account is refused. A push into such a workspace, and a promotion from one, warn about each production
  account it holds ([testing safely](studio/testing-safely.md)).
- **History**: every version shows where it came from - the studio, a push, a promotion (`from Test v4`), a
  rollback (`to v2`) or Git - and the API token it was made with. Every request made with a token is written to the
  log with the token's name.
- **For CI**: `--json` prints the studio's answer as one JSON document. Exit codes: `0` done; `1` failed (the studio
  out of reach, a refusal); `2` refused before anything changed (a wrong file, something missing); `3` a push would
  change something (`diff --exit-code`); `4` saved in part (the answer says which workflows were).
- **Ready-made CI**: [examples/ci](../examples/ci) has a GitHub Actions workflow and a GitLab CI file: check and
  test on every pull request, push to test after a merge, promote to production on a tag or by hand, each with the
  released program or container and the tokens as the CI's secrets.

## Git sync

A workspace can keep its workflows in a repository on GitHub (or GitHub Enterprise Server), GitLab or Gitea, through
their REST APIs (no git program). In Settings, Git: the repository's https address, a branch, a folder, and a bearer
credential of the workspace holding a token that may read and write the repository.

- **Save to Git** writes each workflow as `pull` does and commits the files that changed, in one commit: to the
  branch, or (with "as a pull request") to a new branch with a pull request (merge request) into it.
- **Deploy from Git** reads the branch's folder and pushes it as `push` does: by hand, or on each push to the branch.
  For the latter, make the webhook's secret in Settings and add the webhook to the repository (address
  `https://<studio>/hooks/git/<workspace>`, push events, JSON, the secret). GitHub's and Gitea's deliveries are
  checked against their HMAC-SHA256 signature; GitLab's against its signing token when given (`webhook-signature`,
  at most five minutes old), else its secret token. An unsigned or forged delivery is refused.
- The last deploy - when, which commit, whether it was done or what was wrong - is shown in Settings.

What Git sync does not do yet: it never deletes a file (the file of a workflow deleted in the studio stays until
removed in the repository), a deploy never turns off the workflows the folder lacks (use `push --prune` from CI), a
commit to a branch that moved meanwhile is refused rather than merged, it signs in with a token only (no GitHub App),
Bitbucket and Azure DevOps are not among its hosts, and a delivery is answered once its deploy is done (a folder of
many files takes as many requests to read). Limits: 500 workflow files a folder, 512 KiB a file, and 1 MiB a push.
