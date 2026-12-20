// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Policies, for the installation's admin: which kinds of steps, which apps and which kinds of credentials every
// workspace - or one of them - may use. The installation's and a workspace's both apply.

import { useEffect, useState, type FormEvent } from "react";
import { api, type Policies, type Policy, type PolicyMode, type PolicyRule, type WorkspaceSummary } from "./api";
import "./policies.css";

const INSTALLATION = "installation";
const MODES: { mode: PolicyMode; label: string }[] = [
  { mode: "all", label: "All" },
  { mode: "only", label: "Only these" },
  { mode: "except", label: "All but these" },
];
const RULES: { field: "steps" | "apps" | "credentials"; label: string; example: string }[] = [
  { field: "steps", label: "Kinds of steps", example: "command, ssh, javascript, python" },
  { field: "apps", label: "Apps", example: "slack, github" },
  { field: "credentials", label: "Kinds of credentials", example: "ssh, s3" },
];
const OPEN: PolicyRule = { mode: "all", names: [] };

function RuleEditor(props: { label: string; example: string; rule: PolicyRule; known?: string[]; onChange: (r: PolicyRule) => void }) {
  const [text, setText] = useState(props.rule.names.join(", "));
  const list = `policy-${props.label.replace(/\W+/g, "-").toLowerCase()}`;
  return (
    <fieldset className="policy-rule">
      <legend>{props.label}</legend>
      <select aria-label={`${props.label}: which`} value={props.rule.mode} onChange={(e) => props.onChange({ mode: e.target.value as PolicyMode, names: e.target.value === "all" ? [] : props.rule.names })}>
        {MODES.map((m) => (
          <option key={m.mode} value={m.mode}>
            {m.label}
          </option>
        ))}
      </select>
      {props.rule.mode !== "all" && (
        <>
          <input
            aria-label={`${props.label}: names`}
            list={props.known ? list : undefined}
            value={text}
            placeholder={props.example}
            onChange={(e) => {
              setText(e.target.value);
              props.onChange({ ...props.rule, names: e.target.value.split(/[\s,]+/).filter(Boolean) });
            }}
          />
          {props.known && (
            <datalist id={list}>
              {props.known.map((k) => (
                <option key={k} value={k} />
              ))}
            </datalist>
          )}
        </>
      )}
    </fieldset>
  );
}

export function PolicySettings(props: { workspaces: WorkspaceSummary[] }) {
  const [all, setAll] = useState<Policies | null>(null);
  const [scope, setScope] = useState(INSTALLATION);
  const [policy, setPolicy] = useState<Policy | null>(null);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const load = () =>
    api
      .policies()
      .then(setAll)
      .catch((e: Error) => setNote({ ok: false, text: e.message }));
  useEffect(() => {
    void load();
  }, []);
  useEffect(() => {
    if (!all) return;
    setPolicy(all.policies.find((p) => p.scope === scope) ?? { scope, steps: OPEN, apps: OPEN, credentials: OPEN });
  }, [all, scope]);
  if (!all || !policy) return note ? <p className="error">{note.text}</p> : <span className="set-value">…</span>;
  const kept = all.policies.some((p) => p.scope === scope);
  const save = async (e: FormEvent) => {
    e.preventDefault();
    setNote(null);
    try {
      await api.savePolicy(policy);
      await load();
      setNote({ ok: true, text: "Saved: workflows it refuses stop running." });
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot save it" });
    }
  };
  const remove = async () => {
    setNote(null);
    try {
      await api.removePolicy(scope);
      await load();
      setNote({ ok: true, text: "Removed: what it limited is allowed." });
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot remove it" });
    }
  };
  return (
    <form className="policy-settings" onSubmit={save}>
      <p className="hint">A workflow with a step a policy refuses is not saved, turned on or run; a credential of a refused kind is not made or used. The policy for every workspace and a workspace&apos;s own both apply.</p>
      <label>
        For
        <select value={scope} onChange={(e) => setScope(e.target.value)}>
          <option value={INSTALLATION}>Every workspace</option>
          {props.workspaces.map((w) => (
            <option key={w.id} value={w.id}>
              {w.name}
              {all.policies.some((p) => p.scope === w.id) ? " (has one)" : ""}
            </option>
          ))}
        </select>
      </label>
      {RULES.map((r) => (
        <RuleEditor
          key={`${policy.scope}:${r.field}`}
          label={r.label}
          example={r.example}
          rule={policy[r.field]}
          known={r.field === "steps" ? all.steps : r.field === "credentials" ? all.credentials : undefined}
          onChange={(rule) => setPolicy({ ...policy, [r.field]: rule })}
        />
      ))}
      <span className="set-inline">
        <button>Save</button>
        {kept && (
          <button type="button" className="quiet danger-quiet" onClick={() => void remove()}>
            Remove this policy
          </button>
        )}
        {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
      </span>
    </form>
  );
}
