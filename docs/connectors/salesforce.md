# The `salesforce` connector

## From salesforce

The records of one Salesforce object (`Account`, `Opportunity`, a custom `Invoice__c`) as they are created,
changed and deleted, through Salesforce's REST API with OAuth 2.0. Nothing is installed in Salesforce: an External
Client App in the org gives the pipeline its client id. (Connected apps still sign in, but Salesforce ends their
support in Summer '27; a connected app's row in Setup > App Manager has a Migrate to External Client App action that
keeps its key and secret.)

For a pipeline, sign in as the app itself: the client credentials flow (`client_id`, `client_secret`) or the JWT
bearer flow (`client_id`, `username`, `private_key`). Neither uses a refresh token, so Salesforce's refresh token
rotation and proof-of-possession controls do not touch them. A `refresh_token` works too, but Salesforce rotates
refresh tokens (it requires rotation of External Client Apps, and locks it on): each one works once. The pipeline
keeps the next one while it runs, but it is not saved, so after a restart the token given is used up and the
pipeline stops and says so; it then needs a new refresh token. Salesforce no longer allows the username-password
flow (from 2027-02-20), and OpenDuct never used it.

The pipeline asks with SOQL on a schedule (`every`), through `queryAll`, so records in the recycle bin are seen and
deletions arrive. Records come in the order Salesforce last changed them (`SystemModstamp`, then `Id`), and the
pipeline's position is the time and id of the last record stored, so a restart neither skips nor repeats a
record, even among records changed in the same second. A large backlog is read 2,000 records a call without
waiting.

Each record is one message, keyed by object and id (`Account/001Hp00002AbCdEIAV`):

```json
{"op":"upsert","table":"Account","before":null,"after":{"Id":"001Hp00002AbCdEIAV","Name":"Acme","Industry":"Retail","SystemModstamp":"2026-11-15T09:46:40.000+0000","IsDeleted":false}}
```

`op` is `upsert` for a record created or changed, and `delete` for one deleted (then the record is in `before`).
The `salesforce-object` and `salesforce-op` headers say the same as `table` and `op`.

| Setting | Default | Meaning |
|---|---|---|
| `login_url` | required | Where to sign in: the org's My Domain (`https://acme.my.salesforce.com`), or `https://login.salesforce.com` (`https://test.salesforce.com` for a sandbox). |
| `client_id` | required | The External Client App's consumer key: `secret:SF_CLIENT_ID`. |
| `client_secret` | none | The consumer secret, for the client credentials flow (the app runs as its run-as user). |
| `private_key`, `username` | none | Instead of the secret: the app's private key (PEM) and the pre-authorised user, for the JWT bearer flow. |
| `refresh_token` | none | Instead: a refresh token a person granted the app. Rotated by Salesforce, it lasts only the run (above). |
| `object` | required | The object's API name: `Account`, `Invoice__c`. |
| `fields` | every field | The fields to read: `[Id, Name, Industry]`. Every field leaves out files' contents (base64), which Salesforce gives one record at a time only. |
| `where` | none | More of a SOQL `WHERE`: `"Industry = 'Banking'"`. |
| `every` | `1m` | How often to ask (at least `5s`: every call counts against the org's API allowance). |
| `api_version` | `64.0` | The REST API version. |

A refused sign-in, an object or field that is not there, or a query Salesforce refuses stops the pipeline with
Salesforce's reason. A session that has ended is begun again once; `429` and `5xx` answers are tried again.

```yaml
name: accounts-in
from:
  salesforce:
    login_url: https://acme.my.salesforce.com
    client_id: secret:SF_CLIENT_ID
    client_secret: secret:SF_CLIENT_SECRET
    object: Account
    fields: [Id, Name, Industry, AnnualRevenue]
to:
  topic: accounts
```

The [won-deals example](../../examples/pipelines/won-deals) keeps a topic of the deals won.

## To salesforce

Writes each message as a record of one Salesforce object, through the sObject Collections API, 200 records a call.
The message is the record: a JSON object of its fields by API name (`{"Email": "ada@acme.test", "LastName":
"Lovelace"}`).

- `upsert` (the default) matches records by `external_id` (an external id field such as `Email` or
  `Customer_Number__c`, or `Id`): a message written again changes the same record.
- `insert` creates a record for every message; `update` changes the record each message's `Id` names.

A record Salesforce refuses (a required field missing, a value too long, a duplicate rule) goes to
`on_error.topic` with Salesforce's reason, and the rest are written. So does a message that is not a JSON object,
or that lacks the field it is matched by.

| Setting | Default | Meaning |
|---|---|---|
| `login_url`, `client_id`, `client_secret`, `private_key`, `username`, `refresh_token`, `api_version` | | As for reading. |
| `object` | required | The object's API name: `Contact`, `Invoice__c`. |
| `mode` | `upsert` | `upsert`, `insert` or `update`. |
| `external_id` | required to upsert | The field records are matched by. |

```yaml
name: contacts-out
from:
  topic: contacts
to:
  salesforce:
    login_url: https://acme.my.salesforce.com
    client_id: secret:SF_CLIENT_ID
    client_secret: secret:SF_CLIENT_SECRET
    object: Contact
    external_id: Email
on_error:
  topic: contacts-refused
```
