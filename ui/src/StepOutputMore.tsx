// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Under a step's output, in its window: what to do when it failed (check or connect its credential, ask the
// assistant), the fields it gave back - each a click from the formula a later step reads it by - and its last runs,
// any of them shown in place of the last test.

import { useEffect, useState } from "react";
import { api, type CredentialSummary, type Run, type Step } from "./api";
import { kindOf } from "./Steps";
import { DoctorSaid, useCredentialDoctor } from "./StepCredential";
import { partsOf } from "./flow/Output";
import { Sym } from "./Sym";
import "./stepWindow.css";

/** The credential a step names, whatever its kind: its settings' `credential` - its kind's settings first, then any
 * (an app's step is known by its kind only once the apps are read). */
export function credentialOf(step: Step): string {
  const named = (body: unknown) => (body && typeof body === "object" && !Array.isArray(body) ? (body as Record<string, unknown>).credential : undefined);
  const first = named(step[kindOf(step)]);
  if (typeof first === "string") return first;
  for (const body of Object.values(step)) {
    const n = named(body);
    if (typeof n === "string") return n;
  }
  return "";
}

/** An error that says the credential is not signed in, or its key was refused: Connect, or Check, is the fix. */
const SIGN_IN = /not connected yet|sign-in has run out|connect it again/i;
const REFUSED = /answered 40[13]\b|unauthori[sz]ed|forbidden|invalid[_ ](grant|token|api[_ ]key)|expired/i;

/** A failed step's text for the assistant: its words, an email address in them never sent on. */
export function askAbout(step: Step, error: string): string {
  const masked = error.replace(/[\w.+-]+@[\w-]+(\.[\w-]+)+/g, "(an email address)").slice(0, 600);
  const kind = kindNamed(step);
  return `The step ${step.name ?? kind} (${kind}) fails with: ${masked}\nWhat is wrong, and how do I fix it?`;
}

/** What settings every step may have, whatever its kind. */
const COMMON = ["name", "retry", "on_error", "idempotency_key", "undo", "off"];

/** The step's kind: as the studio knows it, or - an app's not yet read - its one key past those every step has. */
function kindNamed(step: Step): string {
  const known = kindOf(step);
  return step[known] !== undefined ? known : (Object.keys(step).find((k) => !COMMON.includes(k)) ?? known);
}

/** What can be done about the step's error, under it. */
export function StepFix(props: { step: Step; error: string; credentials: CredentialSummary[]; onAsk?: (text: string) => void }) {
  const name = credentialOf(props.step);
  const doctor = useCredentialDoctor(name, props.credentials);
  const { chosen, spec, checking, waiting, said } = doctor;
  const signIn = SIGN_IN.test(props.error) || doctor.notConnected;
  const refused = REFUSED.test(props.error);
  return (
    <div className="step-fix-box">
      <div className="step-fix">
        {chosen && spec?.connect && (signIn || refused) && (
          <button type="button" disabled={!!waiting} onClick={() => void doctor.connect()}>
            <Sym name="plug" /> Connect {chosen.name}
          </button>
        )}
        {chosen && !doctor.notConnected && (
          <button type="button" className="quiet" disabled={checking || !!waiting} title="Ask the service, as this step would: nothing is written" onClick={() => void doctor.check()}>
            {checking ? "Checking…" : `Check ${chosen.name}`}
          </button>
        )}
        {name && !chosen && <span className="hint">There is no credential called {name}: pick one, or add one, under Credential above.</span>}
        {props.onAsk && (
          <button type="button" className="quiet" title="The assistant reads the step and its error, and proposes a fix you accept or not" onClick={() => props.onAsk!(askAbout(props.step, props.error))}>
            <Sym name="ask" /> Ask the assistant to fix it
          </button>
        )}
      </div>
      {said && <DoctorSaid doctor={doctor} />}
    </div>
  );
}

/** Each field a value holds, as the path a formula reads it by - a list by its first item - with the value shown. */
export function pathsOf(value: unknown, most = 40): { path: string; shown: string }[] {
  const out: { path: string; shown: string }[] = [];
  const walk = (v: unknown, path: string, depth: number) => {
    if (out.length >= most) return;
    const isList = Array.isArray(v);
    const isRecord = !!v && typeof v === "object" && !isList;
    if (path && (!isRecord || depth > 3)) out.push({ path, shown: short(v) });
    if (depth > 3) return;
    if (isList && (v as unknown[]).length > 0) walk((v as unknown[])[0], `${path}[0]`, depth + 1);
    if (isRecord) {
      for (const [k, inner] of Object.entries(v as Record<string, unknown>)) {
        // A formula's text doubles a quote and keeps a backslash as it is (the formula guide).
        walk(inner, `${path}${/^[A-Za-z_]\w*$/.test(k) ? `${path ? "." : ""}${k}` : `["${k.replace(/"/g, '""')}"]`}`, depth + 1);
      }
    }
  };
  walk(value, "", 0);
  return out;
}

