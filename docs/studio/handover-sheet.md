# A handover sheet for each workflow

A workflow that works is not yet one a client can rely on. Before they say yes, a business owner asks what it does,
what happens when something breaks, and who would know. The next person on the team asks the same on their first
day. The **handover sheet** answers on one page, in plain words, and it is made from the workflow itself, so it is
never out of date.

```
$ openduct workflow sheet refunds.yaml
$ openduct workflow sheet refunds.yaml --out refunds-handover.pdf
```

The first prints the sheet as Markdown; `--out` writes Markdown, or a PDF when the name ends in `.pdf`.

## What is on it

| Section | What it says | Where it comes from |
|---|---|---|
| What it is for | The description, the goal with its number, and how the runs went against it | `description`, [`goal`](goals.md), the run history |
| What starts it | The trigger in a sentence: a form, a schedule, a request to its address and how that is signed | `trigger`, `triggers` |
| What it reads and sends | Each step that reaches outside: the service, the credential by name, the fields its settings name, and which of them look personal | the steps, and the apps' own definitions |
| The cases it handles differently | Every `if`, `switch` case and `where`, with its condition in words and what happens then | the steps |
| When something fails | For each step that reaches outside: how often it is tried and what happens after the last try; what undoes a step; how long a form or an approval waits; where failed runs go and which workflow is told | `retry`, `on_error`, `undo`, `timeout`, `on_failure`, `catcherr` |
| How it is tested | The [kept cases](cases.md) by name with how each went, and the branches no case takes | `cases:` and the folder of cases beside the file |
| What it relies on | Apps and their hosts, models, other services, credentials, other workflows, data tables, and the values of a first step called `settings` | the steps |
| Who looks after it | The workspace's admins | the studio |

## How the words are made

No model writes the sheet. The same workflow always gives the same sheet, and nothing in it comes from the clock.

A condition is put into words when it has one of the common shapes: a comparison (`>` is "is over", `>=` "is at
least", `<>` "is not"), `And`, `Or`, `Not`, `IsBlank` and `Contains`, over fields, numbers and text.
`{{ And(value.amount > 500, Not(IsBlank(value.phone))) }}` reads "the amount is over 500 and the phone is filled
in". A condition of any other shape is shown as it was written, between backticks, so the sheet is never wrong about
it.

A field **looks personal** by its name (`email`, `phone`, `address`, `first_name`, `date_of_birth`, words for
health), or because the trigger's form declares it an e-mail address or a phone number. Nothing is run and no
content is read to decide it.

The sheet holds definitions and counts. It never holds a value from a run.

## What it does not know from a file

Made from a file, the sheet says so where the answer is in the studio: the runs so far, the version, and who
administers the workspace. It does not guess.

- **The kept cases are tried first**, as test runs that send nothing and ask no model, so the sheet can say which
  passed and which branches no case takes. `--no-cases` leaves them untried: the sheet then lists them and says the
  branches they take are not known.
- **From the studio**, a person signed in reads the sheet of a workflow's newest version at
  `GET /api/workflows/<id>/sheet` (`{ markdown, version }`): it names the version and the day it was saved, counts
  the newest 500 runs against the goal, and names the workspace's admins. A read starts no runs, so there the cases
  are listed, not tried.

## Not yet

- A **Handover sheet** button in the editor.
- The apps' pinned API versions with their support dates, and the result against a baseline: both wait for the
  features that hold them.
- Where the alerts go: the sheet names the admins only.
