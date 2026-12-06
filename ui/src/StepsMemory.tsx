// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The memory step's form: an agent's conversation read, added to or cleared on purpose. It names an agent step of
// this workflow that has memory, and reaches that memory as the agent does.

import type { Step } from "./api";
import { Expr, Text } from "./Steps";

type Fields = Record<string, unknown>;

export const MEMORY_KIND = { kind: "memory", label: "Agent memory", hint: "Read, add to or clear an agent's conversation" };

export const MEMORY_ACTIONS = ["read", "add", "clear"] as const;

/** A new memory step: it reads the conversation of the agent named. */
export function freshMemory(name: string): Step {
  return { name, memory: { agent: "", read: true } };
}

/** What a memory step does: read, add or clear. */
export function memoryAction(f: Fields): (typeof MEMORY_ACTIONS)[number] {
  return MEMORY_ACTIONS.find((a) => a in f) ?? "read";
}

/** A line about a memory step on the canvas. */
export function memorySummary(f: Fields): string {
  const agent = String(f.agent ?? "") || "an agent";
  const action = memoryAction(f);
  const count = f[action];
  if (action === "add") return `add a turn to ${agent}'s memory`;
  const how = typeof count === "number" ? `the last ${count} turns of` : action === "read" ? "all of" : "";
  return `${action} ${how} ${agent}'s memory`.replace(/\s+/g, " ");
}

export function MemoryBody({ fields, setBody }: { fields: Fields; setBody: (v: unknown) => void }) {
  const action = memoryAction(fields);
  const keep = (next: Fields) => {
    const out: Fields = { agent: fields.agent ?? "" };
    if (fields.key) out.key = fields.key;
    setBody({ ...out, ...next });
  };
  const count = fields[action];
  const add = (fields.add ?? {}) as Fields;
  const setAdd = (name: string, value: string) => keep({ add: { ...add, [name]: value } });
  return (
    <>
      <div className="row">
        <Text label="Agent step" value={String(fields.agent ?? "")} onChange={(v) => setBody({ ...fields, agent: v })} placeholder="helper" />
        <Text
          label="Whose conversation (optional)"
          value={String(fields.key ?? "")}
          onChange={(v) => {
            const next: Fields = { ...fields, key: v };
            if (!v.trim()) delete next.key;
            setBody(next);
          }}
          placeholder="the agent's own key"
          wide
        />
      </div>
      <div className="row">
        <label className="narrow">
          It
          <select aria-label="What it does" value={action} onChange={(e) => keep({ [e.target.value]: e.target.value === "add" ? { message: "", answer: "" } : true })}>
            <option value="read">reads the conversation</option>
            <option value="add">adds a turn</option>
            <option value="clear">clears it</option>
          </select>
        </label>
        {action !== "add" && (
          <label className="narrow">
            Turns
            <input
              type="number"
              min={1}
              max={100}
              placeholder="all"
              value={typeof count === "number" ? String(count) : ""}
              onChange={(e) => keep({ [action]: Number(e.target.value) >= 1 ? Math.min(100, Number(e.target.value)) : true })}
            />
          </label>
        )}
      </div>
      {action === "add" && (
        <>
          <Expr label="The person's message" value={String(add.message ?? "")} onChange={(v) => setAdd("message", v)} />
          <Expr label="The answer" value={String(add.answer ?? "")} onChange={(v) => setAdd("answer", v)} />
        </>
      )}
      <p className="hint">
        {action === "read"
          ? "Gives turns ({message, answer, tools}), messages as an AI step takes them, and count."
          : action === "add"
            ? "Kept as the agent keeps its own turns: the last of its window."
            : "Gives removed and count. With no number, the whole conversation is forgotten."}
      </p>
    </>
  );
}
