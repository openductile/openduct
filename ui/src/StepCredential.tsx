// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's credential, all of it in the step's window: picked from the workspace's, or a new one made there (the
// same window as the Credentials page's, its kind already the step's); one whose sign-in never finished, or ran out,
// connected there, the service's sign-in in a window of its own; and any of them checked - asked of its service as
// the step would ask it, nothing written - its answer in words under it.

import { createContext, useContext, useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, type CredentialCheck, type CredentialKinds, type CredentialSummary } from "./api";
import { CredentialWindow } from "./CredentialWindow";
import { connected, signInWindow, type SignInWindow } from "./signInWindow";
import { Sym } from "./Sym";
import "./stepWindow.css";
import { kindLook } from "./credentialLook";

/** The workspace's credentials read again, after one is made or connected in a step's window. */
export const CredentialsReload = createContext<() => Promise<void>>(async () => undefined);

/** How long the kinds of credential, once asked, serve every step's window: a custom app added since is seen after. */
const KINDS_KEPT_MS = 30_000;
let kindsAsked: { at: number; answer: Promise<CredentialKinds> } | null = null;

/** The kinds of credential and the address a sign-in comes back to - none, when the studio says nothing of them. */
export function credentialKinds(): Promise<CredentialKinds> {
  if (kindsAsked && Date.now() - kindsAsked.at < KINDS_KEPT_MS) return kindsAsked.answer;
  const answer = api.credentialKinds().then(
    (k) => ({ ...k, kinds: Array.isArray(k?.kinds) ? k.kinds : [] }),
    (e: unknown) => {
      kindsAsked = null;
      throw e;
    },
  );
  kindsAsked = { at: Date.now(), answer };
  return answer;
}

/** What a check said, or a sign-in under way, shown under the picker. */
export type Said = { tone: "good" | "bad" | "note"; text: string; connect?: boolean } | { tone: "waiting"; text: string };

/** A credential's doctor: what is known of `name` (its kind, whether its sign-in finished), and Check and Connect,
 * what they said kept to show. `all` is the workspace's credentials; `onSignedIn` hears of a sign-in that came back
 * - the one asked for here, or one made in a credential's window (`openSignIn`). */
export function useCredentialDoctor(name: string, all: CredentialSummary[], onSignedIn?: (name: string) => void) {
  const reload = useContext(CredentialsReload);
  const [kinds, setKinds] = useState<CredentialKinds | null>(null);
  const [said, setSaid] = useState<Said | null>(null);
  const [checking, setChecking] = useState(false);
  const [waiting, setWaiting] = useState<SignInWindow | null>(null);
  // A sign-in under way: what it made is checked once the service sends the person back, not before.
  const signing = useRef(false);
  useEffect(() => {
    credentialKinds().then(setKinds).catch(() => undefined);
  }, []);
  // Another credential: what was said of the last one no longer holds.
  useEffect(() => setSaid(null), [name]);
  useEffect(() => () => waiting?.stop(), [waiting]);
  const chosen = all.find((c) => c.name === name);
  const spec = kinds?.kinds?.find((k) => k.kind === chosen?.kind);
  // A sign-in at a service that never finished: said at once, before anything is asked.
  const notConnected = !!spec?.connect && !!chosen && !connected(chosen);
  const check = async (which = name) => {
    if (!which) return;
    setChecking(true);
    try {
      setSaid(fromCheck(await api.checkCredential(which)));
    } catch (e) {
      setSaid({ tone: "bad", text: e instanceof Error ? e.message : "it could not be checked" });
    } finally {
      setChecking(false);
    }
  };
  // The sign-in window, opened at the click; once it is back, the credential is read again and checked.
  const openSignIn = (which: string) => {
    const w = signInWindow(which);
    signing.current = true;
    setWaiting(w);
    setSaid({ tone: "waiting", text: "Signing in, in another window…" });
    void w.done.then(async (back) => {
      signing.current = false;
      setWaiting(null);
      if (!back.text) return setSaid(null);
      await reload();
      if (back.ok) {
        onSignedIn?.(which);
        await check(which);
      } else setSaid({ tone: "bad", text: back.text, connect: true });
    });
    return w;
  };
  const connect = async () => {
    if (!chosen) return;
    const w = openSignIn(chosen.name);
    try {
      w.go(await api.oauthStart(chosen.kind, chosen.name));
    } catch (e) {
      w.cancel();
      setSaid({ tone: "bad", text: e instanceof Error ? e.message : "cannot connect it" });
    }
  };
  return { kinds, chosen, spec, notConnected, said, checking, waiting, signing, check, connect, openSignIn, reload };
}

