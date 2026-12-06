// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What a workflow says of its runs, in the window of what starts it: the workflow its failed runs go to, what its
// history keeps (for how long, how many, and of which runs only their steps), whether its runs are shown without their
// values, and the time each run saves a person - totalled on the dashboard.

import type { Definition, WorkflowRecord } from "./api";
import { WorkflowPicker } from "./StepsMore";

type Keep = NonNullable<Definition["keep_runs"]>;

const KEEP_FOR: [string, string][] = [
  ["", "As the installation says"],
  ["1d", "1 day"],
  ["7d", "7 days"],
  ["30d", "30 days"],
  ["90d", "90 days"],
];

const SAVED: [string, string][] = [
  ["", "Not counted"],
  ["1m", "1 min"],
  ["5m", "5 min"],
  ["15m", "15 min"],
  ["1h", "1 hour"],
];

/** A setting chosen from a few, with one written by hand in the file shown beside them. */
function Chips(props: { label: string; now: string; choices: [string, string][]; set: (v: string) => void }) {
  const choices = props.choices.some(([v]) => v === props.now) ? props.choices : [...props.choices, [props.now, props.now] as [string, string]];
  return (
    <div className="tg-field">
      <span className="tg-name">{props.label}</span>
      <div className="tg-chips" role="radiogroup" aria-label={props.label}>
        {choices.map(([v, label]) => (
          <button key={v} type="button" role="radio" aria-checked={props.now === v} className={props.now === v ? "here" : ""} onClick={() => props.set(v)}>
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}

export function RunSettings(props: { definition: Definition; record: WorkflowRecord; onChange: (d: Definition) => void }) {
  const d = props.definition;
  const put = (name: keyof Definition, value: unknown) => {
    const next: Definition = { ...d };
    if (value === undefined || value === "" || value === false) delete next[name];
    else (next as Record<string, unknown>)[name] = value;
    props.onChange(next);
  };
  const keep: Keep = d.keep_runs ?? {};
  const putKeep = (name: keyof Keep, value: unknown) => {
    const next: Record<string, unknown> = { ...keep };
    if (value === undefined || value === "") delete next[name];
    else next[name] = value;
    put("keep_runs", Object.keys(next).length ? next : undefined);
  };
  const stepsOnly = (name: "successful" | "failed" | "by_hand", label: string) => (
    <label className="tg-check">
      <input type="checkbox" checked={keep[name] === "steps"} onChange={(e) => putKeep(name, e.target.checked ? "steps" : undefined)} /> {label}
    </label>
  );
  return (
    <>
      <div className="tg-section">
        <WorkflowPicker
          label="When a run fails, also send it to"
          value={d.on_failure ?? ""}
          except={props.record.id}
          only={(w) => w.trigger === "failed"}
          onChange={(v) => put("on_failure", v || undefined)}
        />
        <p className="tg-note">
          One workflow can look after the failures of many: give it the trigger When one fails, Those sent here, and choose it here. Its run gets this run&apos;s record, the
          step it failed at and why. The record goes to CatchErr as well.
        </p>
      </div>
      <div className="tg-section">
        <Chips label="Keep its runs for" now={keep.for ?? ""} choices={KEEP_FOR} set={(v) => putKeep("for", v || undefined)} />
        <label className="tg-field">
          <span className="tg-name">
            Keep at most <span className="tg-optional">runs, the newest</span>
          </span>
          <input
            className="code"
            inputMode="numeric"
            placeholder="no limit"
            value={keep.most ?? ""}
            onChange={(e) => putKeep("most", /^\d+$/.test(e.target.value) ? Number(e.target.value) : undefined)}
          />
        </label>
        <div className="tg-field">
          <span className="tg-name">Keep only the steps of</span>
          <div className="tg-checks">
            {stepsOnly("successful", "successful runs")}
            {stepsOnly("failed", "failed runs")}
            {stepsOnly("by_hand", "runs started by hand")}
          </div>
        </div>
        <label className="tg-check">
          <input type="checkbox" checked={d.hide_values === true} onChange={(e) => put("hide_values", e.target.checked)} /> Hide its runs&apos; values
        </label>
        <p className="tg-note">
          Only the steps: each step&apos;s name, how it ended and how long it took - no values are kept. Hidden: the values are kept for the answers the workflow gives, but nobody sees
          them in the studio or through its API. Data a Save with the run step saves is shown either way.
        </p>
      </div>
      <div className="tg-section">
        <Chips label="Each run saves a person" now={d.time_saved === undefined ? "" : String(d.time_saved)} choices={SAVED} set={(v) => put("time_saved", v || undefined)} />
        <p className="tg-note">The time a person would spend doing by hand what one run does. The dashboard adds it up for the runs that end well.</p>
      </div>
    </>
  );
}
