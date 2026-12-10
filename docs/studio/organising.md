# Finding and keeping work in order

A workspace with a few workflows needs nothing more than its search. One with hundreds needs places to put them and
ways to find them again. This page covers folders and tags; a workflow's versions, named, compared side by side and
restored; and what uses what.

## Folders

Folders hold workflows, and other folders. On the **Workflows** page:

- **New folder** makes one in the folder you are in. A folder's name is 1 to 80 characters, without `/`, and two
  folders side by side have different names (`Billing` and `billing` count as the same).
- Click a folder to open it. The trail above the list (*All workflows / Clients / Acme*) takes you back up.
- A folder's buttons **rename** it, **move** it into another folder (or to the top), and **delete** it. Deleting a
  folder deletes no workflow: what it held - workflows and folders - goes up to the folder it was in. If a folder
  would land beside one of the same name, the studio says so and deletes nothing: rename one first.
- A workflow's **folder button** (on its tile) moves it, and changes its tags, in one small form.

Limits: folders go at most **5 deep** (a folder at the top is 1 deep; moving a folder counts the folders in it), and
a workspace has at most **1,000** folders.

Where a workflow is kept is the studio's, not the workflow's: moving one saves no new version, and its runs, its
webhook address and its schedule are unchanged.

## Tags

A tag is a word or two on a workflow or a credential: `billing`, `EU clients`, `waiting on IT`. A workflow or a
credential has up to **20** tags, each 1 to 40 letters, digits, spaces, `-`, `_` and `.`; a workspace uses at most
**500** different ones. Tags are told apart without regard to case, and a tag the workspace already has keeps the
spelling it was first given.

- On the **Workflows** page, the tags in use are buttons above the list: choosing one or more shows the workflows
  that have all of them, from every folder, each with the folder it is in.
- The search box looks at names and tags, in every folder.
- On the **Credentials** page, a credential's tag button changes its tags, and the tags above the table narrow the
  list.

Like folders, tags save no version and change no run.

## Versions: named, side by side, restored

Every save of a workflow is a version. In the editor's **Versions** view:

- **Name it** gives a version a name (up to 80 characters, each name once in a workflow) and an optional note (up to
  500): *Before the price change*, *as it ran in May*. An empty name takes it off.
- **Compare** puts two versions side by side (the newest and the one before it, unless you choose others), or
  **Compare with the newest** from a version's row. Each side lists its steps in its own order - inside branches,
  switches and loops too, with where each one is (*Check stock › then*) - marked **added**, **removed**, **changed**
  or left plain when it is the same. Under them, each changed step's settings before and after, and the workflow's
  own settings that changed (what starts it, *Stop a run after*, the description ...). A step is known by its name,
  so a renamed step shows as one removed and one added; a step moved elsewhere says from where.
- **Open in the editor** puts a version in the builder as changes not yet saved: to look at, try, or save as the
  newest.
- **Restore** saves an earlier version again as the newest. Nothing is lost: the versions in between stay, and the
  history says *Rollback to v3 (Before the price change)*. A workflow that runs goes on running, with the version
  restored. A workspace that takes changes only by push or promotion refuses it, as it refuses an edit.

## What uses what

Before a credential is changed or a variable taken away, it helps to know which workflows would feel it.

- The editor's **Uses** view lists what the workflow's saved version uses of the workspace: its **credentials**,
  **apps** (its trigger's and its steps'), the **workflows it runs** (and the one whose failure starts it),
  **variables** (`{{ vars.region }}`), the **topics it reads** (its trigger) and **writes** (its topic steps), its
  **data tables** and **lookup files**. One the workspace does not have is marked *missing*: a run that reaches it
  fails. Under them, the workflows that **use this one** - run it, are started by its failure, or read a topic it
  writes - and those whose topics start it; a click opens one.
- The **Credentials** page says beside each credential which workflows use it, or *Not used*.

What is found is what the definition names as it is written: a credential or a variable named by a formula
(`credential: "{{ vars.which }}"`) is worked out in the run, so only the variables the formula reads are known here.
Steps inside branches, switches, loops and an agent's tools are all looked at.

## The same through the API

Every member can read folders, tags and versions; changing them needs an editor's role. With an
[API token](../cicd.md) or a signed-in session:

| Request | Does |
|---|---|
| `GET /api/folders` | The folders (each with its whole name, depth, and how many workflows and folders it holds) and the tags in use |
| `POST /api/folders` `{"name": "Acme", "parent": "<folder id>"}` | Makes a folder (`parent` left out or `null`: at the top) |
| `PUT /api/folders/<id>` `{"name": "...", "parent": "..."}` | Renames it, moves it, or both |
| `DELETE /api/folders/<id>` | Deletes it; what it held goes up a level |
| `PUT /api/workflows/<id>/folder` `{"folder": "<folder id>"}` | Moves a workflow (`null`: to no folder) |
| `PUT /api/workflows/<id>/tags` `{"tags": ["billing"]}` | Sets a workflow's tags (`[]`: none) |
| `PUT /api/credentials/<name>/tags` `{"tags": ["billing"]}` | Sets a credential's tags |
| `GET /api/tags` | The same as `GET /api/folders` |
| `PUT /api/tags/<tag>` `{"name": "finance"}` | Renames a tag on every workflow and credential that has it |
| `DELETE /api/tags/<tag>` | Takes a tag off everything that has it |
| `PUT /api/workflows/<id>/versions/<n>/name` `{"name": "...", "note": "..."}` | Names version `n` (an empty name takes it off) |
| `GET /api/workflows/<id>/compare?from=<n>&to=<n>` | Two versions compared: `settings`, `steps` (each with its `fields` before and after), `left` and `right` (each side's steps in order, marked), `reordered`, `same` |
| `POST /api/workflows/<id>/versions/<n>/restore` | Saves version `n` again as the newest |
| `GET /api/workflows/<id>/uses` | What a workflow uses (each name with `there`: whether the workspace has it), `used_by` and `fed_by` |
| `GET /api/dependencies?credential=<name>` | The workflows that use a credential; also `app=`, `workflow=<id>`, `variable=`, `topic=`, `table=`, `file=` |
| `GET /api/dependencies` | Every name of every kind, each with the workflows that use it |

`GET /api/workflows/<id>/versions` gives each version's `name` and `note`. `GET /api/workflows` gives each
workflow's `folder`, `folder_path` and `tags`, and narrows the list by its query: `folder=<id>` (that folder's own), `folder=<id>&deep=true` (with the folders in it), `folder=top` (in no folder),
`tag=billing` (again for more: all of them), and `q=<words>` (each in the name or a tag).

```sh
curl -s -H "Authorization: Bearer $OPENDUCT_TOKEN" \
  "https://flows.example.com/api/workflows?tag=billing&q=invoice"
```
