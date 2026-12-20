// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow laid out as a diagram, top to bottom: what starts it - its triggers side by side, when it has several,
// joined before its first step - then its steps in order. An "if" step's two
// branches, and a "switch" step's cases and default, stand side by side and join again; a "for_each" step's own
// steps sit in a box under it. Every arrow knows where a step added on it goes.

import type { Definition, Step } from "../api";
import { kindOf } from "../Steps";
import type { ListPath, Part as Which, StepPath } from "./paths";
import { keyOf } from "./paths";
import { ROUTING, aiBranches } from "./aiBranches"; // more AI steps
import { parallelBranches } from "./parallelBranches"; // steps that go at the same time
import { triggersOf } from "../triggers"; // several triggers

/** The kinds of step whose branches stand side by side and join again. */
const SPLITS = ["if", "switch", "parallel", ...ROUTING];

export const NODE_W = 196;
export const NODE_H = 46;
/** An empty branch's place: only as wide as "+ add a step", so a step with many empty branches stays compact. */
export const EMPTY_W = 112;
const SMALL = 16;
/** The room between one row and the next: enough for a branch's name and its + to sit clear of the lines. */
const GAP_Y = 44;
/** More room under a step that branches: each branch's name and its + stand on its own line, over its first step. */
const NAMED = 24;
const GAP_X = 28;
const PAD = 16;
/** Room at a loop box's top for its first line's name ("each", "try") and +, inside the box: below the box's own name in its corner. */
const LOOP_NAMED = 44;
/** How far right of its box a loop's way back runs: its name ("next item") centred on it clears the box's edge. */
const AROUND = 44;
/** Half a way back's name, and a little air: a loop's column keeps room for both, so a branch beside it stays clear. */
const BACK_NAME = 40;

export type NodeKind = "trigger" | "step" | "join" | "empty" | "end" | "loop-box";

export type LaidNode = {
  id: string;
  kind: NodeKind;
  x: number;
  y: number;
  width: number;
  height: number;
  /** The step's place, for a step (and the list an empty branch belongs to). */
  at?: StepPath;
  step?: Step;
  /** For an empty branch: which one; for a loop's box, what kind of loop; for one of several triggers, its name. */
  label?: string;
  /** For a trigger: where it is among the workflow's triggers. */
  index?: number;
};

export type LaidEdge = {
  id: string;
  source: string;
  target: string;
  /** Where a step added on this arrow goes; none for the loop's way back. */
  insert?: StepPath;
  label?: string;
  back?: boolean;
  /** A loop's way back: how far right of the loop's column it runs, past the right of its box. */
  around?: number;
};

export type Laid = { nodes: LaidNode[]; edges: LaidEdge[]; width: number; height: number };

type Part = { width: number; height: number };

type Branch = { part: Which; label: string; steps: Step[] };

/** The branches a step splits into, left to right: an if's then and else; a switch's cases, then its default. */
export function branchesOf(step: Step): Branch[] {
  const kind = kindOf(step);
  if (kind === "if") {
    const b = (step.if ?? {}) as { then?: Step[]; else?: Step[] };
    return [
      { part: "then", label: "then", steps: b.then ?? [] },
      { part: "else", label: "else", steps: b.else ?? [] },
    ];
  }
  if (kind === "switch") {
    const s = (step.switch ?? {}) as { cases?: { label?: string; steps?: Step[] }[]; default?: Step[] };
    return [
      ...(s.cases ?? []).map((c, i) => ({ part: `case${i}` as Which, label: c.label || `case ${i + 1}`, steps: c.steps ?? [] })),
      { part: "default", label: "default", steps: s.default ?? [] },
    ];
  }
  if (ROUTING.includes(kind)) return aiBranches(step); // more AI steps
  if (kind === "parallel") return parallelBranches(step);
  return [];
}

/**
 * Steps that hold a list of steps run again and again in a box: a loop's, for each item; a repeat's, until good;
 * rounds of changes', until approved.
 */
const LOOPS = ["for_each", "repeat", "rounds"];

