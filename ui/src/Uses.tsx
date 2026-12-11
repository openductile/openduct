// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What uses what: the editor's Uses view (the credentials, apps, workflows, variables, topics, tables and lookup
// files a workflow uses - each said to be there or missing - and the workflows that use it), and the workflows that
// use one credential, shown beside it on the Credentials page.

import { useEffect, useState } from "react";
import { call } from "./api";
import "./uses.css";

type Named = { name: string; there: boolean | null };
type Brief = { id: string; name: string; active: boolean; how: string };
export type WorkflowUses = {
  uses: {
    credentials: Named[];
    apps: string[];
    workflows: { id: string | null; name: string; there: boolean }[];
    variables: Named[];
    topics: { read: string[]; written: string[] };
    tables: Named[];
    files: Named[];
  };
  used_by: Brief[];
  fed_by: Brief[];
};
/** Every name of each kind, with the workflows that use it. */
export type Dependencies = Record<string, Record<string, { id: string; name: string }[]>>;

export const usesApi = {
  of: (id: string) => call<WorkflowUses>("GET", `/api/workflows/${encodeURIComponent(id)}/uses`),
  all: () => call<Dependencies>("GET", "/api/dependencies"),
};

function Names(props: { title: string; items: Named[] }) {
  if (props.items.length === 0) return null;
  return (
    <section className="uses-group" aria-label={props.title}>
      <h3>{props.title}</h3>
      <ul>
        {props.items.map((n) => (
          <li key={n.name} className={n.there === false ? "missing" : ""}>
            <code>{n.name}</code>
            {n.there === false && <span className="mark removed">missing</span>}
          </li>
        ))}
      </ul>
    </section>
  );
}

function Workflows(props: { title: string; items: Brief[]; onOpen: (id: string) => void }) {
  if (props.items.length === 0) return null;
  return (
    <section className="uses-group" aria-label={props.title}>
      <h3>{props.title}</h3>
      <ul>
        {props.items.map((w) => (
          <li key={w.id}>
            <button className="link" onClick={() => props.onOpen(w.id)}>
              {w.name}
            </button>{" "}
            <span className="hint">{w.how}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** The editor's Uses view of a workflow. */
export function UsesView(props: { id: string; onOpen: (id: string) => void }) {
  const [shown, setShown] = useState<WorkflowUses | null>(null);
  const [trouble, setTrouble] = useState("");
  useEffect(() => {
    usesApi.of(props.id).then(setShown).catch((e: Error) => setTrouble(e.message));
  }, [props.id]);
  if (trouble) return <p className="error banner">{trouble}</p>;
  if (!shown) return null;
  const u = shown.uses;
  const nothing =
    u.credentials.length + u.apps.length + u.workflows.length + u.variables.length + u.topics.read.length + u.topics.written.length + u.tables.length + u.files.length === 0;
  const missing = [...u.credentials, ...u.variables, ...u.tables, ...u.files].filter((n) => n.there === false).length + u.workflows.filter((w) => !w.there).length;
  return (
    <div className="uses-view">
      <p className="hint">
        {nothing ? "It uses nothing of the workspace's: no credential, app, variable, topic, table, file or other workflow." : "What the saved version uses, and the workflows that use it."}
        {missing > 0 && ` ${missing} of them the workspace does not have: a run that reaches one fails.`}
      </p>
      <div className="uses-grid">
        <Names title="Credentials" items={u.credentials} />
        <Names title="Apps" items={u.apps.map((a) => ({ name: a, there: null }))} />
        <Names title="Workflows it runs" items={u.workflows.map((w) => ({ name: w.name, there: w.there }))} />
        <Names title="Variables" items={u.variables} />
        <Names title="Topics it reads" items={u.topics.read.map((t) => ({ name: t, there: null }))} />
        <Names title="Topics it writes" items={u.topics.written.map((t) => ({ name: t, there: null }))} />
        <Names title="Data tables" items={u.tables} />
        <Names title="Lookup files" items={u.files} />
        <Workflows title="Used by" items={shown.used_by} onOpen={props.onOpen} />
        <Workflows title="Started by the topics of" items={shown.fed_by} onOpen={props.onOpen} />
      </div>
    </div>
  );
}

/** The workflows that use one name of a kind, from every dependency of the workspace. */
export function UsedBy(props: { all: Dependencies | null; kind: string; name: string }) {
  const users = props.all?.[props.kind]?.[props.name] ?? [];
  if (!props.all) return null;
  if (users.length === 0) return <span className="hint">Not used</span>;
  return (
    <span className="used-by" title={users.map((u) => u.name).join(", ")}>
      {users.length === 1 ? users[0]!.name : `${users.length} workflows`}
    </span>
  );
}
