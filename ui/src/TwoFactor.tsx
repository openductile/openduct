// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Two-factor sign-in: turned on with an authenticator app (its key typed in, or its link opened on the phone) and a
// first code; ten recovery codes shown once; turned off, or new codes made, with the password and a code. An account
// that signs in through a directory (LDAP) confirms with its user name and password there; one that signs in through
// another identity provider is asked there. And, for a workspace's admin, the switch that asks everyone for a code.

import { useState, type FormEvent } from "react";
import { api, type Account, type TwoFactorKey } from "./api";
import { Sym } from "./Sym";
import "./twoFactor.css";

type Note = { ok: boolean; text: string } | null;

function messageOf(err: unknown, fallback: string) {
  return err instanceof Error ? err.message : fallback;
}

/** The recovery codes, shown once: to print or keep in a password manager. */
function Codes(props: { codes: string[]; onDone: () => void }) {
  return (
    <div className="two-factor-codes" role="region" aria-label="Recovery codes">
      <p className="hint">Keep these recovery codes somewhere safe. Each signs in once if the phone is lost. They are not shown again.</p>
      <ul className="set-path">
        {props.codes.map((c) => (
          <li key={c}>
            <code>{c}</code>
          </li>
        ))}
      </ul>
      <button className="quiet" onClick={() => navigator.clipboard?.writeText(props.codes.join("\n")).catch(() => undefined)}>
        Copy
      </button>
      <button onClick={props.onDone}>I have kept them</button>
    </div>
  );
}

