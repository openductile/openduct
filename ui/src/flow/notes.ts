// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Notes and groups on the canvas, laid out beside the diagram: a note in a column to the right, level with the
// step it is about (or with what starts the workflow), never over a step; a group a frame around its steps. Both
// are kept with the workflow (`notes:`, `groups:`) and never read by a run.

import type { Definition } from "../api";
import type { Laid } from "./layout";

export const COLOURS = ["yellow", "blue", "green", "orange", "grey"] as const;
export type Colour = (typeof COLOURS)[number];
export type CanvasNote = { text: string; step?: string; colour?: Colour };
export type CanvasGroup = { name: string; steps: string[]; colour?: Colour };

export const NOTE_W = 200;
const NOTE_GAP = 40;
const FRAME_PAD = 12;
const FRAME_TOP = 22;

export type Placed =
  | { kind: "note"; index: number; note: CanvasNote; x: number; y: number; width: number; height: number }
  | { kind: "group"; index: number; group: CanvasGroup; x: number; y: number; width: number; height: number };

export function notesOf(d: Definition): CanvasNote[] {
  return Array.isArray(d.notes) ? d.notes : [];
}

export function groupsOf(d: Definition): CanvasGroup[] {
  return Array.isArray(d.groups) ? d.groups : [];
}

/** About how tall a note's text is, at the canvas's size. */
function noteHeight(text: string): number {
  const lines = text.split("\n").reduce((n, line) => n + Math.max(1, Math.ceil(line.length / 30)), 0);
  return Math.min(180, 30 + lines * 15);
}

/** Where each note and group goes on the laid-out diagram. */
export function placeNotes(laid: Laid, d: Definition): Placed[] {
  const out: Placed[] = [];
  const stepAt = (name: string | undefined) => laid.nodes.find((n) => n.kind === "step" && n.step?.name === name);
  const trigger = laid.nodes.find((n) => n.kind === "trigger");
  const x = laid.width + NOTE_GAP;
  let below = -Infinity;
  const notes = notesOf(d)
    .map((note, index) => ({ note, index, y: (note.step ? stepAt(note.step)?.y : undefined) ?? trigger?.y ?? 0 }))
    .sort((a, b) => a.y - b.y || a.index - b.index);
  for (const { note, index, y } of notes) {
    const top = Math.max(y, below + 10);
    const height = noteHeight(note.text);
    out.push({ kind: "note", index, note, x, y: top, width: NOTE_W, height });
    below = top + height;
  }
  groupsOf(d).forEach((group, index) => {
    const members = group.steps.map(stepAt).filter((n) => n !== undefined);
    if (members.length === 0) return;
    const left = Math.min(...members.map((n) => n.x)) - FRAME_PAD;
    const top = Math.min(...members.map((n) => n.y)) - FRAME_TOP;
    const right = Math.max(...members.map((n) => n.x + n.width)) + FRAME_PAD;
    const bottom = Math.max(...members.map((n) => n.y + n.height)) + FRAME_PAD;
    out.push({ kind: "group", index, group, x: left, y: top, width: right - left, height: bottom - top });
  });
  return out;
}

/** What is wrong with the notes and groups, as the studio would say it; "" when nothing is. */
export function notesProblem(d: Definition, stepNames: string[]): string {
  const notes = notesOf(d);
  const groups = groupsOf(d);
  if (notes.length > 100) return "at most 100 notes";
  if (groups.length > 50) return "at most 50 groups";
  for (const n of notes) {
    if (!n.text.trim()) return "a note needs some text";
    if (n.text.length > 2000) return "a note is at most 2,000 characters";
    if (n.step && !stepNames.includes(n.step)) return `a note is beside ${n.step}, which is not a step any more`;
  }
  const grouped = new Set<string>();
  const named = new Set<string>();
  for (const g of groups) {
    if (!g.name.trim() || g.name.length > 80) return "a group needs a name of 1 to 80 characters";
    if (named.has(g.name.trim().toLowerCase())) return `two groups are called ${g.name}`;
    named.add(g.name.trim().toLowerCase());
    if (g.steps.length === 0) return `${g.name}: choose at least one step`;
    for (const s of g.steps) {
      if (!stepNames.includes(s)) return `${g.name}: ${s} is not a step any more`;
      if (grouped.has(s)) return `${s} is in two groups`;
      grouped.add(s);
    }
  }
  return "";
}
