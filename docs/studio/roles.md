# Roles, and roles of your own

Every member has a role in each workspace they are in:

| Role | May |
|---|---|
| **Viewer** | look: workflows, runs, credentials' names, files, tables |
| **Editor** | look, and build, change, try, turn on and off and run workflows and pipelines; change credentials, files, tables and variables |
| **Admin** | all an editor may, and manage members and roles, read the audit log, change the workspace's settings |

## Custom roles

*Members → Custom roles → Make a role* (the workspace's admins, or anyone allowed to manage members): a name, and
what the role may do beyond looking. Then give it to someone in *Members*, as a built-in role is given.

| Permission | What it allows |
|---|---|
| Build and change workflows (`edit_workflows`) | make, change, try and delete workflows and pipelines that are off; restore a version; custom apps, forms, folders and tags; check, test and package code steps |
| Turn workflows on and off (`publish_workflows`) | turn workflows and pipelines on and off; promote, roll back and deploy; change, restore or delete one that is on |
| Run workflows by hand (`run_workflows`) | run a workflow now, run one of its past runs again, chat with it; run set-aside records again, or mark them done |
| Add and change credentials (`edit_credentials`) | credentials, and connecting apps at the vendor |
| Change files, tables and variables (`edit_data`) | lookup files, data tables, variables, file links, the addresses e-mail is not sent to |
| Manage members and roles (`manage_members`) | add and remove members, give roles, make roles |
| Read the audit log (`read_audit`) | the workspace's audit log |
| Change the workspace's settings (`manage_settings`) | its name, alerts, API and MCP tokens, environment, Git, embedding, testing safely, the two-factor requirement |

A **Builder** with *Build and change workflows* and *Run workflows by hand* changes and tries workflows, but a person
with *Turn workflows on and off* decides what runs: **a workflow that is on runs what is saved**, so changing,
restoring or deleting one that is on takes that permission too - the builder turns it off first, or asks.

## From an identity provider's groups

A rule of the sign-in file can give a custom role in place of a built-in one, by its name
([signing in with an identity provider](sign-in.md#who-comes-in-and-with-what)):

```yaml
roles:
  - { group: "*", workspace: Engineering, role: viewer }
  - { group: release-managers, workspace: Engineering, custom_role: Publisher }
```

The workspace makes the role first; a rule naming a role the workspace has not gives nothing by it (and OpenDuct's
log says so). Where a person's groups give two roles in one workspace, the one that allows more is kept - a built-in
role when they allow as much. Members shows a role given this way as *from the identity provider's groups*.

## What keeps it closed

- A request the table above does not name is open to a custom role only if it holds every permission of the
  built-in role the request needs; a request added to the studio later is therefore closed to custom roles until it
  is named.
- No one gives more than they have: someone managing members through a custom role makes and gives only roles whose
  permissions they hold themselves, and does not change their own role or the role they hold.
- A role someone holds cannot be removed, whether it was given by hand or by a provider's group; give them another
  first. A workspace has at most 50 custom roles.
- API tokens, an embedded frame's session and the admin token keep the roles they were made with.
- The page offers what the person may do; the studio checks every request whatever the page offers.
