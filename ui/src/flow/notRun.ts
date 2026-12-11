// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Why a step did not run in the last test, from what the run's record says and nothing past it: the side of a branch
// it is in and the side the test went (with the value that decided it, when the condition reads one value the record
// holds), a loop that had no items, the step that failed or stopped the run, what the run waits for, or that it was
// on hold. Where the record says none of these, it says only that the step did not run.

import type { Run, Step, StepRun } from "../api";
import { kindOf } from "../Steps";
import { branchesOf } from "./layout";
import { listAt, type ListPath, type Part, type StepPath } from "./paths";

/** What to say, and the step it names that the window can go to. */
export type NotRun = { text: string; open?: { name: string; at: StepPath } };

const WAITS: Record<string, string> = { form: "a form to be filled in", approval: "an approval", webhook: "a call", time: "its time" };

/** Where the step called `name` is: the first of that name, inside branches and loops too. */
export function pathOf(steps: Step[], name: string, list: ListPath = []): StepPath | null {
  const here = listAt(steps, list);
  for (const [index, step] of here.entries()) {
    if (step.name === name) return { list, index };
    const parts: Part[] = [...branchesOf(step).map((b) => b.part), ...(kindOf(step) === "for_each" ? (["steps"] as Part[]) : [])];
    for (const part of parts) {
      const found = pathOf(steps, name, [...list, index, part]);
      if (found) return found;
    }
  }
  return null;
}

/**
 * The value a condition was decided by, as "name is value": only when it reads one value, a step's, that the record
 * holds once, and that value is one plain value - else nothing.
 */
function decidedBy(when: unknown, run: Run): string | null {
  if (typeof when !== "string") return null;
  const formula = when.trim().replace(/^\{\{([\s\S]*)\}\}$/, "$1");
  // Its own words in quotes are not read as names.
  const bare = formula.replace(/"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'/g, '""');
  if (/\{\{|\}\}/.test(bare) || /\b(value|item|message|vars|env|index)\b/.test(bare.replace(/\bsteps\.[\w.[\]]+/g, ""))) return null;
  const refs = [...new Set([...bare.matchAll(/\bsteps\.([A-Za-z_]\w*)((?:\.[A-Za-z_]\w*|\[\d+\])*)/g)].map((m) => m[0]))];
  if (refs.length !== 1) return null;
  const [, step, rest] = /^steps\.([A-Za-z_]\w*)(.*)$/.exec(refs[0]!)!;
  const records = run.steps.filter((s) => s.name === step);
  if (records.length !== 1) return null;
  const path = [...rest!.matchAll(/\.([A-Za-z_]\w*)|\[(\d+)\]/g)].map((m) => m[1] ?? Number(m[2]));
  let value: unknown = records[0]!.result;
  for (const key of path) {
    if (value === null || typeof value !== "object" || !(key in (value as object))) return null;
    value = (value as Record<string | number, unknown>)[key];
  }
  const shown = JSON.stringify(value);
  if (value !== null && !["boolean", "number", "string"].includes(typeof value)) return null;
  if (shown === undefined || shown.length > 40) return null;
  const name = [...path].reverse().find((k) => typeof k === "string") ?? step;
  return `${name} is ${shown}`;
}

/** Why the step at `at` has no part in `run`; `what` is what ran it ("test" or "preview"). */
export function whyNotRun(steps: Step[], at: StepPath | undefined, run: Run | null, what = "test"): NotRun {
  // Switched off, itself or a branch or loop it is in: it never runs, whatever the test.
  for (let i = at ? at.list.length : 0; at && i >= 0; i -= 2) {
    const step = i === at.list.length ? listAt(steps, at.list)[at.index] : listAt(steps, at.list.slice(0, i))[at.list[i] as number];
    if (step?.off !== true) continue;
    if (i === at.list.length) return { text: "Switched off: it does not run, and the steps after it go on without it. Switch it on to run it again." };
    return { text: `Not run: it is in ${step.name ?? "a step"}, which is switched off.`, open: step.name ? { name: step.name, at: { list: at.list.slice(0, i), index: at.list[i] as number } } : undefined };
  }
  if (!run) return { text: "Not tried yet - press Preview to run the workflow on what its trigger really gives and see what this step gives back; nothing is changed." };
  const of = (name: string | undefined): StepRun[] => (name === undefined ? [] : run.steps.filter((s) => s.name === name));
  const self = at ? listAt(steps, at.list)[at.index] : undefined;
  // Each branch or loop it is in, from the outermost: did the test go its way?
  for (let i = 0; at && i < at.list.length; i += 2) {
    const owner = listAt(steps, at.list.slice(0, i))[at.list[i] as number];
    const part = at.list[i + 1] as Part;
    if (!owner?.name) break;
    const records = of(owner.name);
    // Not reached itself: the run ended before it, said below.
    if (records.length === 0) break;
    const kind = kindOf(owner);
    if (kind === "for_each") {
      if (records.every((r) => Array.isArray(r.result) && r.result.length === 0)) {
        return { text: `Not run: it is in the loop ${owner.name}, which had no items in this ${what}.` };
      }
      continue;
    }
    const field = kind === "if" ? "branch" : kind === "switch" ? "case" : null;
    if (!field) continue; // an AI step's routes: its record does not say which it took
    const side = branchesOf(owner).find((b) => b.part === part)?.label;
    const went = records.map((r) => (r.result && typeof r.result === "object" ? (r.result as Record<string, unknown>)[field] : undefined));
    if (!side || went.some((w) => typeof w !== "string")) continue;
    if (went.includes(side)) continue;
    const taken = [...new Set(went)].join(" and ");
    const why = kind === "if" && records.length === 1 ? decidedBy((owner.if as { when?: unknown } | undefined)?.when, run) : null;
    return { text: `Not run: it is in the ${side} side of ${owner.name}, and this ${what} went ${taken}${why ? `, as ${why}` : ""}.` };
  }
  // It was on the run's way: what ended the run before it.
  const stepAt = typeof (run as { at?: unknown }).at === "string" ? ((run as { at?: unknown }).at as string) : undefined;
  const named = (name: string | undefined, text: string): NotRun => {
    const where = name && name !== self?.name ? pathOf(steps, name) : null;
    return where ? { text, open: { name: name!, at: where } } : { text };
  };
  if (run.status === "failed") {
    const failed = stepAt ?? [...run.steps].reverse().find((s) => s.error)?.name;
    if (failed && failed === self?.name) return { text: `Not run: it failed before it gave anything back${run.error ? `: ${run.error}` : "."}` };
    if (failed) return named(failed, `Not run: ${failed} failed, and that ended the run.`);
    return { text: `Not run: the run failed before it got here${run.error ? `: ${run.error}` : "."}` };
  }
  if (run.status === "skipped") {
    const stopped = stepAt ?? [...run.steps].reverse().find((s) => s.result === false)?.name;
    if (stopped) return named(stopped, `Not run: ${stopped} stopped the run - its condition was not true.`);
  }
  if (run.status === "waiting" && run.waiting) {
    const waits = WAITS[run.waiting.kind] ?? run.waiting.kind;
    return named(run.waiting.step, `Not run yet: the run is waiting at ${run.waiting.step} for ${waits}.`);
  }
  if (run.status === "held") return { text: `Not run: the run was on hold${run.note ? ` - ${run.note}` : "."}` };
  const stop = run.status === "done" ? [...run.steps].reverse().find((s) => s.kind === "stop" && !s.error) : undefined;
  if (stop) return named(stop.name, `Not run: ${stop.name}, a Stop step, ended the run before it.`);
  return { text: `This step did not run in the last ${what}.` };
}
