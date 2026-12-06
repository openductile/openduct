# Google Groups

Who is in a Google Workspace account's groups: members added (people, groups or outside addresses), made managers
or owners, taken out and checked, and the groups listed - such as each new starter added to `all-staff` and their
team's group, or each leaver taken out of every group.

It asks Google for two permissions only - to manage group members, and to read groups - so a workflow that only
handles memberships never holds a sign-in that can change users, passwords or organisational units. For those, the
**Google Workspace Admin** app (`google_workspace_admin`) asks for more.

## Source

Written from Google's own description of the Admin SDK Directory API (its discovery document,
<https://admin.googleapis.com/$discovery/rest?version=directory_v1>, revision 20261202), read on 2026-12-04:
`groups.list`, `groups.get`, `members.list`, `members.insert`, `members.patch`, `members.delete`,
`members.hasMember`, the scopes each takes, and Google's `{error: {code, message}}` refusals. Labels and descriptions
are our own words.

## Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), enable the **Admin SDK API** for a project.
2. Under **APIs & Services → Credentials**, create an **OAuth client ID** (a web application) with the redirect URI
   shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
3. On the consent screen, add the scopes `https://www.googleapis.com/auth/admin.directory.group.member` and
   `https://www.googleapis.com/auth/admin.directory.group.readonly`.
4. Copy the client ID and secret into **Settings → App sign-ins → Google Groups**.

## Connecting an account

Under Credentials, add a Google Groups credential and **Connect** as a Workspace admin - a super admin, or an admin
with the **Groups** privilege. Groups are named by their email address (`sales-team@example.com`).

## Actions

- **Add someone to a group** (`add_member`, the default): a person, a group or an outside address, as `MEMBER` (the
  default), `MANAGER` or `OWNER`. Someone already in the group is refused with "Member already exists.".
- **Change a member's role** (`update_member`), **Take someone out of a group** (`remove_member`).
- **A group's members** (`list_members`), **Is someone in a group** (`is_member`: directly, or through a group in it).
- **List groups** (`list_groups`: the whole account's, one domain's, or those one person is in), **Get a group**
  (`get_group`).

## Not done

- Making, renaming and deleting groups, and their settings (who may post, moderation): they need the broader
  `admin.directory.group` scope - use the Google Workspace Admin app.
- Groups made by people outside Workspace admin (consumer Google Groups at groups.google.com).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - groups listed for the account and
for one person, a group read, members listed, added, made manager, taken out and checked, and a refusal in Google's
words.

```sh
openduct app check apps/google_groups --bar 80
openduct app test apps/google_groups
```
