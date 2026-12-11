# LDAP directories

A workflow searches, adds, changes and deletes the entries of a directory - OpenLDAP, Active Directory, FreeIPA, 389
Directory Server, or any other that speaks LDAP - with the `ldap` step. In the builder it is *LDAP directory*. It
works over OpenDuct's own LDAP client, always over TLS unless the credential says otherwise.

```yaml
format: 2
steps:
  - name: person
    ldap:
      credential: directory
      action: search
      base: ou=people,dc=example,dc=com
      filter: (&(objectClass=inetOrgPerson)(mail={{ value.email }}))
      attributes: [cn, mail, memberOf]
  - name: joiner
    ldap:
      credential: directory
      action: add
      dn: uid={{ value.uid }},ou=people,dc=example,dc=com
      attributes:
        objectClass: [inetOrgPerson]
        uid: "{{ value.uid }}"
        cn: "{{ value.name }}"
        sn: "{{ value.surname }}"
        mail: "{{ value.email }}"
  - name: moved
    ldap:
      credential: directory
      action: change
      dn: uid={{ value.uid }},ou=people,dc=example,dc=com
      replace: { department: "{{ value.department }}" }
      add: { memberOf: "cn=sales,ou=groups,dc=example,dc=com" }
      remove: { telephoneNumber: [] }
  - name: leaver
    ldap: { credential: directory, action: delete, dn: "uid={{ value.uid }},ou=people,dc=example,dc=com" }
```

| Action | Settings | The answer |
|---|---|---|
| `search` | `base` (where to look), `scope` (`sub`: everything under it, the default; `one`: just under it; `base`: that entry alone), `filter` (as LDAP writes one; every entry unless it says), `attributes` (the names to give; all of an entry's own when none), `limit` (100 unless it says, at most 10,000) | `entries` (each its `dn` and `attributes`, every attribute a list of its values), `count`, `more` when there were more than the limit, `referrals` when the directory points elsewhere |
| `add` | `dn`, `attributes` (each name and its value, or a list of values; its `objectClass` among them) | `added`: the entry's DN |
| `change` | `dn`; `replace` (the values an attribute has from now on; `[]` removes it), `add` (values kept beside the ones it has), `remove` (those values, or all with `[]`) | `changed` |
| `delete` | `dn` | `deleted` |

- **A value is only ever a value.** What `{{ }}` gives is escaped where it goes: in a filter as RFC 4515 says
  (`*`, `(`, `)`, `\` written as `\2a`, `\28`, `\29`, `\5c`), in a DN as RFC 4514 says (`,` `+` `=` `"` `\` `<` `>`
  `;` after a `\`). Someone who sends `*)(uid=*` as their user name is looked for by that name, and finds nothing; a
  name with a comma stays one name. A filter is checked when the workflow is read.
- **Values** are text; `true` and `false` go as LDAP's `TRUE` and `FALSE`, numbers as their digits, a list as several
  values. In an add, a value worked out to nothing is left out; in a change it is refused, so a value missing from
  one run never empties an attribute (to remove one, write `remove: { title: [] }`). In an answer, a value that is not text (an `objectGUID`, a
  `jpegPhoto`) is given as Base64.
- **Limits:** a search gives `limit` entries at most and 16 MiB of them; the directory is told to stop searching
  after 50 seconds, and OpenDuct stops waiting after 60. At most 1,000 values an attribute, each at most 1 MiB, and
  4 MiB a request.
- **Test and Preview.** A test run sends nothing: it shows the filter, the DN and the values it would send. A preview
  searches for real; an add, change or delete is shown, not sent.
- **This machine's own network:** a directory whose name leads to the machine itself, its local network or a cloud's
  metadata address is refused unless OpenDuct is started with `--allow-private-network`.

## The credential

An `ldap` credential: `url` (`ldaps://ldap.example.com` - TLS from the start, port 636 - or `ldap://host:389`, which
starts TLS with StartTLS before anything is sent), `bind_dn` and `password` (who signs in, as
`cn=openduct,ou=services,dc=example,dc=com`; on Active Directory a user's DN or `user@example.com`; with neither, the
step reads what the directory lets anyone read), `security` (`starttls`, `tls` or `none`), and `ca` (PEM) for a
directory whose certificate the system does not trust. `security: none` sends everything, the password too, as it
is: only on a network you trust. A service account that may only do what the workflow needs is the sure way.

Not yet: sign-in other than a simple bind (SASL, Kerberos, a client certificate); paged searches beyond the
directory's own limit (Active Directory gives 1,000 entries a search unless its admin says otherwise); renaming or
moving an entry; comparing a value; a directory's changes as a trigger.
