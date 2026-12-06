// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The workspace's variables, on its settings page: named values every workflow of it reads as `vars.<name>`
// ({{ vars.region }}). Every member sees them; editors change them, all at once with Save. Not for secrets: a key or a
// password is a credential's.

import { useEffect, useState } from "react";
import { api } from "./api";

/** A variable's name as a formula reads it: a letter or _ first, then letters, digits and _. */
export const VARIABLE_NAME = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/;

type Line = { name: string; value: string };

/** What is wrong with the lines, if anything: a name as a formula reads it, each once. */
export function variablesProblem(lines: Line[]): string {
  const seen = new Set<string>();
  for (const l of lines) {
    const name = l.name.trim();
    if (!name && !l.value) continue;
    if (!VARIABLE_NAME.test(name)) return `${name || "A variable"}: a name of letters, digits and _, starting with a letter or _`;
    if (seen.has(name)) return `${name} is there twice`;
    seen.add(name);
  }
  return "";
}

export function VariablesSettings(props: { workspace: string }) {
  const [lines, setLines] = useState<Line[] | null>(null);
  const [change, setChange] = useState(false);
  const [dirty, setDirty] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const shown = (values: Record<string, string>) => Object.entries(values).map(([name, value]) => ({ name, value }));
  useEffect(() => {
    setLines(null);
    api
      .variables()
      .then((got) => {
        setLines(shown(got.values));
        setChange(got.change);
      })
      .catch((e: Error) => setNote({ ok: false, text: e.message }));
  }, [props.workspace]);
  if (!lines) return <p className="hint set-loading">{note?.text ?? "…"}</p>;
  const edit = (i: number, next: Partial<Line>) => {
    setLines(lines.map((l, at) => (at === i ? { ...l, ...next } : l)));
    setDirty(true);
    setNote(null);
  };
  const problem = variablesProblem(lines);
  const save = async () => {
    const values: Record<string, string> = {};
    for (const l of lines) if (l.name.trim()) values[l.name.trim()] = l.value;
    try {
      const got = await api.saveVariables(values);
      setLines(shown(got.values));
      setDirty(false);
      setNote({ ok: true, text: "Saved: the next run reads them." });
    } catch (e) {
      setNote({ ok: false, text: e instanceof Error ? e.message : "cannot save them" });
    }
  };
  return (
    <div className="variables-settings">
      <div className="set-row">
        <div className="set-name">
          <span>Variables</span>
          <span className="hint">
            Values every workflow here reads, as <code>{"{{ vars.region }}"}</code>. Not for secrets: a key or a password is a credential.
          </span>
        </div>
        <div className="set-control">
          {lines.length === 0 && <span className="set-value">None yet</span>}
          {change && (
            <>
              <button className="quiet" onClick={() => setLines([...lines, { name: "", value: "" }])}>
                Add
              </button>
              <button disabled={!dirty || problem !== ""} onClick={save}>
                Save
              </button>
            </>
          )}
          {(problem || note) && <span className={problem || !note?.ok ? "error set-note" : "ok set-note"}>{problem || note?.text}</span>}
        </div>
      </div>
      {lines.length > 0 && (
        <ul className="variables" aria-label="Variables">
          {lines.map((l, i) => (
            <li key={i}>
              {change ? (
                <>
                  <input aria-label="Name" placeholder="region" value={l.name} onChange={(e) => edit(i, { name: e.target.value })} />
                  <input aria-label={`${l.name || "Its"} value`} placeholder="eu-west" value={l.value} onChange={(e) => edit(i, { value: e.target.value })} />
                  <button
                    className="quiet"
                    aria-label={`Remove ${l.name || "it"}`}
                    onClick={() => {
                      setLines(lines.filter((_, at) => at !== i));
                      setDirty(true);
                    }}
                  >
                    Remove
                  </button>
                </>
              ) : (
                <>
                  <code>vars.{l.name}</code> <span className="set-value">{l.value}</span>
                </>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
