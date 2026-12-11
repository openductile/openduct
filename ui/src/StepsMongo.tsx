// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The MongoDB step's form: documents of a collection found, inserted, updated, deleted or aggregated. Filters,
// documents, changes and pipelines are written as JSON, operators and all, with values in {{ }}; each writes only the
// settings its action takes, as the engine reads them.

import { useState } from "react";
import type { Step } from "./api";
import { Grow } from "./Grow";
import { CredentialPicker, Text } from "./Steps";
import { keepFor } from "./StepsStorage";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

export const MONGO_KIND = "mongodb";

const ACTIONS: [string, string][] = [
  ["find", "Find documents"],
  ["insert", "Insert documents"],
  ["update", "Update documents"],
  ["delete", "Delete documents"],
  ["aggregate", "Aggregate (a pipeline)"],
];

/** The settings each action takes, beside its credential and collection. */
const OWN: Record<string, string[]> = {
  find: ["filter", "projection", "sort", "limit", "skip"],
  insert: ["document", "documents"],
  update: ["filter", "update", "many", "upsert", "all"],
  delete: ["filter", "many", "all"],
  aggregate: ["pipeline", "limit"],
};

/** What a new setting starts with, when an action needs it. */
const STARTS: Record<string, Fields> = {
  find: { filter: { status: "open" } },
  insert: { document: { number: "{{ value.number }}", status: "open" } },
  update: { filter: { number: "{{ value.number }}" }, update: { $set: { status: "paid" } } },
  delete: { filter: { number: "{{ value.number }}" } },
  aggregate: { pipeline: [{ $match: { status: "open" } }, { $count: "open" }] },
};

/** A new step: the open orders. */
export function freshMongo(name: string): Step {
  return { name, mongodb: { credential: "", collection: "shop.orders", action: "find", filter: { status: "open" } } };
}

function shown(value: unknown): string {
  if (value === undefined) return "";
  if (typeof value === "string") return value;
  return JSON.stringify(value, null, 2);
}

/**
 * A document written as JSON - or, where `formula` allows, one `{{ }}` that gives it in the run. What is not JSON
 * yet is kept in the field, said, and not written to the step until it is.
 */
export function JsonField(props: { label: string; hint?: string; value: unknown; onChange: (v: unknown) => void; formula?: boolean; placeholder?: string }) {
  const [text, setText] = useState(shown(props.value));
  const [wrong, setWrong] = useState("");
  const change = (next: string) => {
    setText(next);
    const t = next.trim();
    if (!t) {
      setWrong("");
      props.onChange(undefined);
      return;
    }
    if (props.formula && t.startsWith("{{") && t.endsWith("}}")) {
      setWrong("");
      props.onChange(t);
      return;
    }
    try {
      props.onChange(JSON.parse(t));
      setWrong("");
    } catch {
      setWrong("Not JSON yet: names and texts in double quotes");
    }
  };
  return (
    <label>
      {props.label} {props.hint && <span className="hint">{props.hint}</span>}
      <Grow className="code" value={text} onChange={change} placeholder={props.placeholder} />
      {wrong && <span className="warn">{wrong}</span>}
    </label>
  );
}

function Check(props: { label: string; on: boolean; set: (v: boolean) => void }) {
  return (
    <label className="check">
      <input type="checkbox" checked={props.on} onChange={(e) => props.set(e.target.checked)} />
      {props.label}
    </label>
  );
}

const number = (v: string) => (v.trim() && Number.isFinite(Number(v)) ? Number(v) : undefined);

export function MongoBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const action = String(fields.action ?? "find");
  const own = OWN[action] ?? [];
  const choose = (next: string) => {
    const kept = keepFor(next, fields, OWN, ["action", "credential", "collection"]);
    for (const [k, v] of Object.entries(STARTS[next] ?? {})) if (kept[k] === undefined) kept[k] = v;
    if (next === "insert" && kept.documents !== undefined) delete kept.document;
    props.setBody(kept);
  };
  const flag = (name: string) => (on: boolean) => set(name, on || undefined);
  const many = fields.many === true;
  return (
    <>
      <CredentialPicker kind={MONGO_KIND} value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
      <div className="row">
        <Text label="Collection" value={String(fields.collection ?? "")} placeholder="database.collection, as shop.orders" onChange={(v) => set("collection", v.trim())} />
        <label>
          What it does
          <select value={action} onChange={(e) => choose(e.target.value)}>
            {ACTIONS.map(([a, label]) => (
              <option key={a} value={a}>
                {label}
              </option>
            ))}
          </select>
        </label>
      </div>
      {own.includes("filter") && (
        <JsonField
          key={`${action}-filter`}
          label="Which documents"
          hint={'operators as written, values in {{ }}: {"total": {"$gt": "{{ value.min }}"}}'}
          value={fields.filter}
          formula
          placeholder="{}"
          onChange={(v) => set("filter", v)}
        />
      )}
      {action === "find" && (
        <>
          <JsonField key="projection" label="Fields given" hint={'optional: {"_id": 0, "number": 1}'} value={fields.projection} onChange={(v) => set("projection", v)} />
          <JsonField key="sort" label="Sorted by" hint={'optional: {"total": -1}'} value={fields.sort} onChange={(v) => set("sort", v)} />
        </>
      )}
      {action === "insert" &&
        (fields.documents !== undefined ? (
          <JsonField key="documents" label="Documents" hint="a list, up to 1,000 - or {{ }} that gives one" value={fields.documents} formula onChange={(v) => set("documents", v)} />
        ) : (
          <JsonField key="document" label="Document" hint="values in {{ }}; an _id is given when it has none" value={fields.document} onChange={(v) => set("document", v)} />
        ))}
      {action === "insert" && (
        <button
          type="button"
          className="quiet"
          onClick={() => {
            const next: Fields = { ...fields };
            if (fields.documents !== undefined) {
              delete next.documents;
              next.document = {};
            } else {
              delete next.document;
              next.documents = [fields.document ?? {}];
            }
            props.setBody(next);
          }}
        >
          {fields.documents !== undefined ? "Insert one document" : "Insert several documents"}
        </button>
      )}
      {action === "update" && (
        <JsonField key="update" label="The change" hint={'operators: {"$set": {"status": "paid"}}, $inc, $push ...'} value={fields.update} onChange={(v) => set("update", v)} />
      )}
      {action === "aggregate" && (
        <JsonField key="pipeline" label="Pipeline" hint={'a list of stages: [{"$match": {...}}, {"$group": {...}}]'} value={fields.pipeline} onChange={(v) => set("pipeline", v)} />
      )}
      {(action === "find" || action === "aggregate") && (
        <div className="row">
          <Text label="Most documents" value={fields.limit === undefined ? "" : String(fields.limit)} placeholder="100" onChange={(v) => set("limit", number(v))} />
          {action === "find" && <Text label="Skip" value={fields.skip === undefined ? "" : String(fields.skip)} placeholder="0" onChange={(v) => set("skip", number(v))} />}
        </div>
      )}
      {(action === "update" || action === "delete") && (
        <>
          <Check label={`Every document that matches, not only the first`} on={many} set={(on) => props.setBody(on ? { ...fields, many: true } : (({ many: _m, all: _a, ...rest }) => rest)(fields))} />
          {action === "update" && <Check label="Insert one when none matches" on={fields.upsert === true} set={flag("upsert")} />}
          {many && <Check label="Yes, every document of the collection when the filter is {}" on={fields.all === true} set={flag("all")} />}
        </>
      )}
    </>
  );
}
