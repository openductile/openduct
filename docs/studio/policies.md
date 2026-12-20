# Policies: what a workspace may use

The installation's admin decides which **kinds of steps**, which **apps** and which **kinds of credentials** the
workspaces may use - in **Settings**, under **Policies**. There is a policy for every workspace, and each workspace
may have one of its own; both apply, so a workspace's own can only narrow what every workspace may use.

Each of the three is one rule:

| Rule | Allows |
|---|---|
| **All** (the default) | Everything. |
| **Only these** | What it names, nothing else. A new kind of step or app, added in an upgrade, is refused until named. |
| **All but these** | Everything except what it names. |

A rule names only what exists - the kinds of steps of this version (`command`, `ssh`, `javascript`, `python`,
`browser`, `http`, ...), its apps and a workspace's own apps, its kinds of credentials - so a name misspelt is refused
rather than limiting nothing. At most 500 names a rule.

## Where it applies

A policy is checked wherever a workflow is read to be run, not only when it is saved:

- **Saved, checked, tested, previewed, turned on**, in the studio or by `POST /api/check`: refused (`422`), naming
  the step's kind and whose policy limits it - `step "javascript" is not allowed here: the installation's policy
  limits it`.
- **Pushed, promoted or deployed from Git** ([CI/CD](../cicd.md)): the push is refused, and nothing is changed.
- **Already on** when a policy comes to refuse it: it stops running, on every node within a few seconds; its
  webhook answers `404`, a chat, a form or an MCP call to it is refused, another workflow that runs it gets an
  error. The editor says why (*Not run: ...*); it cannot be turned on again while the policy refuses it.
- **Every step counts**, nested ones too: the steps in a branch, a loop, a switch's cases, and an agent's tools (an
  agent's `browse` tool counts as `browser`).
- **A credential of a refused kind** cannot be made (`403`), cannot be named in a workflow that is saved or turned
  on, and is not read by a run, a preview or a pipeline - a credential shared from another workspace included.
  Nor is an outside store of secrets of a refused kind read.

To let one workspace run commands and no other: start OpenDuct with `--allow-commands` (see
[commands](commands.md)), leave `command` and `ssh` allowed in the policy for every workspace, and give each other
workspace a policy of its own that refuses them. A workspace's own policy narrows; it never widens the one for every
workspace.

## Who sees and changes them

- Only the installation's admin sets or removes a policy; every change is in the [audit log](audit-log.md)
  (`policy.set`, `policy.removed`).
- Everyone in a workspace can read what applies to it: `GET /api/policy`.

## From a program

| Request | |
|---|---|
| `GET /api/policies` | Every policy, the kinds of steps and of credentials a rule may name (installation admin) |
| `PUT /api/policies/installation` | The policy for every workspace |
| `PUT /api/policies/<workspace id>` | A workspace's own |
| `DELETE /api/policies/<scope>` | Removed: what it limited is allowed |
| `GET /api/policy` | What applies to the workspace asked for (`x-openduct-workspace`) |

```sh
curl -X PUT https://studio.example.com/api/policies/installation \
  -H 'content-type: application/json' -H "x-openduct-csrf: $CSRF" -b "$COOKIE" \
  -d '{"steps": {"mode": "except", "names": ["command", "ssh", "javascript", "python"]},
       "credentials": {"mode": "except", "names": ["ssh"]}}'
```

`openduct workflow check` on a laptop knows no studio and checks no policy; the studio checks it again on push.
