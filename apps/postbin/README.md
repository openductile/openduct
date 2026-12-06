# PostBin

Throwaway addresses (bins) from [PostBin](https://www.postb.in) that keep whatever is sent to them, to see exactly
what a workflow - or another service's webhook - sends before pointing it at the real thing.

Written by hand from PostBin's API documentation: <https://www.postb.in/api> (fetched 2026-11-28; the
documentation carries no open licence, so labels and descriptions are our own words).

## Signing in

- **No sign-in** (`postbin`): PostBin needs no account and no key. Anyone who knows a bin's id can read it, so
  send nothing private to a bin.

## Actions

- **Make a bin** (`create_bin`): gives its id; its address is `https://www.postb.in/<id>`. A bin is gone after 30
  minutes.
- **Look up a bin** (`get_bin`), **Delete a bin** (`delete_bin`).
- **Send data to a bin** (`send_to_bin`): gives the id PostBin answers a request with.
- **Look up a request** (`get_request`): its method, headers, query, body and where it came from.
- **Take the oldest request** (`shift_request`): gives the oldest request and removes it, so requests can be read
  in the order they were sent without keeping their ids.

## Not done

- A trigger: a bin lives 30 minutes, too short to start workflows from.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the documentation's requests and answers (`tests/`). The refusal is the documentation's
own ("No such bin").

```sh
openduct app check apps/postbin
openduct app test apps/postbin
```
