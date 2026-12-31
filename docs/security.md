# Security

OpenDuct has two doors, and each is guarded in its own way.

- **The broker** (the Kafka port, `9092`) trusts no connection for where it comes from. Every client proves who it
  is on every connection, may do only what the access rules allow it, and is checked again when its session ends. A
  broker refuses to listen beyond the loopback address without TLS, sign-in and access rules, unless it is told in
  so many words to run insecurely (`OPENDUCT_ALLOW_INSECURE=true`). That setting is for a laptop, and for a broker
  whose port only its own nodes can reach: the container examples, the Helm chart and the Kubernetes manifest set
  it, and [say what that leaves open](#the-insecure-setting-in-the-chart-and-the-manifest).
- **The studio** (the page and its API, `5480`) is HTTP with accounts, sessions and roles - or HTTPS, with
  `--studio-tls-cert` ([below](#the-studio-over-https)). It listens on this machine alone unless it is told
  otherwise: [the studio](#the-studio) says what it protects and what must be put in front of it. Files shared by
  link are off unless its admin turns them on ([file links](#file-links)).

## The studio

The studio is the page where workflows are built, its API, and the address webhooks, forms and chats are reached
by. By default it listens on `127.0.0.1:5480`: this machine only.

**What it does itself**

| Guard | Protects against | Does not protect against |
|---|---|---|
| Accounts: passwords of 10 characters or more, kept as PBKDF2-HMAC-SHA256 hashes (600,000 rounds, a salt each); 10 failed sign-ins a minute from one address, then that address waits | a stolen data folder giving passwords away quickly; guessing from one address | guessing spread over many addresses; a weak password that is long enough, unless two-factor sign-in is on |
| Two-factor sign-in after the studio's password: an authenticator app's code (RFC 6238), each time step taken once, or one of ten recovery codes kept as SHA-256; five wrong codes lock the person for 15 minutes, doubling up to a day; a workspace's admins may ask it of everyone ([two-factor sign-in](studio/two-factor-sign-in.md)) | a stolen or guessed password alone; a code seen over a shoulder used again | a phone and its password both taken; a person signed in through an identity provider is asked for a second factor there, as the organisation sets it |
| Signing in through an identity provider - OpenID Connect, Entra ID, SAML 2.0, LDAP - named in `--sign-in-file`, its secrets in files of their own ([signing in with an identity provider](studio/sign-in.md#the-defaults-for-security)) | a forged, replayed or wrapped answer; another browser's sign-in; an account taken over by an address the provider did not vouch for; access kept after the provider's groups no longer give it | a provider that signs in whom it should not: the provider's own security is its own |
| Signing in through a proxy in front of the studio: a signed token checked on every request against the proxy's keys, or plain headers believed only from the proxy's addresses (`trusted_proxies`, required); a session bound to the identity it was made for ([through a proxy](studio/sign-in.md#through-a-proxy)) | a made-up or old token; headers sent by anyone who reaches the studio without the proxy; one person's session used under another's identity | a proxy that passes on a client's own copy of a header, or a studio reachable from the proxy's addresses by others: [forged headers](studio/sign-in.md#forged-headers-the-risk-and-what-closes-it) |
| Sessions: a signed cookie, `HttpOnly` and `SameSite=Strict`, good for 7 days; `Secure` with `--studio-secure-cookies` | a script on the page reading the cookie; another site sending it along | a cookie sent over plain HTTP, when the studio is reached without TLS |
| A token with every change (`x-openduct-csrf`), and changes taken only as JSON | another site a signed-in person has open acting for them | - |
| The `Host` of every request must be `localhost`, the listen address or a `--studio-host` | a site that points a name of its own at this machine (DNS rebinding) | - |
| Roles per workspace (admin, editor, viewer), and the installation's admin | a member reading or changing another workspace, or more than their role | what an editor's workflow does with the credentials of its workspace: an editor can use them, never read them |
| Credentials sealed with AES-256-GCM under a key in the workspace's `keys/` folder (`studio/` of a data directory) - or in a file given with `--studio-key-file`, kept elsewhere; in a cluster, in a topic, sealed with a key derived from the cluster secret - never shown again by the API | a copy of the broker's records without the key | whoever reads the data folder, unless the key is given with `--studio-key-file` and kept elsewhere ([unattended setup](studio/unattended-setup.md)) |
| What a failed run says - its error, a kept run, CatchErr, `trigger.error`, a log stream - with the secrets it was handed taken out by value ([what an error never says](studio/runs.md#what-an-error-never-says)) | a key sent to a chat or kept in a history because a service said a request back, or could not be reached | a secret given back by a step that ended well; a key typed into a request's body; one of fewer than 4 characters |
| A setup token for the first account, when the studio listens beyond this machine ([below](#the-first-account)) | someone else reaching a new studio first and making themselves its admin | - |
| Answers carry a `Content-Security-Policy` (scripts from the studio itself only, no framing; a chat's page names the sites that may frame it), `X-Content-Type-Options: nosniff` and `Referrer-Policy: no-referrer` | the page framed by another site, or made to run a script from elsewhere | - |
| Embedding: only the sites a workspace's admins name may frame the studio, its person signed in by a one-time code their server asks for with an API token; the framed session (`openduct_embed`: `Secure`, `SameSite=None`, `Partitioned`) reaches that workspace alone, at most the role given, 8 hours unless set ([embedding](studio/embedding.md)) | another site framing the studio, or a framed session reaching more than it was given | what the naming site's own server does with its token |

**What it does not do**

- **TLS only if given.** Without `--studio-tls-cert` ([the studio over HTTPS](#the-studio-over-https)), the studio
  speaks plain HTTP. Reached from another machine, everything - passwords, sessions, credentials as they are typed,
  webhook bodies - then crosses the network readable unless a proxy or a load balancer ends TLS in front of it. Give
  it a certificate, or put one there, name the studio's host with `--studio-host`, and turn on
  `--studio-secure-cookies`.
- **No second factor of its own.** A password is one factor. People who sign in through an identity provider
  ([signing in with an identity provider](studio/sign-in.md)) pass its second factor, where it asks for one.
- **No limit on requests** beyond failed sign-ins, each webhook's own guards and each API token's requests a minute:
  a proxy in front is where to put one.

### The first account

A studio with no account gives its admin's account to the first visit. On `127.0.0.1` that is whoever started it.
A studio that listens on any other address - `--studio-listen 0.0.0.0:5480`, which the container image sets - can
be reached by someone else first, so there the first account also needs a **setup token**:

- OpenDuct makes one at its start and writes it to its output - the line that begins `Setup token:` (with Docker,
  `docker logs <container>`; on Kubernetes, `kubectl logs <pod>`). It is 160 random bits, is kept in memory only,
  and a new one is made at each start until an account exists. It is never written to the log file.
- The first visit asks for it beside the name, the address and the password (`"setup_token"` in
  `POST /api/setup`). Without it, or with another, the answer is 403 and no account is made; an address that keeps
  trying waits, as for failed sign-ins.
- Once an account exists, setup is refused whatever is sent, and no token is made or asked for again.
- Or make the admin as OpenDuct starts, with no first visit: `--setup-admin` with `--admin-token-file`;
  `--no-password-sign-in` takes no passwords at all ([unattended setup](studio/unattended-setup.md)).
- `--studio-setup-token-file <file>` (`OPENDUCT_STUDIO_SETUP_TOKEN_FILE`) gives a token of your own instead: one
  line of 16 characters or more. It is then asked for on any address - use it for a studio on `127.0.0.1` behind a
  proxy on the same machine, which is as reachable as one on `0.0.0.0` - and it is not written to the output.
- The nodes of a cluster serve one studio, so each makes the same token, from the secret they share: whichever node
  the first visit reaches takes the one any of them wrote.

**Before a studio is opened to a network:** TLS (its own, or in front of it); `--studio-host` and `--studio-secure-cookies` set;
the first account made (with the setup token); and the broker's port not reachable by anyone but the nodes, or
secured as the sections above say.

### Tokens

- **A workspace's API tokens** (Settings, *API tokens*): how CI and other programs call the studio's API. Each has
  a role (never above its maker's), an end date (90 days unless set, a year at most), if wanted the workflows or
  the parts of the [public API](api.md) it may reach, and a number of requests a minute (120 unless set, 1,000 at
  most); it is shown once and kept as a hash.
- **The admin token** (`--admin-token-file`, with `--setup-admin`): acts as the installation's admin on the studio's
  API, for a studio set up with no first visit ([unattended setup](studio/unattended-setup.md)).
- **The installation's token** (`--installation-token-file`): lets a program of whoever runs the installation hold
  and release runs, and read usage and activity ([the installation's API](studio/installation.md)). It is read from
  a file, kept as its SHA-256, and nothing else can be done with it.
- **A webhook's own guards** are the workflow's: [webhooks](#webhooks), below.

### The insecure setting in the chart and the manifest

`deploy/helm/openduct`, `deploy/kubernetes/openduct.yaml`, `deploy/compose/compose.yaml` and the `docker run` line
in the Dockerfile start the broker with `OPENDUCT_ALLOW_INSECURE=true`. This is what that means, exactly:

- The Kafka port (`9092`) takes any connection that reaches it, with no TLS, no sign-in and no access rules. (The
  replication port, `9093`, asks every node for the cluster secret, with or without this setting.)
- Whoever can connect to `9092` can read and write every topic - the studio's own records among them: workflows,
  runs and their values, accounts (password hashes), and credentials (sealed; the key is in the workspace's `keys/`
  folder or the data folder, not in a topic).
- The chart and the manifest therefore come with a `NetworkPolicy` that lets only OpenDuct's own pods reach `9092`
  and `9093`, and anyone reach the studio's port. It holds where the cluster's network plugin enforces network
  policies; where it does not, every pod in the cluster can reach the broker. The Compose file and the `docker
  run` line publish `9092` on the machine's own loopback address only: for a laptop.

For anything other than a laptop or a closed network, in order:

1. Do not publish `9092` beyond the nodes, or secure it: TLS, sign-in and access rules as the sections below say,
   then set `allowInsecure: false` (or drop `OPENDUCT_ALLOW_INSECURE`).
2. Check that the cluster enforces network policies (`kubectl get networkpolicy` shows it; the plugin's own
   documents say whether it is enforced).
3. TLS in front of the studio, `studio.hosts` set to its real name, secure cookies on (the chart's default).
4. Make the first account with the setup token straight after the install.
5. Keep the data volume private: the keys that open credentials and sign sessions are in it, unless the key is
   given with `--studio-key-file` from elsewhere. A data folder OpenDuct
   makes itself is its owner's alone (mode 0700); one that was there already is left as it is, so check an older
   one (`chmod 700`).

## TLS on the client port

```sh
openduct serve --listen 0.0.0.0:9092 --advertise broker-1.internal:9092 \
  --tls-cert /etc/openduct/broker.pem --tls-key /etc/openduct/broker.key
```

TLS 1.3 only. With `--tls-client-ca` and `--tls-client-certs optional|required`, clients may (or must) present a
certificate that authority signed; its first URI name (a workload identity such as `spiffe://example.org/hub`), or
else its first DNS name, is the principal: `User:spiffe://example.org/hub`. The subject's common name is never used.

Between brokers, replication has its own mutual TLS (`--replication-tls-*`, see [cluster](cluster.md)).

## The studio over HTTPS

```sh
openduct start --studio-listen 0.0.0.0:5480 --studio-host flows.example.com \
  --studio-tls-cert /etc/openduct/studio.pem --studio-tls-key /etc/openduct/studio.key
```

With a certificate (PEM, the studio's own first, then its chain) and its private key - or `OPENDUCT_STUDIO_TLS_CERT`
and `OPENDUCT_STUDIO_TLS_KEY` - the studio serves HTTPS and nothing else, TLS 1.3 only:

- A client that offers only TLS 1.2 is refused at the handshake. A plain HTTP request is answered `400` with "this
  studio speaks HTTPS only", and nothing is served over it: no page, no API, no webhook, form or chat.
- Session cookies are `Secure` without `--studio-secure-cookies`, and the one-time addresses of runs that wait start
  with `https://` on the studio's port (`--studio-url` sets another).
- `openduct start` stops at once, saying which, when only one of the two is given, a file cannot be read, the
  certificate file holds no certificate, or the key is not the certificate's.
- The files are read when OpenDuct starts: after renewing the certificate, restart it.

Without them, the studio speaks plain HTTP as before: keep it on `127.0.0.1`, or put it behind a proxy that ends TLS
(`--studio-secure-cookies`).

## Signing in

| Mechanism | Setting | Notes |
|---|---|---|
| SCRAM-SHA-512, SCRAM-SHA-256 | `--credentials-file users.json` | the password never crosses the wire; the broker keeps only salted, iterated keys |
| PLAIN | `--sasl-plain` (with TLS and a credentials file) | checked against the same credentials |
| OAUTHBEARER | `--token-issuer`, `--token-audience`, `--token-jwks-file` | signed tokens (RS256/384/512, ES256/384, EdDSA); `none` and shared secrets are refused; the principal is the `sub` claim (`--token-principal-claim`) |
| Client certificate | `--tls-client-ca`, `--tls-client-certs` | see above |

Names are added with the password on standard input, never as an argument:

```sh
printf '%s' "$PASSWORD" | openduct user add --file /etc/openduct/users.json --name gateway
openduct user remove --file /etc/openduct/users.json --name gateway
```

The file is written readable by its owner only and re-read by the broker when it changes: a name added or removed
takes effect without a restart. A name the broker does not know is answered like a known one until the last step,
so sign-in does not reveal which names exist.

**Sessions end.** A session lasts `--max-session-secs` (an hour by default), or until the token expires if sooner;
then the client signs in again on the same connection (Kafka clients do this themselves) or is closed. A failed
sign-in closes the connection; an address that fails ten times within a minute is kept out for the rest of it.

## Access rules

`--acl-file rules.json`, re-read when it changes (a changed file that does not parse is refused and the rules
before it stay):

```json
{
  "super_users": ["User:ops-admin"],
  "rules": [
    {"principal": "User:tenant-42", "resource": "topic", "pattern": "prefixed", "name": "t42.",
     "operations": ["read", "write", "create", "describe"], "permission": "allow"},
    {"principal": "User:tenant-42", "resource": "group", "pattern": "prefixed", "name": "t42.",
     "operations": ["read"], "permission": "allow"},
    {"principal": "User:spiffe://example.org/hub", "resource": "topic", "name": "pod-events",
     "operations": ["write"], "permission": "allow"}
  ]
}
```

- **Deny by default:** nothing is allowed unless a rule allows it; a `deny` rule wins over every `allow`.
- Resources: `topic`, `group`, `cluster` (name `kafka-cluster`), `transactional_id`, and `subject` - a subject of
  the [schema registry](registry.md#who-may-do-what). Patterns: `literal` (the name,
  or `*` for all) and `prefixed` (a tenant's name space). `host` holds a rule to one address (default `*`).
- Operations as Kafka names them: `read`, `write`, `create`, `delete`, `alter`, `describe`, `cluster_action`,
  `describe_configs`, `alter_configs`, `idempotent_write`, `all`. Read, write, delete and alter imply describe.
- What each request needs: produce - write on the topic; fetch - read; metadata and offsets - describe; creating a
  topic - create on the cluster or the topic; deleting - delete; consumer groups - read on the group (and read on
  each topic committed); an idempotent producer - write on some topic (or idempotent_write on the cluster); moving
  partitions and removing brokers - alter on the cluster.
- A listing of topics leaves out the topics a principal may not describe; asking for one by name is answered "not
  authorized". With rules on, topics are never created implicitly.

## The `openduct` command against a secured broker

```sh
export OPENDUCT_CLIENT_TLS_CA=/etc/openduct/ca.pem
export OPENDUCT_CLIENT_SASL_MECHANISM=scram-sha-512 OPENDUCT_CLIENT_USER=ops-admin
export OPENDUCT_CLIENT_PASSWORD_FILE=/run/secrets/ops-admin
openduct topic list --bootstrap broker-1.internal:9092
```

`--tls-cert`/`--tls-key` present a client certificate; `--tls-server-name` names the certificate to expect when it
is not the host connected to (a health check on `127.0.0.1`). SCRAM also checks the broker's own proof, so a
broker that only pretends to hold the credential is refused.

## Quotas

Each principal's share of a broker, in the same rules file:

```json
"quotas": {
  "User:*":         {"produce_bytes_per_sec": 10485760, "fetch_bytes_per_sec": 20971520},
  "User:tenant-42": {"produce_bytes_per_sec": 1048576}
}
```

A principal over its share is not refused: its answers are held back as long as its excess needs (a second's burst
is allowed), so a loud tenant slows itself and no one else. `throttle_time_ms` stays 0 - some clients send a request
again when an answer carries one. One address holds at most 1,000 connections at once.


## Webhooks

A workflow's webhook is reached by anyone who has its address, which is random. What else guards it is the
workflow's own (see [triggers](studio/triggers.md)):

| Guard | Protects against | Does not protect against |
|---|---|---|
| A token, or a credential (`basic`, `bearer`, `header`, `jwt`) | a caller who knows the address and not the secret | a secret that leaked: replace it |
| `allow_from:` addresses and ranges | calls from anywhere else, whatever they hold | others behind the same address (one office's NAT, a shared cloud range); a forged address behind a proxy the installation trusts but does not control |
| Failed sign-ins limited (10 a minute from one address, then a cool-off that doubles, up to an hour) | guessing a token or a password from one address | guessing spread over many addresses, or over the nodes of a cluster (each counts its own); a sender shut out by someone sharing its address |
| Repeats taken as one (`idempotency:`) | a call sent again - a retry, a sender's resend - running twice: a payment booked twice | a call sent again after its key's time (`keep`), or with a new key; a caller who can sign in reading another call's answer by sending its key with the same body |

**Repeats** are looked at only after the caller has signed in: a refused call takes no key, and its key is not
kept. What is kept of a key is its hash, its call's hash, the run's id and the answer the caller got - never the
caller's token or sign-in - in a topic the workflow's runs' retention bounds, deleted with the runs' values when
keeping is turned off ([triggers](studio/triggers.md#repeats-taken-as-one)). A caller who can sign in to the same webhook and
knows another call's key - and its body, for a key read from a header - gets that call's answer: give each sender
its own webhook, or a key it alone makes.

**The caller's address** is the connection's. Only when the connection comes from a proxy named with
`--trusted-proxy` is a forwarded address believed (`X-Forwarded-For`, else `Forwarded`): the right-most one that is
not a named proxy. Without that setting, a forwarded header changes nothing - so behind a load balancer, name it, or
every call is from the load balancer's address: one list entry lets everyone in, and one guesser shuts everyone out.
Name only proxies you run: one that passes on a header its caller wrote would let that caller claim any address.

## File links

A workflow's *Share a file by link* step ([files](studio/files.md#sharing-a-file-by-link)) puts a run's file at an
address anyone who has it can fetch, for up to 7 days. OpenDuct serves such files only when its admin turns links on
(`--file-links`, `OPENDUCT_FILE_LINKS=true`) and gives the address they are reached at (`--studio-url`, or
`--file-links-url`); off, a step that asks for one fails, saying so. A link through a store of the customer's own
(`via`) is that store's presigned address and needs neither.

| Guard | Protects against | Does not protect against |
|---|---|---|
| A token of 256 random bits in the address; only its SHA-256 kept, and the run's record shows the address with the token hidden | guessing an address; one read from the data folder, a backup or the run's history | an address its run handed on, then passed further: revoke it, and give a link a short `expires` and few `downloads` |
| An address that does not work - expired, revoked, used up, never made, links off - answered as one never made (`404`) | telling which addresses once worked | - |
| Each caller held to 240 requests and 20 addresses that do not work a minute; each link to 120 fetches a minute on a node; 16 files served at once on a node | guessing from one address; one link fetched over and over | guessing spread over many addresses, or over the nodes of a cluster (each counts its own) |
| `GET` and `HEAD` only; no listing; no session read, no cookie read or set | a link's address used to reach anything else of the studio, or anyone's session | - |
| `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; frame-ancestors 'none'; sandbox`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store` | a file that is a page or a drawing running a script, being taken for another type, or framed | a browser that ignores these headers |
| A page (HTML), a drawing (SVG), XML, scripts and PDFs only ever saved (`Content-Disposition: attachment`); pictures, video, audio and text shown where they are opened | a file a run was sent opening as a page | what the file does once it is saved and opened |
| At most 1,000 links and 1024 MiB of their files at once (`--file-links-disk-mib`); each file taken from the disk when its link ends | a workflow filling the disk with links | - |

**A separate address is safer.** On the studio's own port, a link is served from the studio's origin, beside its
page and its API. The headers above keep a file from running a script there; a browser bug that let one through
would run it as the studio's own page, with a member's session behind it. Served from an origin of its own, it could
not: `--file-links-address 0.0.0.0:5490` gives links a listener that serves them and nothing else - no page, no API,
no webhook - and the studio's port then serves no link. Give that listener an address of its own with
`--file-links-url`: another port is another origin; another host name is better; a name under a domain the studio's
is not under (`files.example.net` for a studio at `flows.example.com`) is best, as the studio's cookies are never
sent there. It is plain HTTP unless the studio serves HTTPS (`--studio-tls-cert`), whose certificate it then uses:
put it behind the same kind of proxy as the studio, with a certificate for its own name.

## What a workflow may reach

A workflow or a pipeline reaches the internet, and nothing on the machine's own network - loopback, the private and
shared ranges, link-local (a cloud's metadata service among them), the ranges kept for protocols and documents, and
IPv6 addresses that carry one of those (mapped, NAT64, 6to4) - unless OpenDuct is started with
`--allow-private-network`.

| Guard | Protects against | Does not protect against |
|---|---|---|
| HTTP steps, apps, web pages and pipelines' web connectors: every name is resolved by OpenDuct, only its public addresses are used, and the connection goes to an address that was checked; an address in a URL and every redirect are checked too | a workflow reading what sits beside OpenDuct; a name that answers with a public address once and a private one the next time (DNS rebinding) | a service on the internet that itself forwards to your network |
| A workflow's other steps (SQL databases, mail, SFTP and FTP, Redis and the other stores): the host is resolved, every address it has is checked, and the connection goes to one of those | the same | the same |
| A pipeline's other connectors (PostgreSQL, MySQL and MongoDB changes, MQTT, Modbus, OPC UA, BACnet, ROS 2, Kafka): the host is resolved and checked when the pipeline is started | a host that is, or names, an address on the machine's network | **DNS rebinding**: the connector resolves the name again each time it connects, so a name whose owner answers differently later can lead inside. Only a workspace's editors write pipelines. Where that matters, keep OpenDuct in a network segment that cannot reach what it must not, or give such connectors addresses, not names |

CAN interfaces and serial ports are devices on this machine: in the studio, a pipeline opens one only when
OpenDuct is started with `--allow-private-network`.

An e-invoice a workflow reads is XML from outside: the step that reads it refuses a DTD outright, so no external
entity is read and no entity is expanded, fetches nothing, and limits its size, depth and number of elements
([e-invoices](studio/e-invoices.md#safety)).

## What a model is sent

A request to a model leaves with the values in it that have a recognisable shape replaced by numbered placeholders -
`[email 1]`, `[card 1]`, `[secret 1]` - and the values are put back in the answer: every AI step, agent turn, chat
answer, retrieval and computer use, with nothing to set. It is not a promise that no personal data reaches a model:
a person's name, a postal address, free text about someone and the contents of a file have no such shape, and go as
they are. The values are held in memory for that one call; a step's record
counts what was masked, by kind, and never holds a value. What is found, and what is not (names, addresses, the bytes
of a file), is in [AI steps](ai-steps.md#what-is-masked-before-a-model-is-asked), with how to keep the rest out. An installation whose models are its own turns
it off for every workflow with `openduct start --model-calls-unmasked`.

| Guard | Protects against | Does not protect against |
|---|---|---|
| Placeholders for what has a shape: e-mail addresses, phone numbers, cards (Luhn), IBANs (mod 97), IP addresses, national id numbers (their checks), keys, tokens, private keys, passwords in links or beside their names | a model's service, or its logs, keeping the people and the keys a workflow handles | a name, an address, a value with no shape it knows (a password in plain words, a key of a shape not listed); what is in a file's bytes; a model told the values some other way (a tool that fetches them is answered with placeholders too, but a step that sends them anywhere else does) |
## App sign-ins

When a person connects an app at its vendor (OAuth 2.0, see [apps](apps.md#signing-in-with-oauth-20)), the vendor
sends them back to an address the studio's settings give (`--studio-url`, else `localhost` on this machine alone) -
never one built from the request, so a forged `Host` cannot send an authorization code elsewhere. The state that goes
with them names the installation, is signed with the installation's key, lasts ten minutes and is taken once; one
changed, replayed, too late or another installation's is refused. The client the sign-in goes through - the Client ID
and secret of the person's own app at the vendor - is the credential's, sealed with it like any other credential's
key; the installation holds no client of its own with any vendor.

## Checking a release

Every release's packages and image carry signed records, kept by GitHub: how each was built (from which commit, by
which workflow) and what is in it (bills of materials for `openduct`, `openduct-python` and the studio's page). With
the [GitHub CLI](https://cli.github.com):

```sh
gh attestation verify openduct-v0.3.1-x86_64-unknown-linux-gnu.tar.gz --repo openductile/openduct
gh attestation verify oci://ghcr.io/openductile/openduct:v0.3.1 --repo openductile/openduct
```

A package that was changed after it was built, or built anywhere else, fails the check. The bills of materials are
also release files (`*.sbom.cdx.json`, CycloneDX).
