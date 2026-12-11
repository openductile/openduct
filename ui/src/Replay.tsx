// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A kept run put to work again, from the run's own page: replayed through the workflow as it is now - its outside
// steps answered from what the run recorded, nothing sent - with what this version would have done differently, step
// by step; kept as a case of the workflow, masked; and, for a run whose agent called tools, made into a new workflow
// of fixed steps that asks no model, switched off. Each needs a run kept whole: the studio says so when it is not.

import { useState } from "react";
import { api, type Drafted, type Replayed, type Run } from "./api";

/** The agent steps of a run that ended well that called tools in it. */
export function agentsThatCalled(run: Run): string[] {
  if (run.status !== "done") return [];
  return run.steps
    .filter((s) => s.kind === "agent" && !s.error)
    .filter((s) => {
      const calls = (s.result as { calls?: unknown } | null)?.calls;
      return Array.isArray(calls) && calls.length > 0;
    })
    .map((s) => s.name);
}

/** What became of a run's calls, in a sentence or two. */
export function draftedNote(d: Drafted): string {
  const parts = [`Made the workflow ${d.workflow.name}, switched off: ${d.calls} ${d.calls === 1 ? "call" : "calls"} as steps.`];
  if (d.from_trigger.length > 0) parts.push(`Read from the trigger: ${d.from_trigger.join("; ")}.`);
  if (d.left_out.length > 0) parts.push(`Left out: ${d.left_out.join("; ")}.`);
  const masked = Object.entries(d.masked).map(([kind, n]) => `${n} ${kind}`);
  if (masked.length > 0) parts.push(`Masked, to be put in by hand: ${masked.join(", ")}.`);
  parts.push("Check each step before you switch it on.");
  return parts.join(" ");
}

export function RunReplay(props: { workflow: string; run: Run }) {
  const [replayed, setReplayed] = useState<Replayed | null>(null);
  const [note, setNote] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [drafted, setDrafted] = useState<Drafted | null>(null);
  const run = props.run.run;
  const agents = agentsThatCalled(props.run);
  // A run still going, or one shown without its values, has nothing to replay.
  if (!run || props.run.status === "waiting" || props.run.status === "held" || props.run.hidden || props.run.kept) return null;
  const attempt = async (work: () => Promise<void>) => {
    setNote(null);
    try {
      await work();
    } catch (e) {
      setNote({ kind: "error", text: e instanceof Error ? e.message : "it could not be done" });
    }
  };
  const replay = () => attempt(async () => setReplayed(await api.replay(props.workflow, run)));
  const keep = () =>
    attempt(async () => {
      const name = window.prompt("A name for the case (letters, digits, - and _):", "");
      if (!name) return;
      const kept = await api.keepAsCase(props.workflow, run, name.trim());
      const passed = kept.result?.passed ? "It passes on this version." : `On this version it differs: ${kept.result?.differed?.[0] ?? "see the cases"}.`;
      setNote({ kind: "ok", text: `Kept as the case ${name.trim()}, in version ${kept.version}. ${passed} ${kept.stores}` });
    });
  const draft = () =>
    attempt(async () => {
      let step: string | undefined;
      if (agents.length > 1) {
        const said = window.prompt(`Which agent's calls? (${agents.join(", ")})`, agents[0]);
        if (!said) return;
        step = said.trim();
      }
      const made = await api.draftFromRun(props.workflow, run, step);
      setDrafted(made);
      setNote({ kind: "ok", text: draftedNote(made) });
    });
  return (
    <div className="run-replay">
      <button type="button" onClick={replay} title="Put this run's record through the workflow as it is now. Nothing is sent.">
        Replay on this version
      </button>{" "}
      <button type="button" onClick={keep} title="Keep this run's input and its outside steps' results, masked, as a case of the workflow.">
        Keep as a case
      </button>
      {agents.length > 0 && (
        <>
          {" "}
          <button type="button" onClick={draft} title="A new workflow, switched off, that makes the calls this run's agent made - each its tool's own step - and asks no model.">
            Make a workflow from this run
          </button>
        </>
      )}
      {note && <p className={note.kind === "ok" ? "ok" : "error-text"}>{note.text}</p>}
      {drafted && (
        <p>
          <a href={`/workflows/${encodeURIComponent(drafted.workflow.id)}`}>Open {drafted.workflow.name}</a>
        </p>
      )}
      {replayed && (
        <>
          <table className="cases-table">
            <tbody>
              {replayed.steps.map((s, i) => (
                <tr key={`${s.step}-${i}`}>
                  <td>{s.step}</td>
                  <td>
                    <span className={`status ${s.differs ? "failed" : "done"}`}>{s.replay}</span>
                  </td>
                  <td>{s.detail.map((d) => <div key={d}>{d}</div>)}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="tg-note">
            {replayed.says} {replayed.ended.then === replayed.ended.now ? `The run ended ${replayed.ended.now} then and now.` : `The run ended ${replayed.ended.then} then; now ${replayed.ended.now}.`}{" "}
            {replayed.goal.now && replayed.goal.then !== replayed.goal.now ? `Goal then: ${replayed.goal.then ?? "not measured"}. Now: ${replayed.goal.now}. ` : ""}
            {replayed.stored}
          </p>
        </>
      )}
    </div>
  );
}
