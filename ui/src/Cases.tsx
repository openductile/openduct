// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow's kept cases: inputs it is tried on, each with what is expected of its run. They are run from the
// window of what starts the workflow, and by the studio before the workflow is turned on - or changed while it is
// on. When some fail, a person is shown which and may turn it on all the same.

import { useState } from "react";
import { api, ApiError, type CaseResult, type CasesRun, type Definition, type WorkflowRecord } from "./api";

/** The failing cases a refusal lists, when it is one for failing cases. */
function failingOf(e: unknown): CaseResult[] | null {
  if (!(e instanceof ApiError) || e.status !== 409) return null;
  const failing = (e.data as { failing_cases?: CaseResult[] } | undefined)?.failing_cases;
  return Array.isArray(failing) && failing.length > 0 ? failing : null;
}

/** What a person is asked before a workflow whose cases fail goes live. */
export function failingWords(failing: CaseResult[]): string {
  const lines = failing.map((c) => `- ${c.case}: ${c.differed[0] ?? "failed"}`).join("\n");
  const count = failing.length === 1 ? "1 of its kept cases fails" : `${failing.length} of its kept cases fail`;
  return `${count}:\n${lines}\n\nMake it live all the same?`;
}

/** Does `change`; when the studio refuses for failing cases, asks the person and, on a yes, does it confirmed. */
export async function withCases<T>(change: (confirmed?: boolean) => Promise<T>): Promise<T> {
  try {
    return await change();
  } catch (e) {
    const failing = failingOf(e);
    if (failing && window.confirm(failingWords(failing))) return change(true);
    throw e;
  }
}

/** The workflow's cases, with a button that runs them and shows which passed and what differed. */
export function CasesPanel(props: { definition: Definition; record: WorkflowRecord }) {
  const [ran, setRan] = useState<CasesRun | null>(null);
  const [note, setNote] = useState("");
  const cases = props.definition.cases ?? [];
  if (cases.length === 0) return null;
  const run = async () => {
    setNote("");
    try {
      setRan(await api.runCases(props.record.id, props.definition));
    } catch (e) {
      setNote(e instanceof Error ? e.message : "the cases could not be run");
    }
  };
  return (
    <div className="tg-section">
      <div className="tg-field">
        <span className="tg-name">
          {cases.length} kept case{cases.length === 1 ? "" : "s"}
        </span>
        <button type="button" onClick={run}>
          Run the cases
        </button>
      </div>
      {note && <p className="error-text">{note}</p>}
      {ran && (
        <>
          <table className="cases-table">
            <tbody>
              {ran.cases.map((c) => (
                <tr key={c.case}>
                  <td>{c.case}</td>
                  <td>
                    <span className={`status ${c.passed ? "done" : "failed"}`}>{c.passed ? "passed" : "failed"}</span>
                  </td>
                  <td>{c.differed.length ? c.differed.map((d) => <div key={d}>{d}</div>) : (c.goal?.says ?? "")}</td>
                </tr>
              ))}
            </tbody>
          </table>
          <p className="tg-note">
            {ran.passed} of {ran.cases.length} passed. {ran.proves}
          </p>
        </>
      )}
      <p className="tg-note">
        Cases are kept in the workflow&apos;s file, under cases. They are run before the workflow is made live, and before a change to it goes live: when one fails, the
        studio asks before going on.
      </p>
    </div>
  );
}
