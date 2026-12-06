# Demio

Webinars in [Demio](https://www.demio.com): the events and their sessions, registering a person for one, and who
attended.

Hosts, paths and fields come from Demio's own API reference, "Public Demio API",
<https://publicdemioapi.docs.apiary.io/> (its API Blueprint read 2026-11-28). It states no licence, so its wording
is not reused: the labels and descriptions here are our own. Written by hand.

## Signing in

- **An API key and secret** (`demio`): in Demio, **Settings → API**, copy the API key and the API secret. They go on
  each request as the `Api-Key` and `Api-Secret` headers.

## Actions

- **Check the key** (`ping`): whether the pair is taken, and whether it is a sandbox pair.
- **List events** (`list_events`): the events that are not canceled, each with its next session - or only the
  `upcoming`, `past` or `automated` ones. **Look up an event** (`get_event`) gives one with all its sessions;
  **Look up a session** (`get_session`) one session.
- **Register a person** (`register`): by the event's id or the address of its registration page, for one session or
  the next; the answer holds the person's own link to join.
- **List a session's participants** (`list_participants`): everyone of a session, or those of one status (`attended`,
  `did not attend`, `completed`, `left early`, `banned`), with what they answered on registering.

## Not done

- An event's own custom registration fields: Demio takes each under the field's own identifier, which differs from
  event to event; **Register a person** sends the fields Demio predefines (last name, company, website, phone number,
  GDPR).
- A trigger: the reference describes no webhooks, and its lists are of one session at a time.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the reference's requests and answers (`tests/`), the refusals in the words the reference
gives ("Authorization failed", "Event not found", "Name must be more than 2 symbols", "Wrong Email format"), with
made-up people on reserved domains.

```sh
openduct app check apps/demio
openduct app test apps/demio
```
