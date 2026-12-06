# Google Tag Manager

[Google Tag Manager](https://tagmanager.google.com) accounts and containers, and a container's published version as a
whole - its tags, triggers and variables - to keep, compare or check. It only reads.

## Source

Written by hand from Google's [Tag Manager API v2 reference](https://developers.google.com/tag-platform/tag-manager/api/reference/rest)
(accounts, containers, versions.live, version_headers) and its discovery document
(`https://tagmanager.googleapis.com/$discovery/rest?version=v2`, revision 20261202), read on 2026-12-04. Labels and
descriptions are our own words.

## Signing in

**Sign in with Google (Tag Manager, read only)** (`google_tag_manager`), as a person with at least read access to the
containers. Scope: `https://www.googleapis.com/auth/tagmanager.readonly` - nothing is changed or published.

### Registering this installation with Google (once, by its admin)

1. In the [Google Cloud console](https://console.cloud.google.com), make (or pick) a project and turn on the
   **Tag Manager API**.
2. **APIs & Services → OAuth consent screen**: set it up (Internal, for your own Google Workspace; External
   otherwise), with the scope above.
3. **APIs & Services → Credentials → Create credentials → OAuth client ID**: a **Web application**, with the
   authorised redirect URI shown in OpenDuct under **Settings → App sign-ins** (`https://<your studio>/oauth/callback`).
4. Copy its **Client ID** and **Client secret** into **Settings → App sign-ins → Google Tag Manager**. One OAuth
   client serves every Google app of this installation: give it each app's scope, and the same ID and secret to each.

## Actions

- **List my accounts** (`list_accounts`) and **List an account's containers** (`list_containers`): each container's
  `publicId` (`GTM-...`), name, `containerId` (the number the other actions take) and where it is used.
- **Get a container's published version** (`get_live_version`, the default): the live version whole -
  `containerVersionId`, `name`, `container`, and every `tag`, `trigger`, `variable`, `folder`, `builtInVariable` and
  `customTemplate` - as Tag Manager's API gives it (close to, but not the same file as, Tag Manager's own export).
- **List a container's versions** (`list_versions`): each with its id, name and numbers of tags, triggers and
  variables.

## Triggers

- **A new version of a container** (`new_version`): each new version - made when someone submits or publishes their
  changes - asked every hour, with its id, name and counts. The first look only notes the versions already there.
  Tested with recorded exchanges only (added 2026-12-04).

## Not done

- Workspaces, changing tags, creating and publishing versions, and users (they need wider scopes).

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - accounts over two pages, a
container, its published version, its versions, and a container never published.

```sh
openduct app check apps/google_tag_manager --bar 80
openduct app test apps/google_tag_manager
```
