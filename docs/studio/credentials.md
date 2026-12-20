# Credentials: personal, shared, kept in a store of secrets

A credential is kept in one workspace, sealed, and never shown back. This page is about **who** may use one in a
workflow, **where**, and keeping its values in **a store of secrets** you already run. For what a credential holds,
see [Credentials](../studio.md#credentials).

## The workspace's, or personal

- **The workspace's** (the default): every workflow of the workspace may use it. Anyone who may change credentials
  there changes it.
- **Personal** - tick *Personal* when you add it: only workflows **you** saved use it, and those of the people you
  share it with. Only you change it or share it. The others in the workspace see its name and kind, never its values,
  and cannot name it in a workflow.

## Sharing

*Credentials → Share* (your personal credentials, and the workspace's):

| Shared with | What it allows |
|---|---|
| **People** (a personal credential) | workflows they save use it, as yours do. Each must be in the workspace, or in one it is shared with. |
| **Other workspaces** | their workflows find it under its name. You share only with a workspace where you may change credentials. A workspace that has a credential of that name keeps its own: sharing is refused. |

A credential shared with a workspace is listed there as *Shared from …*; it is changed only where it is kept. Ending a
share ends it for the next run.

## Used only where allowed

A run reads a credential through these rules every time, not only when the workflow is saved:

1. **Where**: the workspace's own credential of the name, else one shared with the workspace. A workspace never sees
   a credential that is not its own or shared with it.
2. **As whom**: a workflow's runs act as the person who saved the version that runs. A personal credential is used
   only when that person is its owner or someone it is shared with. A preview acts as the person previewing.
3. **No one's**: what acts as no person - pipelines, Git deploys, alerts, a webhook's check - uses the
   workspace's credentials and those shared with it, never a personal one.

Saving a workflow that names someone else's personal credential is refused with the reason, so is saving
someone else's workflow that uses one (the workflow would act as you). A workflow turned on is checked again against
who saved it. A credential's name written as a formula (`credential: "{{ ... }}"`) is checked when the run reads it.

When someone leaves, a workspace admin - or anyone who manages its members - removes their personal credentials;
no one else may.

## Limits

At most 50 people and 20 workspaces per credential.

## API

| Request | |
|---|---|
| `POST /api/credentials` `{"name", "kind", "fields", "personal": true}` | a personal credential |
| `PUT /api/credentials/<name>/sharing` `{"people": [emails], "workspaces": [ids], "personal": false}` | whom and where, all at once; `personal: false` gives a personal one to the workspace |
| `GET /api/credentials` | the workspace's own and those shared with it: `personal`, `mine`, `owner`, `people`, `workspaces`, `shared_from`, `usable` |

Each share is in the [audit log](audit-log.md) as `credential.shared`.

## Values kept in a store of secrets

A credential's field may say where its value is kept instead of holding it:

```text
secret://<store>/<path>#<key>
```

`<store>` is the name of another credential of the workspace, of one of these kinds:

| Store | What the store's credential holds | `<path>` | `#<key>` |
|---|---|---|---|
| **AWS Secrets Manager** | region, access key id and secret (a session token for temporary keys; an address for a VPC endpoint) | the secret's name or ARN | a key of a JSON secret |
| **HashiCorp Vault** (KV version 2) | address, a token or an AppRole's role id and secret id; the mount (`secret`) and a namespace | the secret's path under the mount | which of its keys (none if it has one) |
| **Azure Key Vault** | the key vault's name, an app's tenant id, client id and client secret | `<name>` or `<name>/<version>` | a key of a JSON secret |
| **Google Secret Manager** | a service account's JSON key; a project if not its own | `<secret>` or `<secret>/<version>` (the newest if none) | a key of a JSON secret |
| **1Password Connect** | the Connect server's address and token | `<vault>/<item>`, each its name or its id | the field's label (its password if none) |
| **Infisical** | a machine identity's client id and secret (Universal Auth), project id, environment; an address for a server of your own | `<name>` or `/<folder>/<name>` | a key of a JSON secret |

For example a bearer credential `shop` whose token is `secret://vault/shop/api#token` sends, when a step uses it,
the `token` of the secret `shop/api` in the store credential `vault`.

- **Read when it is used**, by the run that uses it - a preview, a run, a vendor's sign-in check - and kept in the
  studio's memory for a minute, then read again; changing the store's credential reads it again at once. A test run
  reads no store: it sees `•••`, as for any secret.
- **Kept nowhere else**: not in the credential, not in a run's record, not in the audit log or the studio's log.
- **As allowed**: the run reads the store as it may use credentials - a personal store only for its owner and the
  people it is shared with, a store of another workspace not at all.
- **Checked before anything is sent**: a path with `..`, `.`, an empty part, `?`, `%`, `#`, `\`, `"` or a control
  character is refused; 512 characters at most, 16 references a credential; a store's own fields may not be read
  from a store.
- **Reached as workflows reach the internet**: Vault's, 1Password Connect's and a self-hosted Infisical's addresses
  are HTTPS, and on this machine's network only where the installation allows it (`--allow-private-network`); no
  redirect is followed; AWS, Azure and Google are reached at their own addresses only (a Google key file naming
  another token address is refused). Each request has 10 seconds, each answer 256 KiB, each value 64 KiB.
- **What goes wrong** is said by the credential, the store, the path and the store's answer - its status and, for
  AWS and Azure, its error's code - never by what the store sent back.

Not yet: pipelines (a pipeline's `secret:` must name a credential that holds its value), a store's own sign-in by
the machine's identity (an EC2 instance role, Azure managed identity, Google workload identity, Vault's Kubernetes
sign-in), Vault's KV version 1 and other engines, writing to a store.
