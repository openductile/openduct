# UpLead

Business contacts from [UpLead](https://www.uplead.com): looking up a person or a company, finding the people at a
company by job, and keeping lists of them.

Hosts, paths and fields come from UpLead's own API reference, <https://docs.uplead.com/> (API v2, read 2026-11-28).
It states no licence, so its wording is not reused: the labels and descriptions here are our own. Written by hand.

## Signing in

- **An API key** (`uplead`): in UpLead, your account settings show the API key. It goes on each request as the
  `Authorization` header, as it is.

## Actions

- Looking up: **Look up a company** (`find_company`), **Look up a person** (`find_person`), **Look up a person with
  their company** (`find_person_and_company`), **Find a company's web domain** (`company_name_to_domain`).
- Finding people: **Find the people at a company** (`search_contacts`), **Count the people at a company**
  (`count_contacts`, which receives none and uses no credit), **Find people across companies**
  (`search_contacts_pro`, Professional plans and up), **List industries** (`list_industries`).
- Lists (Professional plans and up): **List contact lists** (`list_lists`), **Look up a contact list** (`get_list`),
  **Create a contact list** (`create_list`), **Delete a contact list** (`delete_list`), **List a list's contacts**
  (`list_list_contacts`), **Add contacts to a list** (`add_contacts_to_list`), **Remove contacts from a list**
  (`remove_contacts_from_list`).
- **Look up the credits left** (`get_credits`).

UpLead takes one credit for each contact or company it gives (once for the same record; for a contact with an email,
only when the email is valid or accept-all). So the look-ups and the two searches are marked as writes - a preview
shows them and does not send them - and a search gives one page, of the size asked for, not every page.

## Not done

- The Quick Search and Preview searches, and the company logo address (`https://logo.uplead.com/<domain>`, an image,
  free with a link back to uplead.com).
- The reference describes no webhooks and no list of new records, so there is no trigger.

## Tested

Not run against a live account; tested against recorded exchanges.

Recorded exchanges built from the reference's sample requests and responses (`tests/`), with made-up people on reserved
domains. The one refusal the reference shows in full is the rate limit's ("Rate limit exceeded. Limit is 500 requests
per minute..."), recorded in its words; for a wrong key it gives the status (401) and no body, so that recording holds
the status alone.

```sh
openduct app check apps/uplead
openduct app test apps/uplead
```
