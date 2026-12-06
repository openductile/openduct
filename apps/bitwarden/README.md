# Bitwarden

A [Bitwarden](https://bitwarden.com) organization through the Bitwarden Public API: its members, groups and collections - invited, changed, revoked and removed - with its policies, subscription and event log. The Public API manages the organization; it does not read or write vault items.

Made with `openduct app from-openapi` from the Public API's own description, published inside <https://bitwarden.com/help/api/> (OpenAPI 3.0, fetched 2026-11-28). The description's licence is AGPL-3.0 (<https://github.com/bitwarden/server>), so none of its text is kept: the labels and descriptions are our own words. Signing in, the addresses and the paging are from <https://bitwarden.com/help/public-api/> (read 2026-11-28).

## Signing in

- **An organization's API key (US cloud)** (`bitwarden`) and **(EU cloud)** (`bitwarden_eu`): the organization's `client_id` and `client_secret`, which an owner sees in the Admin Console under **Settings > Organization info > View API key**. They are traded for a token at `identity.bitwarden.com/connect/token` (or `identity.bitwarden.eu`) with `grant_type=client_credentials` and `scope=api.organization`, as Bitwarden documents; the token is sent as `Authorization: Bearer`. The Public API is for Teams and Enterprise organizations.

## Actions

- **List members** (`list_members`): The organization's members, each with their email, role and status.
- **Get a member** (`get_member`): One member - their email, role, status and collections.
- **Invite a member** (`invite_member`): Invites someone to the organization by email, with a role, groups and collections.
- **Change a member** (`update_member`): Changes a member's role, groups and collections.
- **Revoke a member** (`revoke_member`): Takes a member's access away without removing them; Restore a member gives it back.
- **Restore a member** (`restore_member`): Gives a revoked member their access back.
- **Remove a member** (`remove_member`): Takes a member out of the organization; their own account stays.
- **Invite a member again** (`reinvite_member`): Sends the invitation email again to someone who has not accepted yet.
- **List a member's groups** (`list_member_groups`): The ids of the groups a member is in.
- **Set a member's groups** (`set_member_groups`): Says which groups a member is in; those not named are left.
- **List groups** (`list_groups`): The organization's groups.
- **Get a group** (`get_group`): One group, with the collections it may reach.
- **Create a group** (`create_group`): Makes a new group, with the collections it may reach.
- **Change a group** (`update_group`): Renames a group or changes the collections it may reach.
- **Delete a group** (`delete_group`): Removes a group for good; its members stay.
- **List a group's members** (`list_group_members`): The ids of the members in a group.
- **Set a group's members** (`set_group_members`): Says which members a group has; those not named are taken out.
- **List collections** (`list_collections`): The organization's collections, with their ids (their names are encrypted and not given).
- **Get a collection** (`get_collection`): One collection, with the groups that may reach it.
- **Change a collection** (`update_collection`): Changes which groups may reach a collection, and its external id.
- **Delete a collection** (`delete_collection`): Removes a collection for good; the items in it stay in the organization.
- **List events** (`list_events`): The organization's event log - who did what and when - within a time, by one user or about one item if given.
- **List policies** (`list_policies`): The organization's policies, and whether each is on.
- **Get a policy** (`get_policy`): One policy by its kind - whether it is on, and its settings.
- **Get the subscription** (`get_subscription`): The organization's subscription: its seats for the password manager and for secrets.

## Triggers

- **Something happened in the organization** (`new_event`): Each new entry of the organization's event log - a sign-in, an item changed, a member invited - asked for every few minutes.

The poll asks for the last day's events and starts a run for each not seen before; the first poll starts from now. Bitwarden's event kinds are numbers (1000 a sign-in, 1100 an item made ...): its help lists them.

## Not done

- The organization's import, its subscription changed, and policies changed (3 more operations of the description).
- Self-hosted Bitwarden (`https://your.domain.com/api`, with its own identity address) and the US government cloud.
- Vault items and secrets: they are encrypted on the person's device, and not part of this API (the Vault Management API runs on the person's own machine).

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges made from the API description's schemas (`tests/`), with made-up values: what each request must send, and an answer that fits; the event log over two pages, the trigger's poll, the EU address. The trade of the API key for a token is not recorded (a recording starts with the token).

```sh
openduct app check apps/bitwarden --bar 80
openduct app test apps/bitwarden
```
