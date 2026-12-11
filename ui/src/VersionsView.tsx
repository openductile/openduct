// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The editor's Versions view: every saved version, each with the name and note it may be given; two versions side
// by side - each one's steps in its own order, marked added, removed, changed or the same, and what changed in each
// step and in the workflow's settings, before and after; and an earlier version restored as the newest.

import { useEffect, useState } from "react";
import { api, call, type Definition, type VersionRecord } from "./api";
import { SourceOf } from "./Promote"; // developer CI/CD
import { Sym } from "./Sym";
import "./versions.css";
import { usePages } from "./Pager";

type Field = { field: string; before: string | null; after: string | null };
type Side = { step: string; place: string; kind: string; change: "added" | "removed" | "changed" | "same" };
type StepDiff = { step: string; place: string; kind: string; change: string; fields?: Field[] };
export type Compared = {
  from: { number: number; name: string | null; note: string | null };
  to: { number: number; name: string | null; note: string | null };
  compared: { settings: Field[]; steps: StepDiff[]; left: Side[]; right: Side[]; reordered: boolean; same: boolean };
};

const at = (id: string) => encodeURIComponent(id);
export const versionsApi = {
  name: (id: string, n: number, name: string, note: string) => call("PUT", `/api/workflows/${at(id)}/versions/${n}/name`, { name, note }),
  compare: (id: string, from: number, to: number) => call<Compared>("GET", `/api/workflows/${at(id)}/compare?from=${from}&to=${to}`),
  restore: (id: string, n: number) => call<{ version: number; unchanged?: boolean }>("POST", `/api/workflows/${at(id)}/versions/${n}/restore`, {}),
};

/** The workflow's settings, by the words the editor uses for them. */
const SETTING: Record<string, string> = {
  name: "Name",
  description: "Description",
  category: "Category",
  trigger: "What starts it",
  timeout: "Stop a run after",
  runs_at_once: "Runs at once",
  expect_run_every: "Expect a run every",
  sample: "Sample input",
  tool: "Offered as a tool",
  notes: "Notes on the canvas",
  groups: "Groups on the canvas",
  format: "Formulas",
};
const MARK: Record<string, string> = { added: "added", removed: "removed", changed: "changed", same: "" };

function label(v: { number: number; name: string | null }) {
  return v.name ? `v${v.number} · ${v.name}` : `v${v.number}`;
}

function StepColumn(props: { title: string; steps: Side[]; side: "left" | "right" }) {
  return (
    <section className={`compare-side ${props.side}`} aria-label={props.title}>
      <h3>{props.title}</h3>
      {props.steps.length === 0 && <p className="hint">No steps.</p>}
      <ol>
        {props.steps.map((s) => (
          <li key={`${s.place}/${s.step}`} className={`mark-${s.change}`} style={{ paddingLeft: `${0.5 + s.place.split(" › ").filter(Boolean).length * 0.5}rem` }}>
            {s.place && <span className="place">{s.place} › </span>}
            <span className="step-name">{s.step}</span> <span className="kind">{s.kind}</span>
            {MARK[s.change] && <span className={`mark ${s.change}`}>{MARK[s.change]}</span>}
          </li>
        ))}
      </ol>
    </section>
  );
}

