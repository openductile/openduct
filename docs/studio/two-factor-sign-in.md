# Two-factor sign-in

After the studio's own password, or a directory's (LDAP), a code from an authenticator app: any app that takes a
typed-in key and shows the six-digit codes of RFC 6238, a new one every 30 seconds. A workspace's admins can ask it
of everyone who opens the workspace.

A person who signs in through the organisation's identity provider - OpenID Connect, Entra ID, SAML, or a proxy in
front of the studio ([signing in with an identity provider](sign-in.md)) - is asked for a second factor there, as
the organisation sets it up, and has no code of the studio's to turn on. An LDAP directory is different: it checks a
user name and a password and nothing more, so a directory sign-in is one factor. A person who signs in with the
directory turns the studio's code on as anyone else does, confirming with the directory's user name and password, and
a workspace that asks everyone for a code asks them too.

## Turning it on

*Settings → Account → Two-factor sign-in → Turn on*:

1. Type your password again (for a directory's account: the directory's user name and password).
2. Add the key shown to your authenticator app: type it in, or open the link on your phone.
3. Enter the code the app shows. Two-factor sign-in is now on, every other session of yours ends, and ten **recovery
   codes** are shown, once. Keep them where you keep passwords: each signs in once if the phone is lost.

**Signing in** then takes the password, then a code - or, with *Use a recovery code*, one of the ten. *New recovery
codes* (the password and a code) makes ten new ones and stops the old. *Turn off* takes the password and a code too.
A directory's sign-in asks for the code after the directory's password in the same way, and the session after it
lasts as long as the directory's sessions do.

## A workspace that asks everyone

*Settings → Workspace → General → Two-factor sign-in → Ask everyone for a code* (its admins). From then on the
workspace opens only to a session signed in with a code, or through an identity provider. Someone signed in with a
password alone - the studio's or a directory's - is told to turn two-factor sign-in on and sign in again. An admin turns the switch on - or off
again - only from a session signed in with a code (or through a provider), so no one locks themselves out by mistake.

API tokens and the admin token are not people's sessions: a workspace that asks for a code does not ask them. Keep
them as you keep passwords.

## A lost phone and lost codes

The installation's admin turns the person's two-factor sign-in off (`POST /api/two-factor/reset` with
`{"user": "<id>"}`); their sessions end and they sign in with the password, then turn it on again.

## What guards it

- The key is kept sealed with the credentials' key, bound to the person, and never shown again. Recovery codes are
  kept only as their SHA-256 (80 random bits each).
- A code is taken once: a code of a time step already used is refused, so one seen over a shoulder cannot be used
  again. Codes are compared in constant time, one step either way for a clock that is a little off.
- The password step answers a ticket that lasts five minutes, signed by the studio, not a session. A new password
  ends every ticket.
- Wrong codes count against the address as wrong passwords do (ten a minute), and against the person: five wrong
  codes lock the code step for 15 minutes, then 30, doubling up to a day.
- A session says how it was signed in - the password alone, a directory's password alone, with a code, or through an
  identity provider - under its
  signature, so it cannot be changed. A session made before this was written down counts as the password alone.
- Every step is in the [audit log](audit-log.md): `account.password-checked`, `account.signed-in` (with the code),
  `account.sign-in-refused`, `account.two-factor-on`, `account.two-factor-off`, `account.recovery-codes-made`,
  `account.two-factor-reset`, `workspace.two-factor-required`. Never the key or a code.
