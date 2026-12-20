// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A data table as an agent's tool: the table, what the model may do with it, the rows it reaches - the run's, never
// the model's - the columns it sees, and the most rows a call gives or changes. Written as the engine reads it:
// `table: {name, actions, where, columns, max_rows, key}`. A tool whose table names one `action` is a table step the
// model fills, and keeps the step's own form.

import { useEffect, useState } from "react";
import { Pairs } from "./Steps";
import { tablesApi, type TableSummary } from "./tablesApi";

type Fields = Record<string, unknown>;

/** What the model may do, in plain words, and whether it writes. */
const ACTIONS: { action: string; label: string; writes: boolean }[] = [
  { action: "get", label: "find rows", writes: false },
  { action: "count", label: "count them", writes: false },
  { action: "insert", label: "add a row", writes: true },
  { action: "update", label: "change rows", writes: true },
  { action: "upsert", label: "add or change a row by a key", writes: true },
  { action: "delete", label: "delete rows", writes: true },
];

/** A new data table tool: it finds rows, and does nothing else until more is ticked. */
export const freshTableTool = () => ({ name: "", actions: ["get"] });

/** Whether an agent's tool is a data table the model uses itself, rather than a table step it fills. */
export function isTableTool(tool: Record<string, unknown>): boolean {
  const body = tool.table;
  return body !== null && typeof body === "object" && !Array.isArray(body) && !("action" in body);
}

function actionsOf(tool: Record<string, unknown>): string[] {
  const listed = (tool.table as Fields).actions;
  return Array.isArray(listed) ? (listed as string[]) : ["get"];
}

/** Whether a data table tool may change its table: a person may be asked first only then. */
export function tableToolWrites(tool: Record<string, unknown>): boolean {
  return isTableTool(tool) && actionsOf(tool).some((a) => ACTIONS.find((x) => x.action === a)?.writes);
}

/** The names `allow` and `approve` may name a tool by: its own, and - a data table's - each of its actions'. */
export function namesOf(tool: Record<string, unknown>): string[] {
  const name = String(tool.name ?? "");
  return isTableTool(tool) ? [name, ...actionsOf(tool).map((a) => `${name}_${a}`)] : [name];
}

export function TableToolBody(props: { fields: Fields; setBody: (body: Fields) => void }) {
  const { fields } = props;
  /** The settings changed at once: one left empty is left out. */
  const put = (changed: Fields) => {
    const next: Fields = { ...fields, ...changed };
    for (const [k, v] of Object.entries(changed)) if (v === undefined) delete next[k];
    props.setBody(next);
  };
  const setField = (name: string, value: unknown) => put({ [name]: value });
  const [tables, setTables] = useState<TableSummary[]>([]);
  useEffect(() => {
    tablesApi
      .list()
      .then((l) => setTables(l.tables))
      .catch(() => undefined);
  }, []);
  const named = String(fields.name ?? "");
  const columns = tables.find((t) => t.name === named)?.columns ?? [];
  const actions = Array.isArray(fields.actions) ? (fields.actions as string[]) : ["get"];
  const setAction = (action: string, on: boolean) => {
    const next = ACTIONS.map((a) => a.action).filter((a) => (a === action ? on : actions.includes(a)));
    put({ actions: next.length ? next : ["get"], ...(action === "upsert" && !on ? { key: undefined } : {}) });
  };
  const where = fields.where && typeof fields.where === "object" && !Array.isArray(fields.where) ? (fields.where as Record<string, string>) : null;
  const seen = Array.isArray(fields.columns) ? (fields.columns as string[]) : null;
  // The table's own columns written in YAML (created_at) are kept; with every column unticked, the model sees ids alone.
  const setSeen = (column: string, on: boolean) => {
    const now = seen ?? columns.map((c) => c.name);
    const own = (seen ?? []).filter((c) => !columns.some((x) => x.name === c));
    const next = columns.map((c) => c.name).filter((c) => (c === column ? on : now.includes(c)));
    setField("columns", next.length === columns.length && own.length === 0 ? undefined : next.length || own.length ? [...next, ...own] : ["id"]);
  };
  const key = Array.isArray(fields.key) ? (fields.key as string[]).join(", ") : String(fields.key ?? "");
  return (
    <>
      <div className="row top">
        <label>
          Table
          <select value={named} onChange={(e) => setField("name", e.target.value)}>
            <option value="">{tables.length ? "choose one" : "none yet: make one under Tables"}</option>
            {named && !tables.some((t) => t.name === named) && <option value={named}>{named}</option>}
            {tables.map((t) => (
              <option key={t.id} value={t.name}>
                {t.name}
              </option>
            ))}
          </select>
        </label>
        <label className="narrow">
          Most rows at once
          <input type="number" min={1} max={100} placeholder="10" value={String(fields.max_rows ?? "")} onChange={(e) => setField("max_rows", e.target.value === "" ? undefined : Number(e.target.value))} />
        </label>
      </div>
      <p className="field-label">What it may do</p>
      <div className="row" role="group" aria-label="What it may do">
        {ACTIONS.map((a) => (
          <label className="check" key={a.action}>
            <input type="checkbox" checked={actions.includes(a.action)} onChange={(e) => setAction(a.action, e.target.checked)} />
            {a.label}
          </label>
        ))}
      </div>
      {actions.includes("upsert") && (
        <label>
          The key it finds a row by
          <input
            data-plain
            placeholder="order_no"
            value={key}
            onChange={(e) => {
              const parts = e.target.value
                .split(",")
                .map((s) => s.trim())
                .filter(Boolean);
              setField("key", parts.length ? parts : undefined);
            }}
          />
        </label>
      )}
      <label className="check">
        <input type="checkbox" checked={fields.where !== undefined} onChange={(e) => setField("where", e.target.checked ? { customer_id: "{{ value.customer_id }}" } : undefined)} />
        Only the rows where
      </label>
      {where && <Pairs value={where} onChange={(v) => setField("where", Object.keys(v).length ? v : undefined)} keyLabel="Column" valueLabel="Value in this run" />}
      {fields.where !== undefined && !where && <p className="hint">Its rows are set in YAML: a list of comparisons, or a formula over row.</p>}
      <p className="hint">
        Worked out from the run, never from what the model gives: every call keeps to these rows, a new row gets these values, and a change that would leave them is refused. A run with no value here
        reaches no row.
      </p>
      {columns.length > 0 && (
        <>
          <p className="field-label">Columns the model sees</p>
          <div className="row" role="group" aria-label="Columns the model sees">
          {columns.map((c) => (
            <label className="check" key={c.name}>
              <input type="checkbox" checked={seen === null || seen.includes(c.name)} onChange={(e) => setSeen(c.name, e.target.checked)} />
              {c.name}
            </label>
          ))}
          </div>
        </>
      )}
      <p className="hint">
        The model gives conditions and values on the columns it sees, each of its type, and is given those columns alone. It only reads unless more is ticked; it deletes only when delete rows is.
      </p>
    </>
  );
}
