# Tailscale

Your [Tailscale](https://tailscale.com) tailnet's devices: listed with their owner, system and when last seen, a
device approved, tagged or removed, and a run for each event Tailscale sends - a device waiting for approval, a new
one, a key about to expire.

## Source

Written by hand from Tailscale's API reference, <https://tailscale.com/api> (its OpenAPI description, read on
2026-12-04), **OAuth clients** (<https://tailscale.com/kb/1215/oauth-clients>) and **Webhooks**
(<https://tailscale.com/kb/1213/webhooks>, with its example code `docs/webhooks/example.go` in
`github.com/tailscale/tailscale` for the signature's hex). Labels and descriptions are our own words.

## Signing in

- **An OAuth client** (`tailscale_oauth`), best for workflows, as it does not expire: in the admin console,
  **Settings → Trust credentials**, a new OAuth client with the scopes `devices:core` (read and write) and, for the
  trigger, `webhooks`. Its ID and secret are traded for an hour's token whenever one is needed.
- **An API access token** (`tailscale_token`): **Settings → Keys → Generate access token**; it has its user's rights
  and expires in 1 to 90 days.

Every action works on the tailnet of the token (`-` in Tailscale's addresses).

## Actions

- **List devices** (`list_devices`): `nodeId`, `name`, `hostname`, `user`, `os`, `addresses`, `clientVersion`,
  `created`, `lastSeen`, `authorized`, `tags`, `expires` (every field with `all_fields`).
- **A device** (`get_device`): the same, for one device by its node id (or numeric id).
- **Approve a device** (`approve_device`): lets a device waiting for approval in; `approve` false takes it back.
- **Set a device's tags** (`set_tags`): in place of its tags; they must be in the tailnet's policy file.
- **Remove a device** (`remove_device`).

## Triggers

- **An event in the tailnet** (`event`): each event of the kinds in `events` (`nodeNeedsApproval`, `nodeCreated`,
  `nodeApproved`, `nodeDeleted`, `nodeKeyExpiringInOneDay`, `nodeKeyExpired`, `userNeedsApproval`, `policyUpdate`
  ...): `timestamp`, `type`, `tailnet`, `message`, and `data` (`nodeID`, `deviceName`, `managedBy`, `actor`, `url`).
  Turning the workflow on makes the webhook in Tailscale for those events (studio reached over HTTPS on port 443) and
  keeps its secret; each delivery is checked against its `Tailscale-Webhook-Signature`, and one signed more than five
  minutes ago is refused. Turning the workflow off removes the webhook. Tailscale's test events start nothing.

## Not done

Keys, the policy file, DNS, users, routes, device invites, posture, logging, and webhooks set up by hand in the admin
console (their secret is not in the credential).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - the devices, a device read with an
OAuth client's token, a device approved, an unknown device (refused), tags set, a device removed, the webhook made and
removed, a signed delivery of two events and a test, and a forged one.

```sh
openduct app check apps/tailscale --bar 80
openduct app test apps/tailscale
```