/** What Check or Connect said, with what can be done next: stop waiting, or connect again. */
export function DoctorSaid({ doctor }: { doctor: ReturnType<typeof useCredentialDoctor> }) {
  const { said, waiting, spec, chosen } = doctor;
  if (!said) return null;
  return (
    <p className={`credential-said ${said.tone}`} role="status">
      {said.text}{" "}
      {said.tone === "waiting" && waiting && (
        <button type="button" className="link" onClick={() => waiting.stop()}>
          Stop waiting
        </button>
      )}
      {said.tone !== "waiting" && said.connect && spec?.connect && (
        <button type="button" className="link" onClick={() => void doctor.connect()}>
          Connect {chosen?.name} again
        </button>
      )}
    </p>
  );
}

export function StepCredential(props: {
  /** The workspace's credentials, every kind. */
  all: CredentialSummary[];
  /** Whether the step may name a credential of this kind. */
  takes: (kind: string) => boolean;
  value: string;
  onChange: (v: string) => void;
  optional?: boolean;
}) {
  const [making, setMaking] = useState(false);
  const doctor = useCredentialDoctor(props.value, props.all, props.onChange);
  const { kinds, chosen, spec, notConnected, said, checking, waiting, check, connect } = doctor;
  const credentials = props.all.filter((c) => props.takes(c.kind));
  const offered = (kinds?.kinds ?? []).filter((k) => props.takes(k.kind));
  return (
    <div className="step-credential">
      <label>
        Credential {props.optional && <span className="hint">optional</span>}
        <span className="credential-row">
          <select value={props.value} onChange={(e) => props.onChange(e.target.value)}>
            <option value="">{credentials.length ? "choose one" : "none yet: add one"}</option>
            {credentials.map((c) => {
              const k = kinds?.kinds.find((x) => x.kind === c.kind);
              return (
                <option key={c.name} value={c.name}>
                  {c.name} ({kindLook(c.kind, k?.label, k?.app, k?.service).name})
                </option>
              );
            })}
          </select>
          {offered.length > 0 && (
            <button type="button" className="quiet" title="A new credential for this step" onClick={() => setMaking(true)}>
              <Sym name="plus" />
              New
            </button>
          )}
          {chosen && !notConnected && (
            <button type="button" className="quiet" disabled={checking || !!waiting} title="Ask the service, as this step would: nothing is written" onClick={() => void check()}>
              {checking ? "Checking…" : "Check"}
            </button>
          )}
        </span>
      </label>
      {notConnected && !said && (
        <p className="credential-said note">
          Not connected yet: sign in at {spec?.service ?? "the service"}.{" "}
          <button type="button" className="link" onClick={() => void connect()}>
            Connect {chosen?.name}
          </button>
        </p>
      )}
      <DoctorSaid doctor={doctor} />
      {making &&
        kinds &&
        createPortal(
          <CredentialWindow
            kinds={offered}
            comeBack={{ address: kinds.callback, needs: kinds.callback_needs }}
            editing={{ name: freeName(offered[0]?.app ?? offered[0]?.kind ?? "credential", props.all), kind: offered.length === 1 ? (offered[0]?.kind ?? null) : null, fresh: true }}
            signIn={doctor.openSignIn}
            onCancel={() => setMaking(false)}
            onDone={(name) => {
              setMaking(false);
              // Kept: picked for the step, and - a key typed in, not a sign-in under way - checked at once.
              void doctor.reload().then(async () => {
                props.onChange(name);
                if (!doctor.signing.current) await check(name);
              });
            }}
          />,
          document.body,
        )}
    </div>
  );
}

/** What a check's answer says, in the tone it is shown in. */
export function fromCheck(c: CredentialCheck): Said {
  const by = c.asked ? ` (asked: ${c.asked})` : "";
  if (c.works === true) return { tone: "good", text: `${c.words}${by}` };
  if (c.works === null) return { tone: "note", text: c.words };
  return { tone: "bad", text: `${c.words}${by}`, connect: c.state === "not_connected" || c.state === "run_out" };
}

/** A name no credential of the workspace has yet: the app's, then with 2, 3... after it. */
export function freeName(base: string, taken: { name: string }[]): string {
  const clean = base.replace(/[^A-Za-z0-9_]/g, "_") || "credential";
  const names = new Set(taken.map((t) => t.name));
  if (!names.has(clean)) return clean;
  for (let n = 2; ; n++) if (!names.has(`${clean}_${n}`)) return `${clean}_${n}`;
}