function loopOf(step: Step): Step[] {
  return ((step.for_each ?? step.repeat ?? step.rounds ?? {}) as { steps?: Step[] }).steps ?? [];
}

/** What a loop's box, a pass through it, and its way back are called. */
const LOOP_WORDS: Record<string, [string, string, string]> = {
  for_each: ["for each", "each", "next item"],
  repeat: ["repeat until good", "try", "until good"],
  rounds: ["rounds of changes", "round", "a change asked"],
};

function measureList(steps: Step[]): Part {
  if (steps.length === 0) return { width: EMPTY_W, height: SMALL };
  let width = NODE_W;
  let height = 0;
  steps.forEach((s, i) => {
    const p = measureStep(s);
    width = Math.max(width, p.width);
    height += p.height + (i > 0 ? GAP_Y : 0);
  });
  return { width, height };
}

function measureStep(step: Step): Part {
  const kind = kindOf(step);
  if (SPLITS.includes(kind)) {
    const parts = branchesOf(step).map((b) => measureList(b.steps));
    return {
      width: Math.max(NODE_W, parts.reduce((w, p) => w + p.width, 0) + GAP_X * (parts.length - 1)),
      height: NODE_H + GAP_Y + NAMED + Math.max(0, ...parts.map((p) => p.height)) + GAP_Y + SMALL,
    };
  }
  if (LOOPS.includes(kind)) {
    const inner = measureList(loopOf(step));
    return {
      // The box, and on both sides (the column stays centred) the way back and its name.
      width: Math.max(NODE_W, inner.width + PAD * 2) + 2 * (AROUND + BACK_NAME),
      height: NODE_H + GAP_Y / 2 + PAD + LOOP_NAMED + inner.height + GAP_Y + SMALL + PAD,
    };
  }
  return { width: NODE_W, height: NODE_H };
}

class Builder {
  nodes: LaidNode[] = [];
  edges: LaidEdge[] = [];

  node(n: LaidNode): string {
    this.nodes.push(n);
    return n.id;
  }

  edge(source: string, target: string, insert?: StepPath, label?: string, back?: boolean, around?: number) {
    this.edges.push({ id: `${source}->${target}${back ? "/back" : ""}`, source, target, insert, label, back, ...(around ? { around } : {}) });
  }

  /**
   * Lays `steps` (the list at `list`) out with its middle at `cx` from `y`, joined from `from` (the arrow into the
   * first step adds at the list's start). Gives back the node the next thing joins from.
   */
  list(steps: Step[], list: ListPath, cx: number, y: number, from: string, firstLabel?: string): string {
    if (steps.length === 0) {
      const id = this.node({
        id: `empty:${list.join("/")}`,
        kind: "empty",
        x: cx - EMPTY_W / 2,
        y,
        width: EMPTY_W,
        height: SMALL,
        at: { list, index: 0 },
        label: firstLabel,
      });
      this.edge(from, id, { list, index: 0 }, firstLabel);
      return id;
    }
    let previous = from;
    let top = y;
    steps.forEach((step, index) => {
      const at = { list, index };
      const part = measureStep(step);
      const last = this.step(step, at, cx, top, previous, index === 0 ? firstLabel : undefined);
      previous = last;
      top += part.height + GAP_Y;
    });
    return previous;
  }

