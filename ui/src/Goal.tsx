// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow's goal: what each run should achieve, with a number. Shown with a run as one sentence ("412 of 415
// invoices paid in full (99.3%) - target at least 95%: met"), counted in the workflow's metrics, and set in the
// window of what starts the workflow.

import type { Definition, GoalMetrics, RunGoal, WorkflowRecord } from "./api";
import { WorkflowPicker } from "./StepsMore";

const WORDS: Record<RunGoal["status"], string> = { met: "goal met", missed: "goal missed", not_measured: "goal not measured" };

/** A run's goal in one line: whether it was met, and the sentence. */
export function GoalLine({ goal, short }: { goal?: RunGoal; short?: boolean }) {
  if (!goal) return null;
  return (
    <span className={`goal-line ${goal.status}`} title={goal.what}>
      <span className={`status goal-${goal.status}`}>{WORDS[goal.status] ?? goal.status}</span>
      {!short && <span className="goal-says"> {goal.says}</span>}
    </span>
  );
}

/** The workflow's goal across its measured runs: how many met it, and the latest sentence. */
export function GoalStat({ goal }: { goal?: GoalMetrics | null }) {
  if (!goal) return null;
  const held = goal.met + goal.missed;
  return (
    <div className="stat goal-stat" title={goal.what}>
      <strong>
        {goal.met} of {held}
      </strong>
      <span>
        runs met the goal ({goal.target}
        {goal.unit ? ` ${goal.unit}` : ""}){goal.not_measured ? `, ${goal.not_measured} not measured` : ""}
      </span>
      {goal.latest && <span className="muted">Latest: {goal.latest}</span>}
    </div>
  );
}

type Goal = NonNullable<Definition["goal"]>;

/** The goal's settings: what it is for, the formula that measures it, the total it is a share of, and the target. */
export function GoalSettings(props: { definition: Definition; record: WorkflowRecord; onChange: (d: Definition) => void }) {
  const goal: Partial<Goal> = props.definition.goal ?? {};
  const put = (name: keyof Goal, value: string) => {
    const next: Record<string, unknown> = { ...goal };
    if (value === "") delete next[name];
    else next[name] = value;
    const d: Definition = { ...props.definition };
    if (Object.keys(next).length) d.goal = next as Goal;
    else delete d.goal;
    props.onChange(d);
  };
  const field = (name: keyof Goal, label: string, placeholder: string, code = false) => (
    <label className="tg-field">
      <span className="tg-name">{label}</span>
      <input className={code ? "code" : ""} placeholder={placeholder} value={String(goal[name] ?? "")} onChange={(e) => put(name, e.target.value)} />
    </label>
  );
  return (
    <div className="tg-section">
      {field("what", "What each run should achieve", "Every invoice of the month is paid in full")}
      {field("measure", "Measured by", "{{ steps.tally.paid }}", true)}
      {field("of", "Out of (optional)", "{{ steps.tally.invoices }}", true)}
      {field("target", "Target", "at least 95%")}
      {field("unit", "What is counted (optional)", "invoices paid in full")}
      <WorkflowPicker
        label="When a run misses it, also send it to"
        value={goal.on_missed ?? ""}
        except={props.record.id}
        only={(w) => w.trigger === "failed"}
        onChange={(v) => put("on_missed", v)}
      />
      <p className="tg-note">
        A goal is a number each run is held to: a count, or a share of a total, worked out by a formula from the run&apos;s own steps - never a record&apos;s own value. Each run
        that ends well says whether it met the goal; one that missed is not failed and is not run again. Write the target as at least, at most or exactly, then a number;
        a % needs the total it is out of.
      </p>
    </div>
  );
}
