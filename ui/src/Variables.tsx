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
  const add = () => {
    setLines([...lines, { name: "", value: "" }]);
    setDirty(true);
  };
  const remove = (i: number) => {
    setLines(lines.filter((_, at) => at !== i));
    setDirty(true);
  };
  return (
    <div className="variables-settings">
      <p className="var-intro">Values every workflow here reads. Not for secrets: a key or a password is a credential.</p>
      <div className="var-wrap">
        <table className="var-table" aria-label="Variables">
          <colgroup>
            <col className="var-col-name" />
            <col />
            <col className="var-col-use" />
            {change && <col className="var-col-do" />}
          </colgroup>
          <thead>
            <tr>
              <th scope="col">Name</th>
              <th scope="col">Value</th>
              <th scope="col">In a step</th>
              {change && (
                <th scope="col">
                  <span className="visually-hidden">Remove</span>
                </th>
              )}
            </tr>
          </thead>
          <tbody>
            {lines.length === 0 && !change && (
              <tr>
                <td colSpan={3} className="var-empty">
                  None yet
                </td>
              </tr>
            )}
            {lines.map((l, i) => (
              <tr key={i}>
                {change ? (
                  <>
                    <td>
                      <input aria-label="Name" placeholder="region" value={l.name} onChange={(e) => edit(i, { name: e.target.value })} />
                    </td>
                    <td>
                      <input aria-label={`${l.name || "Its"} value`} placeholder="eu-west" value={l.value} onChange={(e) => edit(i, { value: e.target.value })} />
                    </td>
                  </>
                ) : (
                  <>
                    <td>
                      <code className="var-name">{l.name}</code>
                    </td>
                    <td className="var-value">{l.value}</td>
                  </>
                )}
                <td>{l.name.trim() ? <code className="var-use">{`{{ vars.${l.name.trim()} }}`}</code> : <span className="hint">-</span>}</td>
                {change && (
                  <td className="var-do">
                    <button className="quiet danger-quiet" aria-label={`Remove ${l.name || "it"}`} onClick={() => remove(i)}>
                      Remove
                    </button>
                  </td>
                )}
              </tr>
            ))}
            {change && (
              <tr className="var-add">
                <td colSpan={4}>
                  <button className="link" onClick={add}>
                    + Add a variable
                  </button>
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
      {change && (
        <div className="set-foot var-foot">
          <div className="set-foot-do">
            <button className="primary" disabled={!dirty || problem !== ""} onClick={save}>
              Save
            </button>
            {(problem || note) && <span className={problem || !note?.ok ? "error set-note" : "ok set-note"}>{problem || note?.text}</span>}
          </div>
        </div>
      )}
    </div>
  );
}
