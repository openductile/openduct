// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The `openduct` step in the builder: the studio's own API from a workflow, with an API token of the workspace - its
// workflows, a workflow's runs and metrics, a run started, a workflow turned on or off, its credentials by name. Its
// form, its first settings, and what it says on the canvas.

import { CredentialPicker, Text } from "./Steps";

type Fields = Record<string, unknown>;

/** The steps this file has the forms of. */
export const OWN_API_KINDS = ["openduct"];

/** Each action, what the builder calls it, and the settings it keeps. */
const ACTIONS: { action: string; label: string; keeps: string[] }[] = [
  { action: "list_workflows", label: "List the workflows", keeps: [] },
  { action: "get_workflow", label: "Read a workflow", keeps: ["workflow"] },
  { action: "list_runs", label: "List runs", keeps: ["workflow", "status", "since", "limit", "steps"] },
  { action: "get_run", label: "Read a run", keeps: ["workflow", "run", "steps"] },
  { action: "metrics", label: "A workflow's metrics (runs, time, AI tokens)", keeps: ["workflow"] },
  { action: "run", label: "Start a run", keeps: ["workflow", "input"] },
  { action: "turn_on", label: "Make a workflow live", keeps: ["workflow"] },
  { action: "turn_off", label: "Make a workflow a draft", keeps: ["workflow"] },
  { action: "list_credentials", label: "List the credentials (names and dates, never a value)", keeps: [] },
];

export function freshOwnApi(name: string): Record<string, unknown> {
  return { name, openduct: { credential: "", action: "list_runs", status: "failed" } };
}

/** What the step says on the canvas. */
export function ownApiSummary(f: Fields): string {
  const action = String(f.action ?? "");
  const label = ACTIONS.find((a) => a.action === action)?.label ?? action;
  const workflow = typeof f.workflow === "string" && f.workflow ? `: ${f.workflow.length > 24 ? `${f.workflow.slice(0, 23)}…` : f.workflow}` : "";
  return `${label.split(" (")[0]}${workflow}`;
}

/** The step's form: the token's credential, the action, and the settings that action takes. */
export function OwnApiBody(props: { fields: Fields; set: (k: string, v: unknown) => void; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const action = String(fields.action ?? "list_runs");
  const keeps = ACTIONS.find((a) => a.action === action)?.keeps ?? [];
  const choose = (next: string) => {
    const kept = ACTIONS.find((a) => a.action === next)?.keeps ?? [];
    const rest = Object.fromEntries(Object.entries(fields).filter(([k]) => kept.includes(k)));
    props.setBody({ credential: fields.credential ?? "", action: next, ...rest });
  };
  const optional = (name: string) => (v: string) => set(name, v === "" ? undefined : v);
  const everyWorkflow = action === "list_runs";
  return (
    <>
      <div className="row">
        <CredentialPicker kind="openduct" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
        <label className="narrow">
          Action
          <select value={action} onChange={(e) => choose(e.target.value)}>
            {ACTIONS.map((a) => (
              <option key={a.action} value={a.action}>
                {a.label}
              </option>
            ))}
          </select>
        </label>
      </div>
      {keeps.includes("workflow") && (
        <Text
          label={everyWorkflow ? "Workflow (its id; empty: every workflow)" : "Workflow (its id)"}
          value={String(fields.workflow ?? "")}
          onChange={optional("workflow")}
          placeholder="{{ item.id }}"
        />
      )}
      {keeps.includes("run") && <Text label="Run (its id)" value={String(fields.run ?? "")} onChange={optional("run")} placeholder="{{ value.run }}" />}
      {keeps.includes("status") && (
        <div className="row">
          <label className="narrow">
            Only runs that
            <select value={String(fields.status ?? "")} onChange={(e) => set("status", e.target.value || undefined)}>
              <option value="">ended any way</option>
              <option value="done">are done</option>
              <option value="failed">failed</option>
              <option value="waiting">are waiting</option>
              <option value="skipped">were skipped</option>
            </select>
          </label>
          <Text label="Started since" value={String(fields.since ?? "")} onChange={optional("since")} placeholder="{{ Today() }}" />
          {typeof fields.workflow === "string" && fields.workflow !== "" && (
            <Text
              label="Its newest runs read"
              value={fields.limit === undefined ? "" : String(fields.limit)}
              onChange={(v) => set("limit", v === "" || Number.isNaN(Number(v)) ? undefined : Math.min(500, Math.max(1, Math.round(Number(v)))))}
              placeholder="50 (at most 500)"
            />
          )}
        </div>
      )}
      {keeps.includes("steps") && (
        <label className="check">
          <input type="checkbox" checked={!!fields.steps} onChange={(e) => set("steps", e.target.checked || undefined)} /> Each run's steps with their
          results (they hold the run's data)
        </label>
      )}
      {keeps.includes("input") && (
        <Text
          label="Input (JSON, or a formula)"
          value={typeof fields.input === "string" ? fields.input : fields.input === undefined ? "" : JSON.stringify(fields.input)}
          onChange={(v) => {
            if (v === "") return set("input", undefined);
            try {
              set("input", JSON.parse(v));
            } catch {
              set("input", v);
            }
          }}
          placeholder='{"order": "{{ value.id }}"}'
        />
      )}
      <p className="hint">
        With an API token of this workspace (Settings, API tokens), kept as an <code>openduct</code> credential: the step may do what the token may - a
        viewer's reads; an editor's also starts runs and makes workflows live or drafts. A list of runs gives each run's status, error, start, time and AI
        tokens, with <code>.count</code> and <code>.tokens</code> in all. A preview reads for real and only shows a run started or a workflow made live
        or a draft.
      </p>
    </>
  );
}
