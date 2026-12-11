# Holding runs, usage and activity: the installation's own API

Whoever runs an OpenDuct installation sometimes needs to ask something of the whole installation, not of one
workspace: stop new runs for a while, see how much was used, or check whether anything is running before an upgrade.
Three requests do that.

This API is for the operator of an installation: the person, or the operator's own script, that keeps it running.
It holds new runs during maintenance, and it gives counts of runs, AI tokens and bytes to plan capacity and cost by.
It enforces nothing: OpenDuct has no licence key and no plan, and no count stops or slows a run. Runs are held only
when the installation's admin or the holder of the installation's token asks, and OpenDuct sends these counts to no
one: they are read from the installation, on request.

| Request | What it does |
|---|---|
| `GET /api/installation/hold`, `POST /api/installation/hold` | Whether new runs are held; holding them, or releasing them |
| `GET /api/installation/usage` | Counts of runs, AI tokens and bytes, for each day and each workspace |
| `GET /api/installation/activity` | Runs going now, when the last one ran, and what is kept to run |

Two more requests are the whole installation's, but take its admin or an Admin API token the admin made, not the
installation's token: `GET`/`PUT /api/installation/keeping` ([keep nothing](keep-nothing.md)) and
`GET`/`PUT /api/installation/prices` ([what models cost](cost.md)).

## Who may use it

- **A program, with the installation's token.** Start OpenDuct with `--installation-token-file <file>` (or
  `OPENDUCT_INSTALLATION_TOKEN_FILE`). The file holds one line: a token of at least 32 characters, with no space. A
  program sends it as `Authorization: Bearer <token>`. The token is read from a file, not given on the command line,
  where anyone on the machine could read it. OpenDuct keeps only its SHA-256, and never writes it to a log.
- **The installation's admin**, signed in to the studio. A change needs the session's token, as every change does.
- **Anyone else is refused**: no token or a wrong one gets `401`, and an address that keeps sending wrong tokens is
  made to wait a minute (`429`). A member who is not the installation's admin gets `403`. A workspace's API token
  (`odapi_...`) is not the installation's token.
- **Any member signed in may read whether runs are held**, without who held them. The studio shows it on every page.
- **Every change is in the audit log**: holding (`installation.held`) and releasing (`installation.released`) are
  the installation's own entries, with who did it: the installation's token, or the admin by their address. The
  admin reads them on the Audit log page, under *Sign-ins* (`GET /api/audit?scope=installation`).

Without `--installation-token-file`, only the installation's admin, signed in, can use these requests.

## Holding runs

`POST /api/installation/hold` with `{"held": true, "reason": "Upgrade in progress"}` holds new runs. The reason is
optional: a line of at most 200 characters, shown to everyone in the studio. `{"held": false}` releases them. Holding
runs that are already held changes nothing, not even since when they are held.

**While runs are held:**

- **Nothing is lost.** A webhook's delivery, a form's answers, a chat message, an app's event, a record on a topic
  and the Run button are all still taken and kept, as always. A webhook's caller and the Run button get `202` with
  `"held": true` and a note that what was sent is kept; a form shows its thank-you page. A webhook whose caller
  usually waits for the run's answer is answered at once, and a chat says the message is kept and will be answered
  later.
- **Nothing new starts.** What was kept waits on the broker, on disk.
- **Scheduled times are skipped.** Each time that comes while runs are held is written in the workflow's history as
  *not run*, with the reason in words: "Not run: runs were on hold when this scheduled time came (...)". These times
  are never run late. A skipped time is not counted as a run, and it does not count against the workflow's success
  rate.
- **Polls wait.** A poll's time passes without asking the app, the folder, the database, the feed or the mailbox.
  The first poll after the hold asks for everything new since the last one, so nothing is missed.
- **Runs already going finish**, and are kept in their history as always. A run that waits for an approval, an
  answer or a time is not going: the answer is kept, and the run takes up again when the hold ends.
- **Renewing an app's webhook registration goes on**, so the app keeps sending its events.
- **An AI assistant's tool call** (MCP) is refused while runs are held, saying why: the assistant is waiting for an
  answer that would not come.
- **The studio says so** on every page: "Runs are on hold (Upgrade in progress). Webhooks, forms and chat messages are
  still taken and kept: they run, in the order they came, when the hold ends. Scheduled times are skipped and polls
  wait until then. Runs already going finish."