/** The account's two-factor sign-in, in Settings. */
export function TwoFactorSettings(props: { account: Account }) {
  const [on, setOn] = useState(Boolean(props.account.two_factor));
  const [left, setLeft] = useState(props.account.recovery_codes_left ?? null);
  const [key, setKey] = useState<TwoFactorKey | null>(null);
  const [codes, setCodes] = useState<string[] | null>(null);
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [code, setCode] = useState("");
  const [asking, setAsking] = useState<"" | "start" | "off" | "codes">("");
  const [note, setNote] = useState<Note>(null);
  const [busy, setBusy] = useState(false);
  const run = async (e: FormEvent, work: () => Promise<void>, fallback: string) => {
    e.preventDefault();
    setBusy(true);
    setNote(null);
    try {
      await work();
      setUsername("");
      setPassword("");
      setCode("");
    } catch (err) {
      setNote({ ok: false, text: messageOf(err, fallback) });
    } finally {
      setBusy(false);
    }
  };
  const directory = Boolean(props.account.directory);
  const user = directory ? username.trim() : undefined;
  if (props.account.password === false && !directory)
    return <span className="set-value">Asked by your organisation's identity provider, when it is set to</span>;
  if (codes) return <Codes codes={codes} onDone={() => setCodes(null)} />;
  if (key)
    return (
      <form className="two-factor-setup" onSubmit={(e) =>
        run(e, async () => {
          const done = await api.twoFactorConfirm(code.trim());
          setKey(null);
          setOn(true);
          setLeft(done.recovery_codes.length);
          setCodes(done.recovery_codes);
        }, "the code was not taken")}>
        <p className="hint">
          In your authenticator app, add an account and type in this key (or open <a href={key.uri}>this link</a> on the phone). Then enter the 6-digit code it shows.
        </p>
        <code className="set-path two-factor-key" aria-label="Authenticator key">
          {key.key.replace(/(.{4})/g, "$1 ").trim()}
        </code>
        <div className="set-inline">
          <input inputMode="numeric" autoComplete="one-time-code" aria-label="Code from the app" placeholder="6-digit code" maxLength={6} value={code} onChange={(e) => setCode(e.target.value.replace(/\D/g, ""))} required />
          <button disabled={busy || code.length !== 6}>
            <Sym name="key" />
            {busy ? "Checking…" : "Turn on"}
          </button>
          <button type="button" className="quiet" onClick={() => setKey(null)}>
            Cancel
          </button>
        </div>
        {note && <span className="error set-note">{note.text}</span>}
      </form>
    );
  if (asking)
    return (
      <form className="set-inline" onSubmit={(e) =>
        run(e, async () => {
          if (asking === "start") setKey(await api.twoFactorStart(password, user));
          if (asking === "off") {
            await api.twoFactorOff(password, code.trim(), user);
            setOn(false);
            setNote({ ok: true, text: "Two-factor sign-in is off." });
          }
          if (asking === "codes") {
            const done = await api.recoveryCodes(password, code.trim(), user);
            setLeft(done.recovery_codes.length);
            setCodes(done.recovery_codes);
          }
          setAsking("");
        }, "not done")}>
        {directory && <input aria-label="Your directory user name" placeholder="Directory user name" autoComplete="username" spellCheck={false} value={username} onChange={(e) => setUsername(e.target.value)} required />}
        <input type="password" aria-label={directory ? "Your directory password" : "Your password"} placeholder={directory ? "Directory password" : "Your password"} autoComplete="current-password" value={password} onChange={(e) => setPassword(e.target.value)} required />
        {asking !== "start" && <input aria-label="Code from the app, or a recovery code" placeholder="Code or recovery code" autoComplete="one-time-code" value={code} onChange={(e) => setCode(e.target.value)} required />}
        <button disabled={busy}>{asking === "start" ? "Next" : asking === "off" ? "Turn off" : "Make new codes"}</button>
        <button type="button" className="quiet" onClick={() => setAsking("")}>
          Cancel
        </button>
        {note && <span className="error set-note">{note.text}</span>}
      </form>
    );
  return (
    <span className="set-inline">
      <span className="set-value">{on ? `On${left != null ? `, ${left} recovery codes left` : ""}` : "Off"}</span>
      {on ? (
        <>
          <button className="quiet" onClick={() => setAsking("codes")}>
            New recovery codes
          </button>
          <button className="quiet danger-quiet" onClick={() => setAsking("off")}>
            Turn off
          </button>
        </>
      ) : (
        <button onClick={() => setAsking("start")}>
          <Sym name="key" />
          Turn on
        </button>
      )}
      {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
    </span>
  );
}

/** A workspace admin's switch: everyone who opens the workspace signs in with a code. */
export function RequireTwoFactor(props: { workspace: string; required: boolean; admin: boolean }) {
  const [required, setRequired] = useState(props.required);
  const [note, setNote] = useState<Note>(null);
  if (!props.admin) return <span className="set-value">{required ? "Asked of everyone" : "Each person's choice"}</span>;
  const flip = async (next: boolean) => {
    setNote(null);
    try {
      setRequired((await api.requireTwoFactor(props.workspace, next)).two_factor_required);
    } catch (err) {
      setNote({ ok: false, text: messageOf(err, "cannot change it") });
    }
  };
  return (
    <span className="set-inline">
      <label className="switch-line">
        <input type="checkbox" checked={required} onChange={(e) => flip(e.target.checked)} aria-label="Ask everyone for a code" />
        Ask everyone for a code
      </label>
      {note && <span className="error set-note">{note.text}</span>}
    </span>
  );
}

/** The second step of signing in: a code from the app, or a recovery code. */
export function CodeStep(props: { ticket: string; onDone: (s: Awaited<ReturnType<typeof api.signInCode>>) => void; onBack: () => void }) {
  const [code, setCode] = useState("");
  const [recovery, setRecovery] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError("");
    try {
      props.onDone(await api.signInCode(props.ticket, recovery ? { recovery_code: code } : { code: code.trim() }));
    } catch (err) {
      setError(messageOf(err, "the code was not taken"));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={submit}>
      <label>
        {recovery ? "Recovery code" : "Code from your authenticator app"}
        <input
          key={recovery ? "recovery" : "code"}
          inputMode={recovery ? "text" : "numeric"}
          autoComplete="one-time-code"
          value={code}
          onChange={(e) => setCode(recovery ? e.target.value : e.target.value.replace(/\D/g, ""))}
          maxLength={recovery ? 24 : 6}
          required
          autoFocus
        />
      </label>
      {error && <p className="error">{error}</p>}
      <button className="primary" disabled={busy}>
        {busy ? "Checking…" : "Sign in"}
      </button>
      <button type="button" className="quiet" onClick={() => { setRecovery(!recovery); setCode(""); }}>
        {recovery ? "Use a code from the app" : "Use a recovery code"}
      </button>
      <button type="button" className="quiet" onClick={props.onBack}>
        Start again
      </button>
    </form>
  );
}
