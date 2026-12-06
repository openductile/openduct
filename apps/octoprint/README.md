# OctoPrint

Your [OctoPrint](https://octoprint.org)'s 3D printer: the job now printing and its progress, the printer's state and
temperatures, the last error, the files, a print started, paused, resumed or cancelled, and a run each time the
printer's state changes.

## Source

Written by hand from OctoPrint's REST API documentation, <https://docs.octoprint.org/en/master/api/> (read on
2026-12-04): General information, Job operations, Printer operations and File operations; the shape of a refusal
(`{"error": "..."}`) from its source (`src/octoprint/server/__init__.py`, 2.0.2). No `X-OctoPrint-Api-Version` header is
sent, so OctoPrint 1.x and 2.x answer alike. Labels and descriptions are our own words.

## Signing in

- **Address**: your OctoPrint's, such as `http://octopi.local`. On your own network, OpenDuct reaches it only when
  started with `--allow-private-network`.
- **API key**: a key for a user allowed to see the status and to print - **User Settings → Application Keys** (or
  **Access → API Key**). It is sent in the `X-Api-Key` header.

## Actions

- **The job now** (`get_job`): the file (`job.file.name`, `display`, `path`), `estimatedPrintTime`, filament, and
  `progress` (`completion` in percent, `printTime` and `printTimeLeft` in seconds), with the `state`.
- **Start, pause, resume or cancel the print** (`control_job`): `what` is `start`, `pause`, `resume`, `toggle`,
  `cancel` or `restart` (a paused print from the beginning). OctoPrint answers 409 when it does not fit the state.
- **The printer's state and temperatures** (`get_printer`): `temperature.tool0`, `bed` (`actual`, `target`) and
  `state` (`text`, and `flags`: `operational`, `printing`, `paused`, `error`, `ready` ...).
- **The last error** (`last_error`): `error`, `reason` (`firmware`, `timeout`, `connection` ...), `consequence`
  (`emergency`, `disconnect`, `cancel`, or none) and `faq`.
- **List files** (`list_files`): every file and folder, with folders' `children`.
- **Print a file** (`print_file`): selects it by its `path` (on `local` or `sdcard`) and starts printing it, or only
  selects it.

## Triggers

- **The printer's state changed** (`state_changed`): asked for every minute; each new state (`Printing`, `Paused`,
  `Operational`, `Error`, `Offline` ...) runs once, with the job and the progress.

## OctoPrint's own events, sent to a workflow

OctoPrint sends nothing over HTTP by itself, but runs a command on each event you subscribe to (its **Events**
documentation, <https://docs.octoprint.org/en/master/events/>). A workflow with a webhook trigger gets them with
`curl`, in `config.yaml` (OctoPrint restarted after):

```yaml
events:
  subscriptions:
    - name: Send to OpenDuct
      event: [PrintDone, PrintFailed, PrintCancelled]
      type: system
      shell: true
      command: >-
        curl -s -m 10 -H "x-openduct-token: <the workflow's token>" --data-urlencode event={__eventname}
        --data-urlencode file={name} --data-urlencode seconds={time} --data-urlencode at={__now}
        https://<your studio>/hooks/<the workflow's address>
```

Each value is quoted for the shell by OctoPrint, and the workflow reads the form's fields (`value.event`,
`value.file` ...). Use only placeholders every subscribed event has: `{__eventname}`, `{__filename}`,
`{__progress}`, `{__now}` always; `{name}` and `{time}` for PrintDone, PrintFailed and PrintCancelled;
`{error}` for Error (whose `reason` and `consequence` may be missing - read them with **The last error**). `{__data}`
is the payload as Python writes it, not JSON: leave it out. A placeholder the event lacks stops the command, and
OctoPrint logs it.

## Not done

Uploading files, the printer's head, bed, tool and SD card commands, G-code sent by hand, connection settings,
timelapses, slicing, users, settings, and the webcam: OctoPrint's API serves no picture - a camera's snapshot comes
from its streamer's own address.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the job a quarter done, a pause
and a cancel, a pause refused (409), the printer's temperatures, a firmware error, the files with a folder, a file
printed, and a state change polled.

```sh
openduct app check apps/octoprint --bar 80
openduct app test apps/octoprint
```