**When runs are released**, everything kept runs, in the order it came: one conversation's messages in their order,
records with the same key in their order. The hold is kept on the broker, so it outlives a restart, and in a cluster
every node holds runs within a few seconds.

```json
{
  "held": true,
  "since": "2026-12-05T09:00:00Z",
  "reason": "Upgrade in progress",
  "words": "Runs are on hold (Upgrade in progress). Webhooks, forms and chat messages are still taken and kept: ...",
  "by": "installation token"
}
```

## Usage

`GET /api/installation/usage` gives each day's counts for each workspace, and their total:

- **Runs**, by how they ended: `done` (ran through), `failed`, `skipped` (stopped at a condition) and `held` (a
  scheduled time not run because runs were held). A run that waits for a form or an approval is counted once, when
  it ends. Its history holds a record for each time it stopped and one for its end; each record's `usage` is what
  the whole run had used by then, so the last is the run's total, and `usage_before` beside it is what the records
  before had said already - which is how the counts here add nothing twice.
- **AI**: the calls AI steps and agents made, and the tokens the model said it read (`tokens_in`) and wrote
  (`tokens_out`).
- **Bytes**: what came in (what started each run, and the answers its HTTP, app and AI steps were given) and what
  went out (what those steps sent). Databases, mail, file servers and commands are not counted.

Ask for days with `from` and `to` (`YYYY-MM-DD`, UTC; the last 31 days if not said), and for one workspace with
`workspace=<id>`. Only real runs are counted: a test or a preview in the studio is not.

**Counts only, always kept.** Usage holds no record value, only numbers. It is added up from each workflow's run
history, where every run is kept with what it used - its outline too, when the installation keeps nothing
([Keep nothing](keep-nothing.md)) or the workflow keeps only its runs' steps - so the counts always equal the
history. They are kept on the broker in a topic of their own (`__openduct.usage`) for 400 days, so a restart loses
nothing and counts nothing twice. In a cluster one node adds them up and every node answers with them.

```json
{
  "from": "2026-11-05",
  "to": "2026-12-05",
  "kept_days": 400,
  "counted_to": "2026-12-05T10:15:02Z",
  "days": [
    {
      "day": "2026-12-05",
      "workspace": { "id": "01a22d2c-dc61-72e4-be6b-392501e6657e", "name": "My workspace" },
      "runs": { "done": 1, "failed": 1, "skipped": 1, "held": 0 },
      "ai": { "calls": 2, "tokens_in": 18, "tokens_out": 8 },
      "bytes": { "in": 1220, "out": 456 }
    }
  ],
  "total": {
    "runs": { "done": 1, "failed": 1, "skipped": 1, "held": 0 },
    "ai": { "calls": 2, "tokens_in": 18, "tokens_out": 8 },
    "bytes": { "in": 1220, "out": 456 }
  }
}
```

## Activity

`GET /api/installation/activity` says whether the installation is busy:

- `runs_going` and `polls_going`: runs, and polls (with renewals of app webhooks), going on this node now; `busy`
  when either is more than none.
- `last_run_began`, `last_run_ended`: the last run's times on this node since it started.
- `kept`: what is kept and not yet taken up by the workflows that are on: deliveries, form answers, chat messages,
  the Run button's runs. While runs are held, this is what will run when they are released.
- `held`: whether new runs are held.
- `trouble`: why `kept` could not be counted (then `kept` is null), else null.

```json
{
  "held": true,
  "busy": false,
  "runs_going": 0,
  "polls_going": 0,
  "last_run_began": "2026-12-05T10:14:58Z",
  "last_run_ended": "2026-12-05T10:15:01Z",
  "kept": 12,
  "trouble": null
}
```

## An upgrade without losing anything

1. Hold runs: `POST /api/installation/hold` with `{"held": true, "reason": "Upgrade"}`.
2. Wait until `GET /api/installation/activity` says `"busy": false`.
3. Stop OpenDuct, start the new release (see [upgrades](../upgrades.md)), and wait until `GET /api/status` gives
   its version.
4. Release runs: `{"held": false}`. What came in meanwhile runs, in the order it came.

Webhooks sent while OpenDuct is stopped are not answered: the caller, or a proxy in front of it, tries again.