function short(v: unknown): string {
  if (Array.isArray(v)) return `${v.length} item${v.length === 1 ? "" : "s"}`;
  const text = JSON.stringify(v) ?? "";
  return text.length > 32 ? `${text.slice(0, 31)}…` : text;
}

/** The formula a later step reads `path` of the step `name` by. */
export function formulaOf(name: string, path: string): string {
  const rest = !path ? "" : path.startsWith("[") ? path : `.${path}`;
  return `{{ steps.${name}${rest} }}`;
}

/** The fields the step gave back: a click copies the formula a later step reads one by; and its whole output. */
export function OutputFields(props: { name: string; value: unknown }) {
  const [copied, setCopied] = useState<string | null>(null);
  const paths = pathsOf(props.value);
  const copy = (text: string, what: string) =>
    navigator.clipboard?.writeText(text).then(
      () => {
        setCopied(what);
        setTimeout(() => setCopied(null), 1500);
      },
      () => setCopied("the browser did not let it be copied"),
    );
  if (props.value === undefined || props.value === null) return null;
  return (
    <details className="output-fields">
      <summary>
        Use it in a later step{copied && <span className="hint"> - copied: {copied}</span>}
      </summary>
      {paths.length > 0 && <p className="hint">Click a field to copy its formula, then paste it in a later step's box.</p>}
      <ul>
        {paths.map((p) => (
          <li key={p.path}>
            <button type="button" className="field-chip" title={formulaOf(props.name, p.path)} onClick={() => void copy(formulaOf(props.name, p.path), formulaOf(props.name, p.path))}>
              <code>{p.path}</code>
              <span>{p.shown}</span>
            </button>
          </li>
        ))}
        <li>
          <button type="button" className="field-chip whole" onClick={() => void copy(formulaOf(props.name, ""), formulaOf(props.name, ""))}>
            <code>the whole output</code>
          </button>
          <button type="button" className="field-chip whole" onClick={() => void copy(JSON.stringify(props.value, null, 2), "the output as JSON")}>
            <Sym name="copy" /> Copy as JSON
          </button>
        </li>
      </ul>
    </details>
  );
}

/** The step's last runs from the workflow's history: whether it worked, how long it took; one shown on a click. */
export function StepRuns(props: { id: string; name: string; onShow: (run: Run) => void }) {
  const [runs, setRuns] = useState<Run[] | null>(null);
  const [open, setOpen] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!open) return;
    let live = true;
    api
      .runs(props.id)
      .then((all) => live && setRuns(all))
      .catch((e: unknown) => live && setError(e instanceof Error ? e.message : "the runs could not be read"));
    return () => {
      live = false;
    };
  }, [open, props.id]);
  const mine = (runs ?? [])
    .filter((r) => partsOf(r).has(props.name))
    .sort((a, b) => (b.at ?? 0) - (a.at ?? 0))
    .slice(0, 8);
  return (
    <details className="step-runs" onToggle={(e) => setOpen((e.target as HTMLDetailsElement).open)}>
      <summary>
        <Sym name="history" /> Its last runs
      </summary>
      {error && <p className="error">{error}</p>}
      {open && runs === null && !error && <p className="hint">Reading the runs…</p>}
      {runs !== null && mine.length === 0 && <p className="hint">It has not run yet, outside tests.</p>}
      <ul>
        {mine.map((r, i) => {
          const part = partsOf(r).get(props.name)!;
          return (
            <li key={r.run ?? `${r.at}-${i}`}>
              <span className={part.error ? "bad" : "good"}>{part.error ? "failed" : "done"}</span>
              <span className="when">{r.at ? new Date(r.at).toLocaleString() : ""}</span>
              <span>{part.ms} ms</span>
              {part.error && <span className="why" title={part.error}>{part.error.split("\n")[0]}</span>}
              <button type="button" className="link" onClick={() => props.onShow(r)}>
                Show
              </button>
            </li>
          );
        })}
      </ul>
    </details>
  );
}

/** All of it, under the step's output: the fix row when it failed, its fields, its last runs. */
export function StepOutputMore(props: {
  id: string;
  step: Step;
  run: Run | null;
  credentials: CredentialSummary[];
  onShow: (run: Run) => void;
  onAsk?: (text: string) => void;
}) {
  const name = props.step.name ?? "";
  const part = props.run && name ? partsOf(props.run).get(name) : undefined;
  return (
    <div className="step-output-more">
      {part?.error && <StepFix step={props.step} error={part.error} credentials={props.credentials} onAsk={props.onAsk} />}
      {part && !part.error && name && <OutputFields name={name} value={part.result} />}
      {name && <StepRuns id={props.id} name={name} onShow={props.onShow} />}
    </div>
  );
}