function FieldTable(props: { fields: Field[]; caption: string; names?: Record<string, string> }) {
  return (
    <table className="list compare-fields">
      <caption>{props.caption}</caption>
      <thead>
        <tr>
          <th>Setting</th>
          <th>Before</th>
          <th>After</th>
        </tr>
      </thead>
      <tbody>
        {props.fields.map((f) => (
          <tr key={f.field}>
            <td>{props.names?.[f.field] ?? f.field}</td>
            <td className="before">{f.before ?? <span className="hint">not set</span>}</td>
            <td className="after">{f.after ?? <span className="hint">not set</span>}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Two versions side by side. */
export function CompareView(props: { shown: Compared; onRestore: (n: number) => void; onClose: () => void }) {
  const { from, to, compared } = props.shown;
  const changed = compared.steps.filter((s) => s.change === "changed" && s.fields?.length);
  return (
    <div className="compare" role="region" aria-label="Two versions side by side">
      <div className="compare-head">
        <strong>
          {label(from)} beside {label(to)}
        </strong>
        <span className="hint">
          {compared.same
            ? "These two versions are the same."
            : `${compared.steps.filter((s) => s.change === "added").length} added, ${compared.steps.filter((s) => s.change === "removed").length} removed, ${changed.length} changed${compared.reordered ? ", steps in another order" : ""}.`}
        </span>
        <button className="quiet" onClick={() => props.onRestore(from.number)}>
          Restore v{from.number}
        </button>
        <button className="quiet" onClick={props.onClose} aria-label="Close the comparison">
          <Sym name="close" />
        </button>
      </div>
      {compared.settings.length > 0 && <FieldTable fields={compared.settings} caption="The workflow's settings" names={SETTING} />}
      <div className="compare-sides">
        <StepColumn title={label(from)} steps={compared.left} side="left" />
        <StepColumn title={label(to)} steps={compared.right} side="right" />
      </div>
      {changed.map((s) => (
        <FieldTable key={`${s.place}/${s.step}`} fields={s.fields ?? []} caption={`${s.step}${s.place ? ` (in ${s.place})` : ""}`} />
      ))}
    </div>
  );
}

function NameForm(props: { v: VersionRecord; onSave: (name: string, note: string) => void; onCancel: () => void }) {
  const [name, setName] = useState(props.v.name ?? "");
  const [note, setNote] = useState(props.v.note ?? "");
  return (
    <form className="version-name" onSubmit={(e) => (e.preventDefault(), props.onSave(name, note))}>
      <input aria-label="Version name" placeholder="Before the price change" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} autoFocus />
      <input aria-label="Note" placeholder="A note (optional)" value={note} maxLength={500} onChange={(e) => setNote(e.target.value)} />
      <button type="submit" disabled={!name.trim() && Boolean(note.trim())}>
        Save
      </button>
      <button type="button" className="quiet" onClick={props.onCancel}>
        Cancel
      </button>
    </form>
  );
}

/** The Versions view of a workflow. */
export function Versions(props: { id: string; onOpen: (d: Definition) => void; onRestored: () => void }) {
  const [versions, setVersions] = useState<VersionRecord[] | null>(null);
  const [naming, setNaming] = useState<number | null>(null);
  const [pair, setPair] = useState<[number, number] | null>(null);
  const [shown, setShown] = useState<Compared | null>(null);
  const [trouble, setTrouble] = useState("");
  const [done, setDone] = useState("");
  const load = () => api.versions(props.id).then(setVersions).catch((e: Error) => setTrouble(e.message));
  useEffect(() => {
    load();
  }, [props.id]);
  const { rows: listed, pager } = usePages(versions ?? []);
  if (!versions) return trouble ? <p className="error banner">{trouble}</p> : null;
  const newest = versions[0]?.number ?? 1;
  const chosen = pair ?? [Math.max(1, newest - 1), newest];
  const compare = async (from: number, to: number) => {
    setTrouble("");
    try {
      setShown(await versionsApi.compare(props.id, from, to));
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot compare them");
    }
  };
  const restore = async (n: number) => {
    setTrouble("");
    try {
      const r = await versionsApi.restore(props.id, n);
      setDone(r.unchanged ? `v${n} is the newest already.` : `v${n} restored as v${r.version}.`);
      setShown(null);
      load();
      props.onRestored();
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot restore it");
    }
  };
  const name = async (n: number, text: string, note: string) => {
    try {
      await versionsApi.name(props.id, n, text, note);
      setNaming(null);
      load();
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot name it");
    }
  };
  const choice = (value: number, set: (n: number) => void, aria: string) => (
    <select aria-label={aria} value={value} onChange={(e) => set(Number(e.target.value))}>
      {versions.map((v) => (
        <option key={v.number} value={v.number}>
          {label({ number: v.number, name: v.name ?? null })}
        </option>
      ))}
    </select>
  );
  return (
    <div className="versions-view">
      {trouble && <p className="error banner">{trouble}</p>}
      {done && <p className="ok banner">{done}</p>}
      {versions.length > 1 && (
        <div className="compare-pick">
          Compare {choice(chosen[0], (n) => setPair([n, chosen[1]]), "Compare from")} with {choice(chosen[1], (n) => setPair([chosen[0], n]), "Compare to")}
          <button className="quiet" onClick={() => compare(chosen[0], chosen[1])}>
            Compare
          </button>
        </div>
      )}
      {shown && <CompareView shown={shown} onRestore={restore} onClose={() => setShown(null)} />}
      {pager && <div className="pager-row">{pager}</div>}
      <table className="list">
        <thead>
          <tr>
            <th>Version</th>
            <th>Name</th>
            <th>Saved</th>
            <th>From</th>
            <th>Steps</th>
            <th />
          </tr>
        </thead>
        <tbody>
          {listed.map((v) => (
            <tr key={v.number}>
              <td>v{v.number}</td>
              <td>
                {naming === v.number ? (
                  <NameForm v={v} onSave={(text, note) => name(v.number, text, note)} onCancel={() => setNaming(null)} />
                ) : (
                  <>
                    {v.name ? <strong>{v.name}</strong> : null}
                    {v.note ? <span className="hint"> {v.note}</span> : null}
                    <button className="quiet small" onClick={() => setNaming(v.number)} aria-label={`Name v${v.number}`}>
                      <Sym name="pencil" />
                      {v.name ? "" : "Name it"}
                    </button>
                  </>
                )}
              </td>
              <td>{new Date(v.created * 1000).toLocaleString()}</td>
              <td>
                <SourceOf source={v.source} />
              </td>
              <td>{v.definition?.steps?.length ?? 0}</td>
              <td className="actions">
                <button className="quiet" onClick={() => props.onOpen(v.definition)}>
                  Open in the editor
                </button>
                {v.number !== newest && (
                  <>
                    <button className="quiet" onClick={() => compare(v.number, newest)}>
                      Compare with the newest
                    </button>
                    <button className="quiet" onClick={() => restore(v.number)}>
                      Restore
                    </button>
                  </>
                )}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
