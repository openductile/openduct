# SuiteCRM

[SuiteCRM](https://suitecrm.com), the open-source CRM, on the person's own server: leads, contacts, accounts,
opportunities, cases and every other module - records found, read, added and changed - through its V8 API.

## Source

Written by hand from SuiteCRM's V8 API pages, read on 2026-12-04:
<https://docs.suitecrm.com/developer/integration-api/v8/authentication/> (the token asked for at
`{site}/Api/access_token` with a JSON body of `grant_type: client_credentials`, `client_id` and `client_secret`) and
<https://docs.suitecrm.com/developer/integration-api/v8/endpoints/> (records listed with `fields[...]`,
`filter[field][eq]`, `page[...]` and `sort`, one read by id, added with POST and changed with PATCH, each as
`{data: {type, id, attributes}}`). Labels and descriptions are our own words.

## Signing in

**An OAuth2 client's id and secret** (`suitecrm`): in SuiteCRM, *Admin → OAuth2 Clients and Tokens → New Client
Credentials Client*. With them, SuiteCRM's address where `/Api` answers - for SuiteCRM 7 its own address (such as
`https://crm.example.com`); SuiteCRM 8 keeps this API under `/legacy` (such as `https://crm.example.com/legacy`).

OpenDuct asks the server for a token with the client credentials grant, as the authentication page shows it (POST
`{site}/Api/access_token` with a JSON body of `grant_type: client_credentials`, `client_id` and `client_secret`),
keeps it in the credential, and signs every request with it as `Authorization: Bearer ...`. It asks for a new one as
the token runs out (after the `expires_in` SuiteCRM gives, an hour in its example) or when SuiteCRM no longer takes
it, so each action makes one request. A wrong id or secret fails the step with SuiteCRM's own words.

## Actions

- **Find records** (`list_records`): a module's records - all, or where one field equals a value - with the fields
  asked for, sorted, one page at a time (up to 100 a page; `page` for the next).
- **Get a record** (`get_record`), **Add a record** (`create_record`) and **Change a record** (`update_record`):
  `attributes` are the module's fields, such as `first_name`, `last_name`, `email1`, `status`, `lead_source`.

Each record comes back as SuiteCRM gives it: `type`, `id`, `attributes` and `relationships`.

## Not done

Deleting records, relationships (linking a contact to an account), filters other than "equals", and the older v4.1
API.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): `tests/`, with made-up data - each action, a refused token and a
refused module. The recordings start from a token the credential already holds; asking for the token is the engine's own
sign-in, tested with the engine. SuiteCRM's pages show no error body: the refusals recorded take the JSON:API `errors`
shape and the OAuth `{error, message}` shape it answers with.

```sh
openduct app check apps/suitecrm --bar 80
openduct app test apps/suitecrm
```
