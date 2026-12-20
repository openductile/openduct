# Running OpenDuct at home: reaching it from the internet

OpenDuct on a computer at home or in an office answers on that computer, or on the local network. That is enough to
build workflows and to run them on a schedule. It is not enough for what other systems start:

- **Webhooks**: an app (a shop, a form service, a payment provider, a chat app) sends its events to an address on the
  internet. It cannot reach `http://127.0.0.1:5480`.
- **Forms and chats** that people outside fill in or talk to.
- **Runs that wait** for an approval or a form, whose one-time address is sent to someone by e-mail.

A home connection rarely has an address of its own that stays the same, and opening a port on the router puts the
whole computer in reach. A **tunnel** does it the other way round: a small program on the computer connects out to a
service, and the service gives an address on the internet - `https://`, with a certificate - whose requests come
back through that connection. Nothing on the router changes.

Three tunnels are below. Each gives the same advice: **let the internet reach the webhook, form and chat addresses
only, and keep the studio and its API private.**

## What to let through, and what not

| Addresses | What they are | Through the tunnel |
|---|---|---|
| `/hooks/...` | Webhooks | Yes |
| `/forms/...`, `/waits/...` | Forms, and the one-time addresses of runs that wait for a form or an approval | Yes |
| `/chat/...` | Chats on a page or a site | Yes |
| `/mcp/...` | A workspace's MCP server, for AI assistants | Only if one outside uses it |
| Everything else: `/`, `/api/...` | The studio and its API: building, credentials, accounts | **No** |

OpenDuct guards this on its own too. Webhook, form, chat and MCP addresses answer whatever name they are reached by,
each guarded by its own token or form. The studio and its API answer only the names they are told: `localhost`,
the address the studio listens on, and each `--studio-host`. Reached through a tunnel's address that is not a
`--studio-host`, they refuse with `421`:

```text
{"error":"this studio is not reached by that name: start it with --studio-host <name> to allow one"}
```

So with a tunnel that lets everything through, the studio still stays closed unless its name is given. Filtering
the addresses in the tunnel as well, as below, keeps even the refusals off the internet.

## Cloudflare Tunnel (`cloudflared`)

**To try it, with no account**, a quick tunnel gives a random `https://<words>.trycloudflare.com` address until it is
stopped:

```sh
openduct start
cloudflared tunnel --url http://127.0.0.1:5480
# Your quick Tunnel has been created! Visit it at: https://<words>.trycloudflare.com
```

A webhook's address is then `https://<words>.trycloudflare.com/hooks/...` - the path the studio shows for it, after
the tunnel's address. A quick tunnel passes every path on (the studio refuses its own, as above), its address
changes every time it starts, it has no uptime guarantee, and it does not support server-sent events - which a
chat's answers as they are written, and a webhook that streams its answer, use. Cloudflare calls it a way to test.

**To keep**, a named tunnel needs a Cloudflare account and a domain whose DNS Cloudflare serves; its address stays
the same, and its rules let through only the paths given:

```sh
cloudflared tunnel login
cloudflared tunnel create openduct
cloudflared tunnel route dns openduct flows.example.com
```

```yaml
# ~/.cloudflared/config.yml
tunnel: <the tunnel's id>
credentials-file: <the file "cloudflared tunnel create" wrote>
ingress:
  - hostname: flows.example.com
    path: ^/(hooks|forms|waits|chat)/
    service: http://127.0.0.1:5480
  - service: http_status:404
```

```sh
cloudflared tunnel ingress validate
cloudflared tunnel ingress rule https://flows.example.com/hooks/abc   # which rule a path meets
cloudflared tunnel run openduct
```

From Cloudflare's documents:
[Quick Tunnels](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/do-more-with-tunnels/trycloudflare/),
[Create a locally-managed tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/get-started/create-local-tunnel/),
[Configuration file](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/configure-tunnels/local-management/configuration-file/).
`path` is a regular expression; the last rule must catch everything else.

## ngrok

ngrok needs an account (a free one has one fixed address of its own, a `*.ngrok-free.dev` name) and its agent signed
in once:

```sh
ngrok config add-authtoken <token>
```

A traffic policy lets through only the paths given:

```yaml
# openduct-policy.yml
on_http_request:
  - expressions:
      - "!(req.url.path.startsWith('/hooks/') || req.url.path.startsWith('/forms/') || req.url.path.startsWith('/waits/') || req.url.path.startsWith('/chat/'))"
    actions:
      - type: deny
        config:
          status_code: 404
```

```sh
ngrok http 5480 --traffic-policy-file openduct-policy.yml
```

