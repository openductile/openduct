// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What one step did in the last test, preview or run: whether it worked, how long it took, its output (an AI
// step's as a conversation; any other's as JSON, its names, text, numbers and null, true and false each in their own
// colour), what it logged, and its error.

import type { ReactNode } from "react";
import type { Run, Step, StepRun } from "../api";
import { AiResult, isAi } from "../Editor";
import { FilesIn } from "../StepsFiles"; // files
import { TestNote } from "../TestNote"; // test runs
import { whyNotRun } from "./notRun";
import type { StepPath } from "./paths";

export type Status = "done" | "failed" | "stopped" | "unreached";

/** Each step's part in `run`, by name (a step in a loop: its last time). */
export function partsOf(run: Run | null): Map<string, StepRun> {
  const parts = new Map<string, StepRun>();
  for (const s of run?.steps ?? []) parts.set(s.name, s);
  return parts;
}

export function statusOf(run: Run | null, name: string | undefined): Status | undefined {
  if (!run || !name) return undefined;
  const part = partsOf(run).get(name);
  if (!part) return "unreached";
  if (part.error) return "failed";
  if (run.status === "skipped" && run.error === null && part.result === false) return "stopped";
  return "done";
}

/** A JSON text's parts: a name (a string before its colon), a string, null, true or false, or a number. */
const TOKEN = /("(?:[^"\\]|\\.)*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;
/** Beyond this many characters, the JSON is shown as plain text: as many parts as letters would be slow to draw. */
const MOST_MARKED = 200_000;

/** `value` as indented JSON, each part marked by what it is: j-key, j-text, j-number or j-literal. */
export function JsonText({ value }: { value: unknown }) {
  const text = JSON.stringify(value, null, 2);
  if (text === undefined) return null;
  if (text.length > MOST_MARKED) return <>{text}</>;
  const out: ReactNode[] = [];
  let at = 0;
  for (const m of text.matchAll(TOKEN)) {
    const i = m.index ?? 0;
    if (i > at) out.push(text.slice(at, i));
    if (m[1] !== undefined && m[2] !== undefined) {
      out.push(
        <span key={i} className="j-key">
          {m[1]}
        </span>,
        m[2],
      );
    } else {
      const kind = m[1] !== undefined ? "text" : m[3] !== undefined ? "literal" : "number";
      out.push(
        <span key={i} className={`j-${kind}`}>
          {m[0]}
        </span>,
      );
    }
    at = i + m[0].length;
  }
  if (at < text.length) out.push(text.slice(at));
  return <>{out}</>;
}

export function StepOutput(props: {
  run: Run | null;
  name: string | undefined;
  testedWhat?: string;
  /** The workflow's steps and this one's place in them: to say why it did not run. */
  steps?: Step[];
  at?: StepPath;
  /** Opens the step the reason names (the one that failed or stopped the run). */
  onOpen?: (at: StepPath) => void;
}) {
  const part = props.run && props.name ? partsOf(props.run).get(props.name) : undefined;
  if (!part) {
    const why = whyNotRun(props.steps ?? [], props.at, props.run, props.testedWhat);
    return (
      <div className="not-run">
        <p className="hint">{why.text}</p>
        {why.open && props.onOpen && (
          <button type="button" className="quiet" onClick={() => props.onOpen!(why.open!.at)}>
            Open {why.open.name}
          </button>
        )}
      </div>
    );
  }
  return (
    <div className="output">
      <p className="chips">
        <span className={part.error ? "bad" : "good"}>{part.error ? "failed" : "done"}</span>
        <span>{part.ms} ms</span>
        {part.attempts > 1 && <span>{part.attempts} tries</span>}
      </p>
      {part.error && <pre className="error-text">{part.error}</pre>}
      {isAi(part) ? (
        <AiResult step={part} />
      ) : (
        <pre className="json">
          <JsonText value={part.result} />
        </pre>
      )}
      <FilesIn value={part.result} /> {/* files */}
      <TestNote step={part} /> {/* test runs */}
      {part.logs && part.logs.length > 0 && (
        <>
          <p className="hint">What it logged</p>
          <pre className="logs">{part.logs.join("\n")}</pre>
        </>
      )}
    </div>
  );
}
