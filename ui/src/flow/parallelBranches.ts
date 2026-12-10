// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The branches of a "parallel" step, which go at the same time: each a name and its steps, in the order written
// (case0, case1, ...).

import type { Step } from "../api";
import type { Part } from "./paths";

type Parallel = { branches?: Record<string, Step[] | undefined> } & Record<string, unknown>;

function parallelOf(step: Step): Parallel | null {
  return step.parallel && typeof step.parallel === "object" ? (step.parallel as Parallel) : null;
}

const caseOf = (part: Part): number | null => (part.startsWith("case") ? Number(part.slice(4)) : null);

/** Its branches, left to right; none for a step that is not a parallel step. */
export function parallelBranches(step: Step): { part: Part; label: string; steps: Step[] }[] {
  const p = parallelOf(step);
  if (!p) return [];
  return Object.entries(p.branches ?? {}).map(([name, steps], i) => ({ part: `case${i}` as Part, label: name, steps: steps ?? [] }));
}

/** The steps of one of its branches; null for a step that is not a parallel step. */
export function parallelBranchOf(step: Step, part: Part): Step[] | null {
  if (!parallelOf(step)) return null;
  const n = caseOf(part);
  return parallelBranches(step)[n ?? -1]?.steps ?? [];
}

/** The step with one of its branches' steps changed; null for a step that is not a parallel step. */
export function parallelWithBranch(step: Step, part: Part, steps: Step[]): Step | null {
  const p = parallelOf(step);
  if (!p) return null;
  const n = caseOf(part);
  const branches = Object.fromEntries(Object.entries(p.branches ?? {}).map(([name, was], i) => [name, i === n ? steps : (was ?? [])]));
  return { ...step, parallel: { ...p, branches } };
}

/** A parallel step's settings (`body`), its branches as `change` makes the list of them (each a name and its steps,
 * in order): renamed, added, taken away. */
export function withBranches(body: unknown, change: (branches: [string, Step[]][]) => [string, Step[]][]): Parallel {
  const p = (body && typeof body === "object" ? body : {}) as Parallel;
  const now = Object.entries(p.branches ?? {}).map(([name, steps]): [string, Step[]] => [name, steps ?? []]);
  return { ...p, branches: Object.fromEntries(change(now)) };
}
