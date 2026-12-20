// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What starts a workflow, one or several: its one `trigger:`, or its `triggers:` - each with its own name (what a run's
// trigger.name says), its kind and settings, and the sample a test of it runs on. A second trigger added turns the one
// into a list, the first named after its kind; the last but one taken away turns the list back into `trigger:`.

import type { Definition, WorkflowRecord } from "./api";

/** The most triggers one workflow has, as the studio checks it. */
export const MAX_TRIGGERS = 10;

/** One of a workflow's triggers: its name (none for the one `trigger:`), the trigger as written, and its own sample. */
export type NamedTrigger = { name?: string; trigger: unknown; sample?: unknown };

/** Whether the workflow names several triggers (`triggers:`). */
export function isSeveral(d: Definition): boolean {
  return Array.isArray(d.triggers);
}

/** The trigger as written without its name and sample: `{webhook: {...}}`. */
function bare(entry: Record<string, unknown>): Record<string, unknown> {
  const { name: _, sample: __, ...rest } = entry;
  return rest;
}

/** A workflow's triggers, in order: its one, or each of its several. */
export function triggersOf(d: Definition): NamedTrigger[] {
  if (!Array.isArray(d.triggers)) return [{ trigger: d.trigger }];
  return d.triggers.map((t) => {
    const entry = t && typeof t === "object" ? (t as Record<string, unknown>) : {};
    return {
      name: typeof entry.name === "string" ? entry.name : undefined,
      trigger: bare(entry),
      ...("sample" in entry ? { sample: entry.sample } : {}),
    };
  });
}

/** A trigger's kind as written: `webhook`, `schedule`, an app's name ... */
export function kindOfTrigger(trigger: unknown): string {
  if (typeof trigger === "string") return trigger;
  if (trigger && typeof trigger === "object") return Object.keys(trigger)[0] ?? "manual";
  return "manual";
}

/** An entry of `triggers:`, as written: its name first, then its kind, then its sample. */
function entryOf(t: NamedTrigger): Record<string, unknown> {
  const trigger = typeof t.trigger === "string" ? { [t.trigger]: {} } : ((t.trigger ?? { manual: {} }) as Record<string, unknown>);
  return { name: t.name ?? "", ...trigger, ...(t.sample !== undefined ? { sample: t.sample } : {}) };
}

/** The definition with `list` as its triggers, as `triggers:` - or, with `one`, the one left as `trigger:`. */
function written(d: Definition, list: NamedTrigger[], one = false): Definition {
  const next: Definition = { ...d };
  delete next.trigger;
  delete next.triggers;
  if (one && list.length === 1 && list[0]) {
    const only = list[0];
    next.trigger = only.trigger;
    // Its own sample becomes the workflow's: what a test runs on.
    if (only.sample !== undefined) next.sample = only.sample;
    return next;
  }
  next.triggers = list.map(entryOf);
  return next;
}

/** The definition with the trigger at `index` changed to `trigger` (its name and sample kept). */
export function withTrigger(d: Definition, index: number, trigger: unknown): Definition {
  if (!isSeveral(d)) return { ...d, trigger };
  const list = triggersOf(d).map((t, i) => (i === index ? { ...t, trigger } : t));
  return written(d, list);
}

/** The definition with the trigger at `index` called `name`. */
export function withTriggerName(d: Definition, index: number, name: string): Definition {
  if (!isSeveral(d)) return d;
  return written(
    d,
    triggersOf(d).map((t, i) => (i === index ? { ...t, name } : t)),
  );
}

/** A name for a trigger of `kind` that none of `taken` has: the kind's own (`webhook`), then `webhook_2` ... */
export function freeName(kind: string, taken: (string | undefined)[]): string {
  const stem = (kind.replace(/[^A-Za-z0-9_-]/g, "_").replace(/^[^A-Za-z]+/, "") || "trigger").slice(0, 30);
  if (!taken.includes(stem)) return stem;
  for (let n = 2; ; n++) if (!taken.includes(`${stem}_${n}`)) return `${stem}_${n}`;
}

/** The definition with one more trigger (`trigger`, a webhook unless it says), and where it is in the list. */
export function addTrigger(d: Definition, trigger: unknown = { webhook: {} }): { definition: Definition; index: number } {
  const list = triggersOf(d);
  // The one there was gets a name: its kind's.
  if (!isSeveral(d) && list[0]) {
    list[0] = { ...list[0], name: freeName(kindOfTrigger(list[0].trigger), []) };
    // The workflow's sample stays the workflow's: what a test of a trigger with none of its own runs on.
  }
  const name = freeName(kindOfTrigger(trigger), list.map((t) => t.name));
  list.push({ name, trigger });
  return { definition: written(d, list), index: list.length - 1 };
}

/** The definition without the trigger at `index`; the last one left is the workflow's one `trigger:` again. */
export function removeTrigger(d: Definition, index: number): Definition {
  if (!isSeveral(d)) return d;
  const list = triggersOf(d).filter((_, i) => i !== index);
  if (list.length === 0) return written(d, [{ trigger: { manual: {} } }], true);
  return written(d, list, list.length === 1);
}

/** What is wrong with a trigger's name, as the studio says it; "" when nothing is. */
export function nameProblem(name: string, others: (string | undefined)[]): string {
  if (!name.trim()) return "Give it a name: what trigger.name says in its runs.";
  if (!/^[A-Za-z][A-Za-z0-9_-]{0,39}$/.test(name)) return "Letters, digits, _ and -, starting with a letter, at most 40.";
  if (others.includes(name)) return "Another trigger has this name: give each its own.";
  return "";
}

/** The record as one of several triggers sees it: its own address in place of the workflow's (`hook`, `form`, `chat`). */
export function recordFor(record: WorkflowRecord, name: string | undefined): WorkflowRecord {
  if (name === undefined || !record.triggers) return record;
  const own = record.triggers.find((t) => t.name === name);
  return { ...record, hook: own?.hook ?? null, form: own?.form ?? null, chat: own?.chat ?? null };
}

/**
 * How a run started, as its history shows it: its trigger's kind, and its name - which of several (`webhook · shop`),
 * or for another workflow's failure, that workflow's.
 */
export function startedBy(details: unknown): string {
  const d = details && typeof details === "object" ? (details as Record<string, unknown>) : {};
  const kind = typeof d.trigger === "string" ? d.trigger : "";
  const name = typeof d.name === "string" ? d.name : "";
  return name ? `${kind} · ${name}` : kind;
}
