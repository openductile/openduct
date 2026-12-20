// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow as a document to keep or hand on, a PDF made from the workflow: what starts it, each step in the order it runs with what it does, its branches
// and loops, its settings, kept cases and notes - laid out as a page, and saved as a PDF by the browser's own
// printing, under the workflow's name.

import { useEffect, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import type { Definition, Step } from "./api";
import { KINDS, kindOf } from "./Steps";
import { summaryOf, triggerSummary } from "./flow/look";
import { branchesOf } from "./flow/layout";
import { triggersOf } from "./triggers"; // several triggers
import { Sym } from "./Sym";
import "./workflowDocument.css";

/** What the document is made from: the workflow as it is in the editor, saved or not (`updated` in seconds, as the
 *  server gives it). */
export type DocumentOf = { definition: Definition; active: boolean; version: number; updated: number; dirty?: boolean };

/** A step kind in words, as the list of steps to add names it. */
export function kindWords(kind: string): string {
  return KINDS.find((k) => k.kind === kind)?.label ?? kind.replace(/_/g, " ");
}

const TRIGGER_WORDS: Record<string, string> = {
  manual: "By hand",
  webhook: "A webhook",
  schedule: "A schedule",
  chat: "A chat",
  form: "A form",
};

/** One step: its number, name and kind, what it does, how it fails and retries, then its branches or its loop. */
function StepItem(props: { step: Step; n: string }): ReactNode {
  const { step, n } = props;
  const kind = kindOf(step);
  const what = summaryOf(kind, step);
  const retry = step.retry as { attempts?: number; wait?: string } | undefined;
  const branches = branchesOf(step);
  const loop = kind === "for_each" ? ((step.for_each as { steps?: Step[] } | undefined)?.steps ?? []) : null;
  return (
    <li className="doc-step">
      <div className="doc-step-head">
        <span className="doc-n">{n}</span>
        <b>{step.name || kindWords(kind)}</b>
        <span className="doc-kind">{kindWords(kind)}</span>
      </div>
      {what && <p className="doc-what">{what}</p>}
      {(retry?.attempts || step.on_error === "continue") && (
        <p className="doc-fine">
          {retry?.attempts ? `Tried up to ${retry.attempts} times${retry.wait ? `, ${retry.wait} apart` : ""}. ` : ""}
          {step.on_error === "continue" ? "If it fails, the run goes on to the next step." : ""}
        </p>
      )}
      {branches.map((b, i) => (
        <div key={b.part} className="doc-branch">
          <span className="doc-branch-label">{b.label}</span>
          <StepList steps={b.steps} at={`${n}${"abcdefghijklmnopqrstuvwxyz"[i] ?? i}`} />
        </div>
      ))}
      {loop && (
        <div className="doc-branch">
          <span className="doc-branch-label">for each item</span>
          <StepList steps={loop} at={n} />
        </div>
      )}
    </li>
  );
}

function StepList(props: { steps: Step[]; at?: string }): ReactNode {
  if (props.steps.length === 0) return <p className="doc-fine">No steps.</p>;
  return (
    <ol className="doc-steps">
      {props.steps.map((step, i) => (
        <StepItem key={`${step.name ?? ""}-${i}`} step={step} n={props.at ? `${props.at}.${i + 1}` : `${i + 1}`} />
      ))}
    </ol>
  );
}

/** Its settings that are set, in words; none of the defaults. */
function settingsOf(d: Definition): [string, string][] {
  const rows: [string, string][] = [];
  if (d.runs_at_once) rows.push(["Runs at once", `at most ${d.runs_at_once}`]);
  if (d.timeout) rows.push(["Longest run", `${d.timeout}, then it is stopped and fails`]);
  if (d.expect_run_every) rows.push(["Expected to run", `at least every ${d.expect_run_every}; a longer silence is an alert`]);
  if (d.on_failure) rows.push(["Failed runs go to", d.on_failure]);
  if (d.hide_values) rows.push(["Run values", "hidden in its history"]);
  if (d.time_saved) rows.push(["Time saved per run", String(d.time_saved)]);
  if (d.goal) rows.push(["Goal", `${d.goal.what}: ${d.goal.target}${d.goal.unit ? ` ${d.goal.unit}` : ""}`]);
  if (d.tool) rows.push(["Offered to AI assistants", d.tool.description || "as a tool"]);
  if (d.keep_runs?.for || d.keep_runs?.most) rows.push(["History kept", [d.keep_runs.for && `for ${d.keep_runs.for}`, d.keep_runs.most && `at most ${d.keep_runs.most} runs`].filter(Boolean).join(", ")]);
  return rows;
}

/** The workflow as a page over the studio, with a button that saves it as a PDF; Escape or Close puts it away. */
export function WorkflowDocument(props: { of: DocumentOf; onClose: () => void }) {
  const { definition: d, active, version, updated, dirty } = props.of;
  const close = useRef(props.onClose);
  close.current = props.onClose;
  useEffect(() => {
    // The PDF is saved under the page's title: the workflow's name. Printed, only the document shows.
    const was = document.title;
    document.title = d.name || "Workflow";
    document.documentElement.classList.add("printing-document");
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") close.current();
    };
    window.addEventListener("keydown", key);
    return () => {
      document.title = was;
      document.documentElement.classList.remove("printing-document");
      window.removeEventListener("keydown", key);
    };
  }, [d.name]);
  // Its trigger, or each of several by name.
  const triggers = triggersOf(d).map((t) => ({ name: t.name, ...triggerSummary(t.trigger) }));
  const settings = settingsOf(d);
  const notes = (d.notes ?? []).filter((n) => n.text.trim());
  const made = new Date();
  return createPortal(
    <div className="doc-wrap" role="dialog" aria-label="The workflow as a document">
      <div className="doc-tools">
        <button onClick={() => window.print()}>
          <Sym name="document" />
          Save as PDF
        </button>
        <button className="quiet" onClick={() => close.current()}>
          Close
        </button>
        <span className="hint">In the print window, choose “Save as PDF” as the destination.</span>
      </div>
      <article className="doc-sheet">
        <header className="doc-title">
          <p className="doc-eyebrow">Workflow</p>
          <h1>{d.name || "Untitled workflow"}</h1>
          {d.description && <p className="doc-lead">{d.description}</p>}
          <dl className="doc-facts">
            <div>
              <dt>Status</dt>
              <dd>{active ? "Live: its trigger starts runs" : "Draft: nothing starts it but a test"}</dd>
            </div>
            <div>
              <dt>Version</dt>
              <dd>
                v{version}, saved {new Date(updated * 1000).toLocaleString()}
                {dirty ? " (with changes not yet saved, shown here)" : ""}
              </dd>
            </div>
            {d.category && (
              <div>
                <dt>Category</dt>
                <dd>{d.category}</dd>
              </div>
            )}
          </dl>
        </header>
        <section>
          <h2>What starts it</h2>
          {triggers.length > 1 && <p className="doc-fine">Any of its {triggers.length} triggers: each run starts from the one that fired, and says which in trigger.name.</p>}
          {triggers.map((trigger, i) => (
            <p key={i}>
              {trigger.name && <code>{trigger.name}</code>} <b>{TRIGGER_WORDS[trigger.kind] ?? kindWords(trigger.kind)}</b>: {trigger.line}
            </p>
          ))}
        </section>
        <section>
          <h2>What it does</h2>
          <StepList steps={d.steps ?? []} />
        </section>
        {settings.length > 0 && (
          <section>
            <h2>Settings</h2>
            <table className="doc-table">
              <tbody>
                {settings.map(([k, v]) => (
                  <tr key={k}>
                    <th scope="row">{k}</th>
                    <td>{v}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </section>
        )}
        {(d.cases ?? []).length > 0 && (
          <section>
            <h2>Kept cases</h2>
            <p className="doc-fine">Inputs it is tried on before it goes live, each with what its run should give.</p>
            <ul className="doc-list">
              {(d.cases ?? []).map((c) => (
                <li key={c.name}>{c.name}</li>
              ))}
            </ul>
          </section>
        )}
        {notes.length > 0 && (
          <section>
            <h2>Notes</h2>
            <ul className="doc-list">
              {notes.map((n, i) => (
                <li key={i}>
                  {n.step && <b>{n.step}: </b>}
                  {n.text}
                </li>
              ))}
            </ul>
          </section>
        )}
        <footer className="doc-foot">
          Made from OpenDuct on {made.toLocaleDateString()} at {made.toLocaleTimeString()}.
        </footer>
      </article>
    </div>,
    document.body,
  );
}
