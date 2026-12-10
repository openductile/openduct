// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's own tools in its window, beside Move and Remove: switch it off (it stays in the workflow and does not
// run), make a copy of it just after it, and see and change it as text - YAML, as the workflow's file has it.

import { useEffect, useState } from "react";
import { api, type Step } from "./api";
import { innerLists } from "./Steps";
import { Sym } from "./Sym";
import "./stepWindow.css";

/** A copy of `step`, to go just after it: it and every step inside it under a name no step has (`send_copy`, then
 * `send_copy_2`...), and whatever the copy's steps read of each other reading the copies' names. */
export function duplicate(step: Step, taken: Set<string>): Step {
  const used = new Set(taken);
  const renamed = new Map<string, string>();
  const copy = structuredClone(step);
  const rename = (s: Step) => {
    if (typeof s.name === "string") {
      let name = `${s.name}_copy`;
      for (let n = 2; used.has(name); n++) name = `${s.name}_copy_${n}`;
      used.add(name);
      renamed.set(s.name, name);
      s.name = name;
    }
    for (const inner of innerLists(s)) inner.forEach(rename);
  };
  rename(copy);
  return reading(copy, renamed) as Step;
}

/** `value` with each `steps.<old>` in its text reading `steps.<new>`. */
function reading(value: unknown, renamed: Map<string, string>): unknown {
  if (typeof value === "string") {
    return value.replace(/\bsteps\.([A-Za-z_]\w*)\b/g, (whole, name: string) => (renamed.has(name) ? `steps.${renamed.get(name)}` : whole));
  }
  if (Array.isArray(value)) return value.map((v) => reading(v, renamed));
  if (value && typeof value === "object") {
    return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, reading(v, renamed)]));
  }
  return value;
}

/** The buttons in the step's header: on or off, a copy, as text. */
export function StepTools(props: { step: Step; onChange: (s: Step) => void; onDuplicate: () => void; asText: boolean; onText: (on: boolean) => void }) {
  const off = props.step.off === true;
  const switchIt = () => {
    const { off: _, ...on } = props.step;
    props.onChange(off ? on : { ...props.step, off: true });
  };
  return (
    <>
      <button
        type="button"
        className={`step-switch${off ? " is-off" : ""}`}
        role="switch"
        aria-checked={!off}
        title={off ? "Switched off: it does not run. Switch it on." : "Switch it off: it stays here and does not run"}
        onClick={switchIt}
      >
        <span className="knob" />
        {off ? "Off" : "On"}
      </button>
      <button type="button" className="icon-button" title="Make a copy of it, just after it" aria-label="Duplicate the step" onClick={props.onDuplicate}>
        <Sym name="copy" />
      </button>
      <button
        type="button"
        className={`icon-button${props.asText ? " on" : ""}`}
        title={props.asText ? "Back to its settings" : "See and change it as text (YAML)"}
        aria-label={props.asText ? "Back to its settings" : "Edit as text"}
        aria-pressed={props.asText}
        onClick={() => props.onText(!props.asText)}
      >
        <Sym name="code" />
      </button>
    </>
  );
}

/** The step as YAML, changed there and put back once it reads as a step: its kind, and its name unless it is the
 * same as another step's. */
export function StepText(props: { step: Step; taken: Set<string>; onChange: (s: Step) => void; onDone: () => void }) {
  const [text, setText] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    api
      .yamlWritten(props.step)
      .then((t) => live && setText(t))
      .catch((e: unknown) => live && setError(e instanceof Error ? e.message : "it could not be written as text"));
    return () => {
      live = false;
    };
    // Written once, when the text view opens: what is typed then is not written over.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const apply = async () => {
    if (text === null) return;
    setBusy(true);
    setError(null);
    try {
      const value = await api.yamlRead(text);
      const why = notAStep(value, props.step.name, props.taken);
      if (why) return setError(why);
      props.onChange(value as Step);
      props.onDone();
    } catch (e) {
      setError(e instanceof Error ? e.message : "it could not be read");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="step-text">
      <p className="hint">The step as its workflow's file has it. Change it, then Apply; nothing is saved until the workflow is.</p>
      <textarea
        aria-label="The step as text"
        data-plain
        spellCheck={false}
        value={text ?? ""}
        disabled={text === null}
        placeholder={text === null && !error ? "Writing it as text…" : undefined}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key === "Enter") void apply();
        }}
      />
      {error && <p className="error">{error}</p>}
      <div className="step-text-buttons">
        <button type="button" onClick={() => void apply()} disabled={busy || text === null} title="Ctrl/⌘ + Enter">
          {busy ? "Reading…" : "Apply"}
        </button>
        <button type="button" className="quiet" onClick={props.onDone}>
          Back to its settings
        </button>
      </div>
    </div>
  );
}

/** Why `value` cannot take the step's place, or null when it can. */
export function notAStep(value: unknown, was: string | undefined, taken: Set<string>): string | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) return "A step is a set of names and values (name: ..., then its kind: ...), not a list or one value.";
  const step = value as Step;
  if (typeof step.name !== "string" || !step.name) return "It needs a name: name: ...";
  if (!/^[A-Za-z_]\w*$/.test(step.name)) return `${step.name} cannot be a step's name: letters, digits and _ only, not starting with a digit.`;
  if (step.name !== was && taken.has(step.name)) return `Another step is already called ${step.name}.`;
  return null;
}