  step(step: Step, at: StepPath, cx: number, y: number, from: string, label?: string): string {
    const kind = kindOf(step);
    const id = `step:${keyOf(at)}`;
    this.node({ id, kind: "step", x: cx - NODE_W / 2, y, width: NODE_W, height: NODE_H, at, step });
    this.edge(from, id, at, label);
    const base: ListPath = [...at.list, at.index];
    if (SPLITS.includes(kind)) {
      const branches = branchesOf(step);
      const parts = branches.map((b) => measureList(b.steps));
      const total = parts.reduce((w, p) => w + p.width, 0) + GAP_X * (branches.length - 1);
      const top = y + NODE_H + GAP_Y + NAMED;
      let left = cx - total / 2;
      const ends = branches.map((b, i) => {
        const width = parts[i]?.width ?? NODE_W;
        const end = this.list(b.steps, [...base, b.part], left + width / 2, top, id, b.label);
        left += width + GAP_X;
        return end;
      });
      const joinY = top + Math.max(0, ...parts.map((p) => p.height)) + GAP_Y;
      const join = this.node({ id: `join:${keyOf(at)}`, kind: "join", x: cx - SMALL / 2, y: joinY, width: SMALL, height: SMALL });
      branches.forEach((b, i) => this.edge(ends[i] ?? id, join, { list: [...base, b.part], index: b.steps.length }));
      return join;
    }
    if (LOOPS.includes(kind)) {
      const steps = loopOf(step);
      const inner = measureList(steps);
      const width = Math.max(NODE_W, inner.width + PAD * 2);
      const boxTop = y + NODE_H + GAP_Y / 2;
      const boxHeight = PAD + LOOP_NAMED + inner.height + GAP_Y + SMALL + PAD;
      const [box, pass, back] = LOOP_WORDS[kind] ?? ["for each", "each", "next item"];
      this.node({ id: `box:${keyOf(at)}`, kind: "loop-box", x: cx - width / 2, y: boxTop, width, height: boxHeight, label: box });
      const end = this.list(steps, [...base, "steps"], cx, boxTop + PAD + LOOP_NAMED, id, pass);
      const again = this.node({
        id: `join:${keyOf(at)}`,
        kind: "join",
        x: cx - SMALL / 2,
        y: boxTop + PAD + LOOP_NAMED + inner.height + GAP_Y,
        width: SMALL,
        height: SMALL,
      });
      this.edge(end, again, { list: [...base, "steps"], index: steps.length });
      this.edge(again, id, undefined, back, true, width / 2 + AROUND);
      return again;
    }
    return id;
  }
}

/**
 * Every step's place in the order a reader meets them on the canvas: top to bottom; a branch's steps after the step
 * that branches, its left branch first, then the next; a loop's own steps after the loop; then what comes after.
 */
export function readingOrder(steps: Step[], list: ListPath = []): StepPath[] {
  const out: StepPath[] = [];
  steps.forEach((step, index) => {
    out.push({ list, index });
    const base: ListPath = [...list, index];
    for (const b of branchesOf(step)) out.push(...readingOrder(b.steps, [...base, b.part]));
    if (LOOPS.includes(kindOf(step))) out.push(...readingOrder(loopOf(step), [...base, "steps"]));
  });
  return out;
}

/** The diagram of `definition`. */
export function layout(definition: Definition): Laid {
  const steps = definition.steps ?? [];
  const main = measureList(steps);
  const triggers = triggersOf(definition);
  // Several triggers stand side by side over the steps, each joined to them: a run starts from one.
  const row = triggers.length * NODE_W + (triggers.length - 1) * GAP_X;
  const width = Math.max(NODE_W, main.width, row);
  const cx = width / 2;
  const b = new Builder();
  let first = "trigger";
  let top = NODE_H + GAP_Y;
  if (triggers.length === 1) b.node({ id: "trigger", kind: "trigger", x: cx - NODE_W / 2, y: 0, width: NODE_W, height: NODE_H, index: 0 });
  else {
    first = "join:triggers";
    b.node({ id: first, kind: "join", x: cx - SMALL / 2, y: NODE_H + GAP_Y, width: SMALL, height: SMALL });
    triggers.forEach((t, index) => {
      const id = `trigger:${index}`;
      b.node({ id, kind: "trigger", x: cx - row / 2 + index * (NODE_W + GAP_X), y: 0, width: NODE_W, height: NODE_H, label: t.name, index });
      b.edge(id, first);
    });
    top += SMALL + GAP_Y;
  }
  let last = first;
  if (steps.length > 0) last = b.list(steps, [], cx, top, first);
  const endY = steps.length > 0 ? top + main.height + GAP_Y : top;
  b.node({ id: "end", kind: "end", x: cx - 36, y: endY, width: 72, height: 24 });
  b.edge(last, "end", { list: [], index: steps.length });
  return { nodes: b.nodes, edges: b.edges, width, height: endY + 24 };
}