From ngrok's documents: [Get Started with ngrok](https://ngrok.com/docs/getting-started/),
[ngrok Domains](https://ngrok.com/docs/universal-gateway/domains/),
[Agent Endpoints with Traffic Policy](https://ngrok.com/docs/gateway/traffic-policy/getting-started/agent-endpoints),
[Deny action](https://ngrok.com/docs/traffic-policy/actions/deny/),
[HTTP request variables](https://ngrok.com/docs/traffic-policy/variables/req/).

## Tailscale Funnel

Funnel needs a Tailscale account, the computer in its tailnet, MagicDNS and HTTPS on, and Funnel allowed for it
(the first `tailscale funnel` asks for that in the browser). The address is the computer's name in the tailnet,
`https://<computer>.<tailnet>.ts.net`. Funnel is in beta, its bandwidth is limited, and it listens on ports 443,
8443 and 10000 only.

Give each path on its own, so nothing else is published. Funnel takes the path off before it passes the request
on, so the address it goes to names the path again:

```sh
tailscale funnel --bg --set-path /hooks http://127.0.0.1:5480/hooks
tailscale funnel --bg --set-path /forms http://127.0.0.1:5480/forms
tailscale funnel --bg --set-path /waits http://127.0.0.1:5480/waits
tailscale funnel --bg --set-path /chat http://127.0.0.1:5480/chat
tailscale funnel status
tailscale funnel reset          # all of it off again
```

From Tailscale's documents: [Tailscale Funnel](https://tailscale.com/kb/1223/funnel),
[tailscale funnel command](https://tailscale.com/kb/1311/tailscale-funnel),
[tailscale serve command](https://tailscale.com/kb/1242/tailscale-serve) (the mount points `--set-path` makes). That
the path is taken off is not in those pages: it is what Tailscale's own source does (`ipn/ipnlocal/serve.go`), so
check a webhook end to end before relying on it.

## The address OpenDuct is reached by

Two settings say what the tunnel's address is:

- **`--studio-url https://flows.example.com`**: the start of the one-time addresses of runs that wait for a form or
  an approval, sent to people by e-mail. Without it they start with the studio's own address
  (`http://127.0.0.1:5480`), which nobody outside can open. It is also where vendors send a person back after
  connecting an app with a sign-in at the vendor (`<--studio-url>/oauth/callback`): with it set, connect such apps
  from the studio opened at that address (below); without it, from the studio on this computer.
- **The webhook, form and chat addresses** the studio shows start with the address the studio is open at. Opened on
  the computer itself, that is `http://127.0.0.1:5480/hooks/...`: give the sender the same path after the tunnel's
  address, `https://flows.example.com/hooks/...`.

When something is wrong, OpenDuct says which:

| What is seen | Why | What to do |
|---|---|---|
| `421` "this studio is not reached by that name: start it with --studio-host <name> to allow one" | The studio or its API was opened at the tunnel's address, which is not a `--studio-host` | Open the studio on the computer itself; or, if it must be reached from outside, add `--studio-host flows.example.com` and the sign-in below |
| `403` "a change from another site" | A change came from a page whose `Origin` is not one of the studio's names - the studio opened at one address, its page sent from another | Open the studio at one of its names, the same one each time; add the tunnel's to `--studio-host` if it is used from outside |
| An e-mailed approval or form link starts with `http://127.0.0.1:5480` | `--studio-url` is not set | `--studio-url https://flows.example.com` |
| An app's sign-in ends with "sign in to the studio first, then connect again" | The vendor sent the person back to `--studio-url`, where the studio was not signed in | Connect the app from the studio opened at the `--studio-url` address |

## If the studio must be reachable from outside

Keep it closed if it can be: use it on the computer, or reach it through an SSH tunnel or a private network. If it
must be reached from outside:

```sh
openduct start --studio-host flows.example.com --studio-url https://flows.example.com \
  --studio-secure-cookies --trusted-proxy 127.0.0.1
```

and let `/` and `/api/` through the tunnel too (in the rules above: the catch-all rule pointing at the studio
instead of `404`; without a policy file for ngrok; `tailscale funnel --bg 5480` for Tailscale).

- **The studio's own sign-in** guards it: an account's password (10 characters or more, kept as a slow hash), ten
  failed sign-ins a minute from one address and that address waits. There is no single sign-on and no second
  factor in the studio yet ([security](security.md)).
- **A sign-in in front of it** can be added by the tunnel's service: Cloudflare Access, for one, asks people to
  sign in with an identity provider before a request reaches OpenDuct
  ([Publish a self-hosted application](https://developers.cloudflare.com/cloudflare-one/applications/configure-apps/self-hosted-public-app/);
  its **public paths** setting leaves `/hooks/`, `/forms/`, `/waits/` and `/chat/` open to the apps and people
  that use them).
- `--studio-secure-cookies` marks the session cookie `Secure`: the tunnel speaks HTTPS to the world and plain HTTP to
  OpenDuct on the computer. `--trusted-proxy 127.0.0.1` lets OpenDuct read a webhook caller's own address from
  the `X-Forwarded-For` the tunnel adds, for the limits on failed sign-ins and form answers.

## What a tunnel does not change

- **The computer must be on**, awake and connected. A webhook sent while it is not is refused; most apps retry for a
  while, some do not. Turn off sleep on a computer that runs OpenDuct for others.
- **Schedules run on the computer's clock**: keep it set by the network. Times are in UTC unless a schedule names a
  time zone, and a time missed while the computer is off or asleep is not run afterwards
  ([triggers](studio/triggers.md)).
- **Everything is on that one computer.** Back the workspace up, to somewhere else
  ([backup and restore](backup.md)), and keep a copy of its credentials key apart from the backups.
- **Its address** is the tunnel's: a quick tunnel's changes every time, so every webhook sent to it must be changed
  too. A named tunnel's, ngrok's own and Tailscale's stay the same.

See also: [where OpenDuct keeps your work](workspace.md), [deployment](deployment.md), [security](security.md).
