# Signing in with an identity provider

People can sign in to the studio with the account they already have at their organisation: through OpenID Connect
(Okta, Google Workspace, Auth0, Keycloak and others), Entra ID, SAML 2.0 (AD FS, Okta, Shibboleth, Keycloak and
others), or an LDAP directory (Active Directory, OpenLDAP and others). The sign-in page then shows a button for each
provider - *Sign in with Okta* - and, for a directory, its user name and password. Or a proxy in front of the studio
signs people in itself - Cloudflare Access, Google IAP, Pomerium, oauth2-proxy, Authelia, Authentik, Tailscale - and
passes on who they are ([through a proxy](#through-a-proxy)): no button is needed.

What the studio already had keeps working beside it: the owner's password, members' passwords, the setup token and
the admin token. That is the way in when a provider is down or set up wrongly. With `--no-password-sign-in`, the
providers and the admin token are the only ways in. A password of the studio's can take a second factor of the
studio's ([two-factor sign-in](two-factor-sign-in.md)), and so can a directory's (LDAP), which checks a password and
nothing more; a person signed in through any other provider is asked for one there.

## The sign-in file

The providers are named in a file, given to `openduct start`:

```sh
openduct start --data-dir /var/lib/openduct \
  --studio-url https://flows.example.com \
  --sign-in-file /etc/openduct/sign-in.yaml
```

| Flag | Environment | What it does |
|---|---|---|
| `--sign-in-file <file>` | `OPENDUCT_SIGN_IN_FILE` | The identity providers people sign in with (YAML or JSON). Read once, when OpenDuct starts: a change is taken by a restart. A file that is wrong stops the start, saying what to fix. |
| `--studio-url <url>` | `OPENDUCT_STUDIO_URL` | The address people reach the studio by. Providers send people back to it, so it is needed unless the studio is only used on this machine (`http://localhost:<port>`), or its only provider is a proxy. Its host must be one the studio answers to (`--studio-host`). |

The file holds no secret. Each secret - a client secret, a directory's bind password, the studio's SAML key - is a
file of its own, named by a setting that ends in `_file`, read once when OpenDuct starts and never written, logged or
shown anywhere. Docker and Kubernetes give secrets as files under `/run/secrets`
([secrets are files](../deployment.md#secrets-are-files)).

```yaml
providers:
  - id: okta                    # small letters, digits and '-': part of the studio's addresses (/sso/okta/...)
    name: Okta                  # its button says "Sign in with Okta"
    oidc:
      issuer: https://example.okta.com
      client_id: 0oa1example
      client_secret_file: /run/secrets/okta-client-secret
    roles:
      - { group: openduct-admins, admin: true }
      - { group: engineering, workspace: Engineering, role: editor }
      - { group: "*", workspace: Everyone, role: viewer }
```

Each provider has an `id`, a `name`, and exactly one of `oidc`, `entra`, `saml`, `ldap` and `proxy` with that kind's
settings (below). Every kind also takes:

| Setting | What it does |
|---|---|
| `accounts` | `create` (the default): an account is made the first time a person signs in. `invited`: only people already added in Members (or whose address already has an account) come in; anyone else is told to ask an administrator. |
| `roles` | What the provider's groups give: `admin: true` (the installation's admin), and/or a `workspace` (its name or id) and a `role` (`admin`, `editor`, `viewer`) - or a `custom_role`, the name of a role the workspace made ([custom roles](roles.md)). `group: "*"` is everyone the provider signs in. With `accounts: create`, at least one rule is needed. |
| `email_domains` | The e-mail domains people must be of (`[example.com]`); anyone else is refused. Any, unless given. |
| `session_hours` | How long a session made through the provider lasts: 1 to 168, 12 unless given. |

## Who comes in, and with what

- **An account is found by who the person is at the provider** - OpenID Connect's subject, Entra ID's tenant and
  object id, SAML's NameID, a directory entry's GUID - never by an address alone. The first time, an account that
  already has the person's address is linked to them only if the provider vouches for that address (below);
  otherwise a new account is made, or with `accounts: invited` the person is refused. An account made this way has no
  password: its person signs in through the provider.
- **Roles are worked out again at every sign-in.** The rules give the most any matching group gives. What a provider
  gave - the installation's admin, a role in a workspace - it takes back when the groups no longer give it; a role a
  provider gave in a workspace becomes what the provider signed in through now gives. A role a workspace's admin gave
  by hand stays theirs to change. A rule naming a workspace that does not exist, or a name two
  workspaces share, gives nothing there (and OpenDuct's log says so). A rule may give a role the workspace made
  (`custom_role: Publisher` in place of `role`): see [custom roles](roles.md#from-an-identity-providers-groups).
- **A person whom no rule lets in is refused**, and if they had an account through that provider, what it gave is
  taken back and every session of theirs ends at once. So someone removed from the group at the provider loses access
  at their next sign-in at the latest, and their sessions end at the latest after `session_hours`.
- **Sessions** are the studio's own (the same signed, `HttpOnly`, `SameSite=Strict` cookie as a password's), lasting
  `session_hours`. Signing out ends every session of the account; where the provider offers it (OpenID Connect's
  `end_session_endpoint`, SAML's single logout with a key of the studio's), the browser then signs out there too.
- **What a person is told** says what to do - *the provider did not confirm your e-mail address*, *your account at the
  provider is not in a group this studio lets in: ask your administrator* - and never whether some other account
  exists. A wrong directory password and an unknown name get the same answer, after the same time. The details are in
  OpenDuct's log and in the installation's audit log (`account.signed-in`, `account.sign-in-refused`, with the
  provider), never a token, a code, a password or an assertion.
- **A studio waiting for its first visit's setup** takes no sign-in through a provider: its owner makes the first
  account. With `--setup-admin`, or without passwords, there is no first visit, and the first person a rule makes the
  admin is.
- **Adding someone in Members** with an address and no password makes an account that signs in through the
  providers.

## OpenID Connect

For Okta, Google Workspace, Auth0, Keycloak, Ping, OneLogin and any other provider that speaks OpenID Connect.

1. At the provider, make an app (a "web application", "confidential client"), and give it the studio's address for
   coming back: `https://flows.example.com/sso/<id>/callback` (the provider's `id` from the sign-in file). For signing
   out there too, also allow `https://flows.example.com/` after sign-out.
2. Write its client secret to a file only OpenDuct can read (`chmod 600`).
3. Name it in the sign-in file:

```yaml
providers:
  - id: keycloak
    name: Keycloak
    oidc:
      issuer: https://sso.example.com/realms/staff
      client_id: openduct
      client_secret_file: /run/secrets/keycloak-client-secret
      scopes: [openid, email, profile]       # the default
      groups_claim: groups                   # the default
    roles:
      - { group: openduct-admins, admin: true }
      - { group: data, workspace: Data, role: editor }
```

| Setting | What it does |
|---|---|
| `issuer` | The provider's issuer, exactly as it names itself. Its settings are read from `<issuer>/.well-known/openid-configuration`, whose `issuer` must be this one. |
| `client_id`, `client_secret_file` | The studio's client at the provider. Without a secret, the client is a public one (PKCE alone). |
| `client_auth` | How the secret is sent: `basic` (the default), `post`, or `none` without a secret. |
| `scopes` | What is asked for: `openid` and others. Add the provider's groups scope if it has one (Okta: `groups`). |
| `email_claim`, `name_claim`, `groups_claim` | The claims the address, the name and the groups are read from: `email`, `name`, `groups` unless given. |
| `trust_email` | Take the address without `email_verified: true` - only for a provider whose addresses are all its own. Off by default. |
| `ca_file` | The CA (PEM) the provider's certificate is checked against, for a provider with a certificate of its own CA. What the operating system trusts, unless given. |

What is checked: the authorization code flow with PKCE (S256), a `state` held by the browser that started the sign-in
(taken once) and a `nonce` the ID token must carry back. The ID token's signature, by a key of the provider's key set
(RS256, RS384, RS512, PS256, PS384, PS512, ES256, ES384 or EdDSA; never HMAC or none) - the set is read again when a
token names a key it does not hold yet, as providers rotate keys, at most once a minute; its `iss`, `aud` (and `azp`),
`exp`, `nbf` and `iat` (issued within the last ten minutes), with a minute's leeway for clocks. The userinfo is asked
only when the token leaves out the address, the name or the groups, and its `sub` must be the token's. The provider is
reached over HTTPS (plain HTTP only to this machine's own address), redirects are not followed, and answers are
bounded in size and time.

**Google**: the issuer is `https://accounts.google.com`, and groups are not in its tokens: use `group: "*"` and limit
who comes in with `email_domains: [your domain]` (Google's client of type *Internal* limits it to your organisation
too). **Okta**: add a *groups* claim to the authorization server and the `groups` scope. **Keycloak**: add the *Group
Membership* mapper to the client (a group's path, `/engineering`, is read as `engineering`), and a user's e-mail
must be verified.

## Entra ID

Entra ID (Microsoft's directory) is OpenID Connect with rules of its own, written as `entra:`.

1. In Entra ID, *App registrations → New registration*: a web app whose redirect address is
   `https://flows.example.com/sso/<id>/callback`. Its *Overview* shows the *Application (client) ID* and the
   *Directory (tenant) ID*.
2. *Certificates & secrets → New client secret*: write its value to a file.
3. For groups: *Token configuration → Add groups claim* (security groups, or *Groups assigned to the application*).
   Entra ID puts groups' object ids in the token; write those ids in the rules.

```yaml
providers:
  - id: microsoft
    name: Microsoft
    entra:
      tenant: 72f988bf-86f1-41af-91ab-2d7cd011db47       # the Directory (tenant) ID
      client_id: 1b8c6f2e-0d3a-4c5e-9f7a-2e4d6c8b0a1f
      client_secret_file: /run/secrets/entra-client-secret
    roles:
      - { group: 6f1e2d3c-4b5a-6978-8091-a2b3c4d5e6f7, admin: true }
      - { group: 0a9b8c7d-6e5f-4a3b-2c1d-0e9f8a7b6c5d, workspace: Finance, role: editor }
```

- **One tenant**: the token's tenant (`tid`) must be the one given, and its issuer that tenant's own
  (`https://login.microsoftonline.com/<tenant>/v2.0`). `tenant` is the GUID, not a domain name.
- **Several tenants only when listed**: `tenant: organizations` with `tenants: [<tenant id>, ...]`; a person of any
  other tenant is refused. `common` and `consumers` (personal Microsoft accounts) are refused.
- **Who the person is**: the tenant and object id (`tid`, `oid`), which never change.
- **The address** is the user principal name (`preferred_username`), whose domain the tenant has verified. A guest's
  (`#EXT#`) is not vouched for. With `email_claim: email`, the address is taken only when Entra ID says its domain is
  verified (the optional claim `xms_edov`).
- **Groups overage**: a person in more groups than a token holds (200) gets none in it, and Entra ID says so instead.
  The studio then does not know their groups: where rules name groups, the sign-in is refused, saying that the app's
  group claim can be set to *Groups assigned to the application* (assign the groups that matter to the app). Not yet:
  reading the groups from Microsoft Graph instead.
- `cloud` gives another cloud's sign-in address (`https://login.microsoftonline.us`); global unless given.

## SAML 2.0

For AD FS, Entra ID's SAML apps, Okta, OneLogin, Shibboleth, Keycloak and any other SAML 2.0 identity provider.

1. Give the provider the studio's metadata: `https://flows.example.com/sso/<id>/metadata`. Or by hand: the entity id
   is that same address, the assertion consumer service is `https://flows.example.com/sso/<id>/acs` (HTTP-POST).
2. Have the provider sign its responses or its assertions (with SHA-256), say how the person signed in (an
   `AuthnStatement`; on Keycloak, *Include AuthnStatement*), send an e-mail address (as the NameID in the
   `emailAddress` format, or an attribute) and, for roles, the groups as an attribute.
3. Give the studio the provider's metadata, as a file or its address:

```yaml
providers:
  - id: adfs
    name: AD FS
    saml:
      idp_metadata_url: https://adfs.example.com/FederationMetadata/2007-06/FederationMetadata.xml
      # idp_metadata_file: /etc/openduct/adfs-metadata.xml
      groups_attribute: http://schemas.xmlsoap.org/claims/Group
    roles:
      - { group: OpenDuct Admins, admin: true }
      - { group: Finance, workspace: Finance, role: editor }
```

| Setting | What it does |
|---|---|
| `idp_metadata_file`, `idp_metadata_url` | The provider's metadata: its entity id, signing certificates and sign-in address (HTTP-Redirect binding). From an address, it is read over HTTPS and again after a day. |
| `idp_entity_id` | Which provider, when the metadata describes several. |
| `entity_id` | The studio's entity id: `<studio-url>/sso/<id>/metadata` unless given. |
| `key_file`, `certificate_file` | The studio's own RSA key (PEM, 2048 bits or more) and certificate: requests are then signed (RSA-SHA256), and signing out signs out at the provider too. Needed when the provider wants signed requests. |
| `email_attribute`, `name_attribute`, `groups_attribute` | The attributes read (by `Name` or `FriendlyName`). Unless given: the NameID when its format is `emailAddress`, else `email`, `mail` and the claims URIs for them; `displayName`, `name`, `cn`; `groups`, `memberOf`, `Role` and the claims URIs for groups. |
| `idp_initiated` | Take sign-ins the provider starts (from its portal), with no request of the studio's to match. Off by default. |
| `ca_file` | The CA (PEM) for `idp_metadata_url`'s certificate. |

What is checked, before a word of a response is believed: it is parsed without a DTD (so without entities) and at
most 512 KiB. The whole response or its assertion is signed by a key of the provider's metadata - a key the response
carries is never used - every signature in it holds, SHA-1 is refused, and only SAML's transforms are taken. The
response holds exactly one assertion, a child of the response, two elements with one id are refused, and every value
is read from that signed assertion, each element's text read whole (a comment cannot cut a value short). Its
`Destination` and the bearer confirmation's `Recipient` are the studio's address for answers; the audience is the
studio's entity id; `NotBefore` and `NotOnOrAfter` hold now, with two minutes' leeway; the issuer is the provider's;
the status is success. `InResponseTo` must answer the request the same browser sent: the answer is checked when the
provider's page posts it, then the browser is sent back to the same address, where its own sign-in is matched to it.
An assertion is taken once.

The signature checking is [bergshamra](https://github.com/kushaldas/bergshamra), a Rust library of XML Signature,
tested against the xmlsec suite, with inline keys refused and references only where SAML puts them.

Not yet: encrypted assertions (turn assertion encryption off for the studio at the provider), the artifact binding,
and single logout started by the provider.

## LDAP and Active Directory

A directory's own user name and password, typed on the studio's sign-in page and checked by the directory.

```yaml
providers:
  - id: corp
    name: Company directory
    ldap:
      directory: active-directory
      url: ldaps://dc1.corp.example.com           # TLS from the start
      ca_file: /etc/openduct/corp-ca.pem
      bind_dn: CN=openduct,OU=Service Accounts,DC=corp,DC=example,DC=com
      bind_password_file: /run/secrets/ldap-bind-password
      user_base: DC=corp,DC=example,DC=com
    roles:
      - { group: OpenDuct Admins, admin: true }
      - { group: Engineering, workspace: Engineering, role: editor }

  - id: people
    name: Directory
    ldap:
      url: ldap://ldap.example.com                # StartTLS before anything is sent
      bind_dn: cn=openduct,ou=services,dc=example,dc=com
      bind_password_file: /run/secrets/openldap-bind-password
      user_base: ou=people,dc=example,dc=com
      group_base: ou=groups,dc=example,dc=com
    roles:
      - { group: staff, workspace: Everyone, role: viewer }
```

1. **The service account** (`bind_dn`, its password in `bind_password_file`; leave both out where the directory lets
   anyone search) looks the person up: `user_filter` under `user_base`, with the name typed put in as a value (escaped,
   so `*)(uid=*` is only ever a name). Exactly one entry must be found.
2. **The password is checked by the directory**: a connection of its own signs in as that entry with the password
   typed. An empty password is never sent (a directory takes it as signing in as nobody, and says it worked).
3. **Groups**: on Active Directory, every group the person is in, nested groups included
   (`member:1.2.840.113556.1.4.1941:=`, the rule that follows the chain); elsewhere the groups that name them as a
   `member` or `uniqueMember`, and the groups those are in, ten levels deep (`nested_groups: false` to stop at one), and
   any `memberOf` the entry has. A rule's `group` is a group's name (its `cn`) or its whole DN.

| Setting | What it does |
|---|---|
| `url` | `ldaps://host` (TLS from the start, port 636) or `ldap://host` (StartTLS, port 389). |
| `ca_file` | The CA (PEM) the directory's certificate is checked against. What the operating system trusts, unless given. |
| `insecure_plain_ldap` | `true`: `ldap://` without StartTLS - every password typed crosses the network unencrypted. Only for a directory on the same trusted machine or network; OpenDuct says so in its log at every start. |
| `directory` | `active-directory`, or `ldap` (the default: OpenLDAP, 389 Directory Server, FreeIPA and others) - what the defaults below are. |
| `user_filter` | Who a name is, `{username}` where the name goes. Active Directory: a person whose `sAMAccountName` or `userPrincipalName` is the name, not disabled; `CORP\ann` is taken as `ann`. Else `(&(objectClass=inetOrgPerson)(uid={username}))`. |
| `group_base`, `group_filter` | Where groups are (`user_base` unless given), and which name a member, `{dn}` where the person's DN goes. |
| `email_attribute`, `name_attribute` | `mail` (on Active Directory, the user principal name when there is no mail) and `displayName` (Active Directory) or `cn`. |

A directory is the organisation's own: its addresses are taken as they are. Who a person is, is their entry's
`objectGUID` (Active Directory) or `entryUUID`, else its DN. Ten failed sign-ins a minute from one address make it wait,
as for passwords.

## Through a proxy

A proxy in front of the studio can sign people in itself and pass on who they are with every request: Cloudflare
Access, Google IAP, Pomerium, oauth2-proxy, Authelia, Authentik, Tailscale and others. A `proxy` provider takes that
identity. The sign-in page shows no button for it, and it needs no `--studio-url`: a person who comes through the
proxy is signed in already.

A proxy passes the identity on in one of two forms:

- **A signed token** (preferred). The proxy signs a token (a JWT) and passes it in a header. The studio checks it on
  every request against the proxy's published keys. Nobody but the proxy can make one, whatever address a request
  comes from.
- **Plain headers.** The proxy names the person in headers, such as `Remote-User: ann`. Anyone can send a header, so
  the studio believes these only from the proxy's own addresses, `trusted_proxies`. This form cannot start without
  them.

| `preset` | Form | Header(s) | Needs |
|---|---|---|---|
| `cloudflare-access` | signed | `Cf-Access-Jwt-Assertion` | `team_domain`, `audience` (the application's AUD tag) |
| `google-iap` | signed | `x-goog-iap-jwt-assertion` | `audience` (`/projects/<number>/...`) |
| `pomerium` | signed | `X-Pomerium-Jwt-Assertion` | `domain` (the route's: the token's issuer and audience) |
| `remote-user` | headers | `Remote-User`, `Remote-Email`, `Remote-Name`, `Remote-Groups` (Authelia and others) | `trusted_proxies` |
| `oauth2-proxy` | headers | `X-Auth-Request-User`, `-Email`, `-Groups` (oauth2-proxy behind nginx) | `trusted_proxies` |
| `x-forwarded-user` | headers | `X-Forwarded-User`, `-Email`, `-Groups` (oauth2-proxy as the proxy) | `trusted_proxies` |
| `tailscale` | headers | `Tailscale-User-Login`, `Tailscale-User-Name` (Tailscale Serve) | `trusted_proxies` |

Without a preset, name each setting yourself. A preset's settings can each be given too, and then the one given is
used.

```yaml
providers:
  - id: edge
    name: Company proxy
    proxy:
      header: X-Auth-Assertion            # a signed token: its header, issuer, audience and keys
      issuer: https://sso.example.com
      audience: openduct
      keys_url: https://sso.example.com/.well-known/jwks.json
      sign_out_url: https://sso.example.com/logout
    roles:
      - { group: openduct-admins, admin: true }
      - { group: engineering, workspace: Engineering, role: editor }

  # or, plain headers:
  #   proxy:
  #     user_header: X-Remote-Id          # who the person is: it never changes
  #     email_header: X-Remote-Email
  #     name_header: X-Remote-Name
  #     groups_header: X-Remote-Groups
  #     groups_separator: "|"
  #     trusted_proxies: [10.0.0.5]
```

| Setting | What it does |
|---|---|
| `header` | The header the signed token comes in. A `Bearer ` before it is taken off, so `Authorization` works too. |
| `issuer`, `audience` | What the token's `iss` must be, and its `aud` (one, or a list of which the token must name one). |
| `keys_url` | The proxy's published keys (a JSON Web Key Set). HTTPS; plain HTTP only to this machine's own address. |
| `ca_file` | The CA (PEM) the keys' address is checked against. What the operating system trusts, unless given. |
| `subject_claim`, `email_claim`, `name_claim`, `groups_claim` | The claims the person, their address, their name and their groups are read from: `sub`, `email`, `name`, `groups` unless given. A dotted name (`custom.groups`) reads inside a claim. |
| `team_domain` | `cloudflare-access`: the team's domain, `example.cloudflareaccess.com` or just `example`. |
| `domain` | `pomerium`: the address Pomerium serves the studio at, `flows.example.com`. |
| `user_header` | Plain headers: who the person is. Use what never changes (an id) where the proxy has one; a name works too. |
| `email_header`, `name_header`, `groups_header` | Plain headers: the address (else the user header, when it is an address), the name, and the groups. |
| `groups_separator` | The one character between groups: `,` unless given. A group's path (`/engineering`) is read as its name. |
| `trusted_proxies` | The addresses or ranges the proxy connects to the studio from: `[10.0.0.5]`, `[10.0.0.0/24]`. Needed for plain headers; for a signed token, it takes tokens from those addresses alone. Never every address (`0.0.0.0/0`). |
| `sign_out_url` | Where the browser goes on to after signing out of the studio: a path on the studio's own site (`/oauth2/sign_out`) or an address of its own (`https://auth.example.com/logout`). Presets give Cloudflare Access's, Pomerium's and oauth2-proxy's. |

`accounts`, `roles`, `email_domains` and `session_hours` work as for every kind ([above](#the-sign-in-file)). A sign-in
file holds one proxy provider at most: a request comes through one proxy, and its identity is never mixed with
another's. It can sit beside the other kinds.

### What is checked

- **A signed token**, on every request: its signature, by a key of the set at `keys_url` (RS256, RS384, RS512, PS256,
  PS384, PS512, ES256, ES384 or EdDSA; never HMAC or none). The set is kept a day, and read again when a token names
  a key it does not hold, as proxies rotate keys - at most once a minute. If the set cannot be read again, the keys
  it had are kept. Also its `iss`, `aud`, `exp` and `nbf`, with a minute's leeway for clocks, and a size of at most
  16 KiB. A token with no subject, such as Cloudflare Access's for a service token, signs no one in.
- **Plain headers**, only on a connection from an address of `trusted_proxies`. From any other address they are
  ignored and sign no one in, and OpenDuct's log says so once for each address, with the address
  (`proxy_headers_ignored`). A header that comes twice is refused, never one of the two picked, and so is a value
  with control characters, or of more than 256 bytes (groups: 64 KiB).
- **The address the proxy passes on is taken as vouched for.** The proxy signed the person in, so an account that
  already has that address is linked to them, as with a provider that confirms addresses. Use a proxy whose identity
  provider confirms the addresses it gives.
- **What a refused person is told** is a page, or JSON for the API, saying why: *the sign-in your proxy passed on
  could not be checked*, *your account at the provider is not in a group this studio lets in*. The details are in
  OpenDuct's log and the installation's audit log (`account.signed-in`, `account.sign-in-refused`, with the
  provider), never a token.

### A session follows the proxy's identity

The studio keeps its own session (the same signed, `HttpOnly`, `SameSite=Strict` cookie as a password's), and
checks it against the proxy's identity on every request:

- **The first request** with an identity finds the person's account, or makes one. The role rules are worked out and
  a session is made. The session is bound to that identity: who the person is, and the address, name and groups the
  proxy passed on.
- **The same identity** on later requests: the session goes on.
- **Another identity**, or new groups, a new address or name for the same person: they are signed in again, the rules
  worked out again, and a new session replaces the one the browser held. Someone else at the same browser never
  rides on the first person's session. A change sent at that moment is refused with *you were signed in again
  through your proxy, so nothing was changed: load the page again*, as it carries the old session's token.
- **No identity** on a request (the proxy left out, or its own sign-in over): a session made through the proxy is
  worth nothing. It is cleared, and the request is answered *sign in first*.
- **Groups** are as fresh as the proxy's: a person removed from a group loses what it gave at their next request
  whose token or headers say so. A person whom no rule lets in any more is refused, what the proxy gave is taken
  back, and their sessions end.
- **Passwords and tokens.** A password's session (the owner's way in when the proxy is down) goes on without a
  proxy's identity; with one, the proxy says who asks. A program's own token - an API token, the admin token, the
  installation's token - says who asks, and an identity beside it is not used. Any other `Authorization` header on
  a person's request through the proxy is the proxy's, and is set aside. Webhooks, MCP, chats and forms keep their
  own guards.
- **Signing out** ends every session of the account in the studio, then sends the browser on to `sign_out_url`.
  Without one, the proxy still has the person signed in, so the next page signs them straight back in. Where the
  proxy's identity provider keeps a session of its own, the proxy may sign them in again from it without asking:
  sign out there too.
- **A studio waiting for its first visit's setup** is set up by that visit: its owner makes the first account, with a
  password. With `--setup-admin`, or without passwords, the first person a rule makes the admin is.

### What stops the start

A proxy provider that is set up wrongly stops `openduct start`, saying what to fix, as
`provider edge: proxy: <what>`:

- plain headers without `trusted_proxies`: *trusted_proxies: the addresses the proxy connects to the studio from
  (10.0.0.5, 10.0.0.0/24) - needed for plain headers, which anyone could send: from any other address they are
  ignored*;
- `trusted_proxies` that is every address (`0.0.0.0/0`, `::/0`), or more than 100 entries;
- a header the studio reads for itself: `Cookie`, `Host`, `Origin`, `Content-Type`, `Content-Length`,
  `X-Forwarded-For`, `Forwarded`, `X-OpenDuct-...`, and `Authorization` for plain headers;
- both forms' settings, or a preset with the other form's;
- a signed token without its `header`, `issuer`, `audience` or `keys_url` (or a preset's `team_domain`, `domain`),
  or a `keys_url` that is not HTTPS (plain HTTP only to this machine);
- a second proxy provider.

### The studio behind a proxy

The studio checks the name it is reached by, and where a change comes from. Behind a proxy:

1. **Start it with `--studio-host` and the public name**, as in the browser's address bar: `--studio-host
   flows.example.com`. Without it, the proxy gets *this studio is not reached by that name: start it with
   --studio-host <name> to allow one* (`421`). If the proxy sends a name of its own instead of the browser's (nginx
   does, unless told `proxy_set_header Host $host`), pages load but every change is refused with *a change from
   another site: a studio reached through a proxy is started with --studio-host <the name in the browser's address
   bar>* (`403`), as the browser names the public address as the change's origin.
2. **`--studio-secure-cookies`** when people reach the proxy over HTTPS, so session cookies are never sent over plain
   HTTP.
3. **Listen where only the proxy reaches the studio**: `--studio-listen 127.0.0.1:5480` when it runs on the same
   machine, or a private address the proxy alone can reach. `trusted_proxies` is the proxy's address as the studio
   sees it: if it is wrong, the `proxy_headers_ignored` line of OpenDuct's log names the address the headers came
   from.
4. `--studio-url` is not needed for a proxy. `--trusted-proxy` is another matter: which forwarded address webhooks
   are counted by ([security](../security.md)).

### Forged headers: the risk, and what closes it

Plain headers are text. If anyone can reach the studio other than through the proxy, or the proxy passes on a
client's own copy of a header, that person can name themselves anyone, the admin included. What closes it:

- **`trusted_proxies` is required**: headers from any other address are ignored, and the log names the address. It is
  never every address.
- **The studio listens where only the proxy reaches it**, so no one else's connection comes from a trusted address.
- **The proxy sets every identity header itself, on every request**, so a client's own copy is replaced or removed.
  The setups below do: nginx's `proxy_set_header` for each header (an empty value removes it), Caddy's
  `copy_headers` (Caddy 2.11.4 or later: earlier versions let a client's own copy through in some spellings), Traefik's
  `authResponseHeaders`, oauth2-proxy's own `X-Forwarded-*` and `X-Auth-Request-*`. Name only headers the proxy sets:
  one it passes through untouched (oauth2-proxy does so with `X-Forwarded-Name`) is the client's to write. A header
  that reaches the studio twice is refused.
- **A signed token closes it outright**: only the proxy can make one, and the studio checks each one, whatever
  address it comes from. Prefer it where the proxy offers one.

What stays the proxy's own: whom it lets in, and its own setup.

### Cloudflare Access

1. In Cloudflare One, add a self-hosted application for `flows.example.com`, with the policies of who may reach it.
2. Copy its **Application Audience (AUD) tag** (Access → Applications → the application → Overview).
3. Reach the studio through a Cloudflare Tunnel (`cloudflared` on the studio's machine, to `http://localhost:5480`),
   so nothing else reaches it.

```yaml
providers:
  - id: cloudflare
    name: Cloudflare Access
    proxy:
      preset: cloudflare-access
      team_domain: example                      # example.cloudflareaccess.com
      audience: 4714c1358e65fe4b408ad6d432a5f878f08194bdb4752441fd56faefa9b2b6f2
      trusted_proxies: [127.0.0.1]              # cloudflared on this machine
    roles:
      - { group: "*", workspace: Everyone, role: editor }
```

Its token names the person (`sub`, `email`). Groups are in it only when the identity provider is set up to pass them
as an OIDC claim named `groups` (they are read from `custom.groups`); otherwise let Access's policies decide who
comes in, use `group: "*"`, and `email_domains`. Signing out goes on to `/cdn-cgi/access/logout`.

### Google IAP

Turn IAP on for the load balancer's backend service, Cloud Run service or App Engine app in front of the studio.

```yaml
providers:
  - id: iap
    name: Google
    proxy:
      preset: google-iap
      audience: /projects/123456789012/global/backendServices/987654321    # Cloud Run: /projects/<number>/locations/<region>/services/<name>
    email_domains: [example.com]
    roles:
      - { group: "*", workspace: Everyone, role: editor }
```

The audience is in the console (IAP → the resource → *Get JWT audience code*). IAP's token carries no groups: who
comes in is IAP's access policy and `email_domains`. Google's own session signs people straight back in, so a
`sign_out_url` is left out; `/?gcp-iap-mode=CLEAR_LOGIN_COOKIE` clears IAP's cookie, if wanted.

### Pomerium

Pomerium publishes its keys only when it has a signing key of its own: set `signing_key`.

```yaml
# Pomerium's configuration
signing_key: <the base64 of an EC P-256 key in PEM: openssl ecparam -genkey -name prime256v1 -noout>
routes:
  - from: https://flows.example.com
    to: http://openduct:5480
    pass_identity_headers: true
    preserve_host_header: true
    allow_any_authenticated_user: true          # or the policy of who may reach it
```

```yaml
# The sign-in file
providers:
  - id: pomerium
    name: Pomerium
    proxy:
      preset: pomerium
      domain: flows.example.com
    roles:
      - { group: admins, admin: true }
      - { group: engineering, workspace: Engineering, role: editor }
```

The token's issuer and audience are the route's domain; its groups are the identity provider's `groups` claim.
Signing out goes on to `/.pomerium/sign_out`.

### oauth2-proxy

**oauth2-proxy as the proxy**, in front of the studio: it passes `X-Forwarded-User` (the identity provider's subject),
`X-Forwarded-Email` and `X-Forwarded-Groups`, and replaces a client's own.

```sh
OAUTH2_PROXY_COOKIE_SECRET="$(cat /run/secrets/oauth2-proxy-cookie-secret)" \
oauth2-proxy --provider=oidc --oidc-issuer-url=https://sso.example.com/realms/staff \
  --client-id=openduct --client-secret-file=/run/secrets/oauth2-proxy-client-secret --email-domain='*' \
  --redirect-url=https://flows.example.com/oauth2/callback --upstream=http://127.0.0.1:5480/ \
  --http-address=0.0.0.0:4180 --skip-provider-button
```

```yaml
providers:
  - id: sso
    name: Company sign-in
    proxy:
      preset: x-forwarded-user
      trusted_proxies: [127.0.0.1]              # oauth2-proxy on this machine
      sign_out_url: /oauth2/sign_out
    roles:
      - { group: admins, admin: true }
      - { group: engineering, workspace: Engineering, role: editor }
```

For a signed token instead, add `--pass-authorization-header`: oauth2-proxy then passes the identity provider's ID
token as `Authorization: Bearer`. Check it as the provider's own, and add `--cookie-refresh=1m`, so the token it passes
is renewed before it runs out (an ID token often lasts five minutes):

```yaml
    proxy:
      header: Authorization
      issuer: https://sso.example.com/realms/staff
      audience: openduct                        # the client id
      keys_url: https://sso.example.com/realms/staff/protocol/openid-connect/certs
      sign_out_url: /oauth2/sign_out
```

**oauth2-proxy behind nginx**, asked by nginx for each request (`--upstream=static://202 --reverse-proxy
--set-xauthrequest`), with `preset: oauth2-proxy`:

```nginx
server {
  listen 443 ssl;
  server_name flows.example.com;

  location /oauth2/ {
    proxy_pass http://127.0.0.1:4180;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Auth-Request-Redirect $request_uri;
  }
  location = /oauth2/auth {
    internal;
    proxy_pass http://127.0.0.1:4180;
    proxy_set_header Host $host;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header Content-Length "";
    proxy_pass_request_body off;
  }
  location / {
    auth_request /oauth2/auth;
    error_page 401 = @sign_in;
    auth_request_set $user   $upstream_http_x_auth_request_user;
    auth_request_set $email  $upstream_http_x_auth_request_email;
    auth_request_set $groups $upstream_http_x_auth_request_groups;
    proxy_set_header X-Auth-Request-User   $user;      # every one set, so a client's own never passes
    proxy_set_header X-Auth-Request-Email  $email;
    proxy_set_header X-Auth-Request-Groups $groups;
    proxy_set_header Host $host;
    proxy_pass http://127.0.0.1:5480;
  }
  location @sign_in {
    return 302 /oauth2/start?rd=$scheme://$http_host$request_uri;
  }
}
```

Signing out of oauth2-proxy ends its own session. The identity provider's may sign the person in again: to end it
too, send them on to its sign-out with `sign_out_url: /oauth2/sign_out?rd=<its sign-out address, URL-encoded>`, and
allow that address's domain with oauth2-proxy's `--whitelist-domain`.

### Authelia and Authentik

Authelia's and Authentik's forward auth answer the proxy's question for each request, and pass the person on in
headers. Both are OpenID Connect providers too: as an [`oidc` provider](#openid-connect), the studio signs people in
through them with no proxy in front.

**Authelia**, with `preset: remote-user`:

```yaml
providers:
  - id: authelia
    name: Authelia
    proxy:
      preset: remote-user
      trusted_proxies: [127.0.0.1]              # the proxy, as the studio sees it
      sign_out_url: https://auth.example.com/logout
    roles:
      - { group: admins, admin: true }
      - { group: engineering, workspace: Engineering, role: editor }
```

nginx:

```nginx
server {
  listen 443 ssl;
  server_name flows.example.com;

  location = /internal/authelia/authz {
    internal;
    proxy_pass http://authelia:9091/api/authz/auth-request;
    proxy_set_header X-Original-Method $request_method;
    proxy_set_header X-Original-URL $scheme://$http_host$request_uri;
    proxy_set_header X-Forwarded-For $remote_addr;
    proxy_set_header Content-Length "";
    proxy_set_header Connection "";
    proxy_pass_request_body off;
  }
  location / {
    auth_request /internal/authelia/authz;
    auth_request_set $user   $upstream_http_remote_user;
    auth_request_set $groups $upstream_http_remote_groups;
    auth_request_set $name   $upstream_http_remote_name;
    auth_request_set $email  $upstream_http_remote_email;
    auth_request_set $redirection_url $upstream_http_location;
    error_page 401 =302 $redirection_url;
    proxy_set_header Remote-User   $user;              # every one set, so a client's own never passes
    proxy_set_header Remote-Groups $groups;
    proxy_set_header Remote-Name   $name;
    proxy_set_header Remote-Email  $email;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_pass http://127.0.0.1:5480;
  }
}
```

Caddy (2.11.4 or later):

```
flows.example.com {
	forward_auth authelia:9091 {
		uri /api/authz/forward-auth
		copy_headers Remote-User Remote-Groups Remote-Name Remote-Email
	}
	reverse_proxy 127.0.0.1:5480
}
```

Traefik (a file provider's configuration):

```yaml
http:
  middlewares:
    authelia:
      forwardAuth:
        address: http://authelia:9091/api/authz/forward-auth
        authResponseHeaders: [Remote-User, Remote-Groups, Remote-Name, Remote-Email]
  routers:
    openduct:
      rule: Host(`flows.example.com`)
      entryPoints: [websecure]
      middlewares: [authelia]
      service: openduct
      tls: {}
  services:
    openduct:
      loadBalancer:
        servers:
          - url: http://127.0.0.1:5480
```

Signing out goes on to Authelia's own page, which ends its session.

**Authentik**'s proxy outpost passes `X-authentik-uid` (who the person is: it never changes),
`X-authentik-email`, `X-authentik-name` and `X-authentik-groups`, its groups between `|`:

```yaml
providers:
  - id: authentik
    name: Authentik
    proxy:
      user_header: X-authentik-uid
      email_header: X-authentik-email
      name_header: X-authentik-name
      groups_header: X-authentik-groups
      groups_separator: "|"
      trusted_proxies: [127.0.0.1]
      sign_out_url: /outpost.goauthentik.io/sign_out
    roles:
      - { group: admins, admin: true }
```

Set the proxy up as Authentik's own setup for it says (the provider → *Setup*), passing those four headers: nginx's
`auth_request_set` and `proxy_set_header` for each, as for Authelia above; Caddy's `forward_auth` to
`/outpost.goauthentik.io/auth/caddy` with `copy_headers X-Authentik-Uid X-Authentik-Email X-Authentik-Name
X-Authentik-Groups`; Traefik's `forwardAuth` to `/outpost.goauthentik.io/auth/traefik` with those four in
`authResponseHeaders`.

### Tailscale

Tailscale Serve passes the person's login and name, and removes a client's own copies:

```sh
tailscale serve --bg 5480
```

```yaml
providers:
  - id: tailnet
    name: Tailscale
    proxy:
      preset: tailscale
      trusted_proxies: [127.0.0.1]              # tailscaled connects from this machine
    roles:
      - { group: "*", workspace: Everyone, role: editor }
```

Tailscale passes no groups: use `group: "*"` and Tailscale's access rules. A tagged device, and Funnel, pass no
identity: no one is signed in through them.

## The defaults, for security

| Default | What it guards against |
|---|---|
| Secrets in files of their own, read once, never logged or shown; the sign-in file holds none | a secret in the environment, a crash report, `docker inspect` or a log |
| Every provider reached over HTTPS or LDAPS/StartTLS, certificates checked; plain HTTP only to this machine, plain LDAP only with `insecure_plain_ldap` | a client secret, a code or a password read on the network |
| A provider's answer taken only from the browser that started the sign-in (`openduct_sso`: sealed, `HttpOnly`, `SameSite=Lax`, ten minutes, taken once) | someone else's sign-in fed to a person's browser; an answer replayed |
| OpenID Connect: PKCE, `state`, `nonce`, the ID token checked in full; no HMAC, no unsigned token | a stolen code used elsewhere; a token for another client, made up, or old |
| SAML: signed responses or assertions required, the provider's keys only, one assertion, values read from what is signed, the audience, recipient, times and request checked, each assertion taken once, no DTD | signature wrapping, forged or replayed assertions, assertions for another service |
| Entra ID: one tenant unless several are listed; never `common` | anyone with a Microsoft account signing in |
| An account linked by address only when the provider vouches for it | taking over an account by giving its address at a provider |
| Roles from the provider's groups taken back when the groups no longer give them; refused people's sessions ended | access kept after someone is removed at the provider |
| Sessions through a provider last 12 hours unless said | a session outliving a person's removal for days |
| A provider-initiated SAML sign-in refused unless allowed | an answer posted to anyone's browser |
| The same answer for an unknown name and a wrong password, after the same time | finding out who has an account |
| A proxy's plain headers believed only from `trusted_proxies`, which they cannot start without - never every address; a header sent twice refused | someone who reaches the studio without the proxy, or slips their own copy past it, naming themselves anyone |
| A proxy's token checked on every request against its keys: issuer, audience, expiry; no HMAC, no unsigned token | a made-up token, an old one, or one for another application |
| A session made through a proxy bound to the identity it was made for | one person's session used under another's identity; a session kept after the proxy stops vouching for its person |
