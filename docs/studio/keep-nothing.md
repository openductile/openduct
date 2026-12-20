# Keep nothing: what an installation keeps of its runs' values

An installation keeps the values its runs see in one of two ways, the same for every workspace and workflow:

- **Keep nothing** (`none`): runs do their work, but nothing they read, send or work out is kept on the disk. Each
  run is kept as an outline: when it started and ended, how it ended, the step it ended at, each step's name, kind,
  tries and time, and counts.
- **Keep run data and tables** (`all`): runs are kept whole, failed records are set aside, and data tables and
  agents' memories are on - as each workflow says ([runs](runs.md)).

A new installation keeps run data and tables; its admin can turn keeping off.

Every page of the studio says which it is: "This workspace keeps no record values" or "This workspace keeps run data
and tables".

## What is kept, in each

| | **Keep nothing** | **Keep run data and tables** |
|---|---|---|
| Workflows, their versions, credentials (sealed), variables, settings, members, files you upload to build with (lookup files, documents to answer from) | Kept | Kept |
| The audit log | Kept | Kept |
| A run's history | Its outline only. No input, no step results, nothing a step logged, no saved run data, no error words: an error is kept as its kind (`answered`, `timed out`, `unreachable`, `refused`, `stopped`, `may have arrived`, `failed`) and, for an answer, its status code, and says them in its words' place: *answered 403; its words are not kept*, *answered 504: may have arrived; its words are not kept*. A step whose request changes something and may have arrived keeps `may_send_twice` ([a write is never repeated blindly](runs.md#a-write-is-never-repeated-blindly)) | Whole runs, as `keep_runs` says |
| A workflow's goal, measured ([a goal with a number](goals.md)) | Kept with the outline: whether it was met, the measured numbers and the sentence - counts, never a record's own value. The formula's own words for why it could not be worked out are left out | Kept with the run |
| What a run used: its AI calls and tokens, the name of the model that used them, bytes in and out | Kept with the outline: counts and a name, never a value. A run's cost is worked out from them when it is read ([what a run cost](cost.md)) | Kept with the run |
| Replaying a kept run, and keeping a run as a case ([kept cases](cases.md#replaying-a-kept-run)) | Refused: there is no input and no result to replay, and nothing of a run is put into a workflow | On: a person replays a run, or keeps it as a case, masked |
| An AI agent's whole exchange ([AI agents](ai-agents.md)) | Not kept: the outline holds the step's token counts and the model's name only | Kept with the run, masked as the requests were, up to 512 KiB |
| A failed record | Not set aside. The workflow `on_failure` names still gets it as the run fails, so it can tell someone or send it on. There is no "Run again" | Set aside in CatchErr until it is run again |
| Data tables (their vectors, and searches by meaning in them, too), a workflow's state, an agent's memory kept by OpenDuct, a conversation's record an [intake step](intake.md) keeps in a data table or on the broker, an `only_new` step's memory of what it has seen, a workflow's spend for the day (`budget.per_day`), the keys of a webhook that [treats repeats as one](triggers.md#repeats-taken-as-one) and their answers | Off. A workflow that uses one is refused when it is saved, checked or turned on, saying what "needs Keep run data and tables"; one saved before does not run | On |
| A run's file shared by link ([files](files.md#sharing-a-file-by-link)) | Refused: a workflow whose `share_file` step has no `via` is refused when it is saved, and links made before are not served. Through a store of the customer's own (`via`), as today | Kept until its link ends, at most 7 days |
| A workflow started by another workflow's set-aside failures | Refused (there are none): name it in that workflow's `on_failure` instead | As today |
| A chat | Earlier turns are held in the engine's memory for the open conversation only: forgotten 30 minutes after its last message, and at a restart. The chat page says so | Kept with its runs |
| The answer a caller waits for (a webhook's *Respond*, a chat's reply, a tool's answer) | Held in memory until it is read, at most 10 minutes | Read from the run's history |
| A run that waits (a form, an approval, an agent's call a person approves first, a call) | Its record - where a waiting agent stood among it - and the answer given to it, are kept sealed with the studio's key, only until it goes on or its time runs out - at most 30 days, whatever the workflow asks - and then deleted within a minute or so. Its page shows what the workflow chose to show, and says it is not kept | Kept as today |
| A run's journal of its steps, for a run cut short to go on from where it was ([runs](runs.md#a-run-cut-short-and-run-again)) | Sealed with the studio's key and bound to its run; taken away once the run is in its history, and kept 24 hours at most. With no key to seal with, none is kept, and a run cut short runs from its first step | Kept the same way, not sealed |
| The events that start runs (a webhook's call, a form, a message, a run by hand) | Deleted once the run has read them, within a minute | Kept for the topic's retention |
| Other topics (a `topic` step's records, files runs make) | Deleted once every workflow started by the topic has run them, and at most an hour after they were written | Kept for the topic's retention |
| Previews | The sample input only: a preview on the last real record is refused | As today |
| The engine's log, traces and lineage | No record value at `warn` and above; traces and lineage keep an error's kind only | The same log; traces and lineage keep an error's first words |

## Choosing

- When the program starts: `openduct start --keep-values none` (or `all`), or `OPENDUCT_KEEP_VALUES`.
- While it runs, by the installation's admin - in the studio's API, so a console in front of it can offer the switch:

  ```
  GET /api/installation/keeping          {"mode": "none", "words": "This workspace keeps no record values", "by": ..., "at": ...}
  PUT /api/installation/keeping          {"mode": "all"}
  PUT /api/installation/keeping          {"mode": "none", "delete_kept": true}
  ```

  Anyone signed in can read it; only the installation's admin (or an Admin API token its admin made) changes it.
  The change is at once, on every node of a cluster within seconds, and in the audit log. The admin's choice is kept
  and wins over `--keep-values` at the next start.
- **Turning keeping on** keeps from that moment: nothing earlier exists to keep.
- **Turning keeping off** deletes, for good, what was kept: every run's history, set-aside failures, data tables and
  workflows' state, agents' memories, the files runs made and those shared by link (every link revoked), runs'
  journals, and the runs' traces and lineage. So it must be confirmed
  (`"delete_kept": true`); without it the request is refused. Workflows, credentials, uploaded files, settings, the
  audit log and the engine's own log stay. Asked again while off, it deletes again.

`--trim-every-secs` (or `OPENDUCT_TRIM_EVERY_SECS`, 60 by default) says how often, keeping nothing, what runs are
done with is taken from the disk.

## Good to know

- **A cluster.** An answer or a chat's turns are held on the node that ran the run: a caller waiting on another node
  is given the run's outline, and a chat's earlier turns are those its own node saw.
- **A poll's finds** (a feed, a folder, a table read for new rows) are kept until the next poll, which needs them to
  know what is new.
- **A run that waits longer than an hour** for a file a step made earlier: the file is gone after an hour.
- **A reader outside OpenDuct** of a topic workflows write has an hour to read it.
- A restart in Keep nothing does not delete what was kept before: turning keeping off, confirmed, does.
