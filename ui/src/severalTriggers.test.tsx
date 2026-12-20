// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Several triggers on one workflow, in the studio: written as `triggers:` and back to `trigger:`, each with its name and
// own sample; side by side on the canvas, joined before the first step; each changed in the trigger's window at its
// own address; its fields offered where a step picks them; and which one started a run, said in its history.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Definition, WorkflowRecord } from "./api";
import { TriggerSettings } from "./Trigger";
import { layout, NODE_W } from "./flow/layout";
import { InputPane } from "./flow/Input";
import { withOwnToken } from "./Workflows";
import { addTrigger, freeName, nameProblem, recordFor, removeTrigger, startedBy, triggersOf, withTrigger, withTriggerName } from "./triggers";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const intake: Definition = {
  name: "Intake",
  format: 2,
  triggers: [
    { name: "shop", webhook: { token: "t-1" }, sample: { order: "A-1" } },
    { name: "beat", schedule: { every: "1h" } },
    { name: "ask", form: { title: "Ask a question", fields: [{ name: "question" }] }, sample: { question: "Open on Sunday?" } },
  ],
  steps: [{ name: "said", set: { via: "{{ trigger.name }}" } }],
};

const record: WorkflowRecord = {
  id: "w1",
  name: "Intake",
  active: false,
  version: 1,
  definition: intake,
  created: 0,
  updated: 0,
  hook: null,
  form: null,
  triggers: [
    { name: "shop", kind: "webhook", hook: "/hooks/h1/shop" },
    { name: "beat", kind: "schedule" },
    { name: "ask", kind: "form", form: "/forms/h1/ask" },
  ],
};

describe("a workflow's triggers, as written", () => {
  it("are read with their names and own samples; the one trigger has none", () => {
    expect(triggersOf(intake).map((t) => [t.name, Object.keys(t.trigger as object)[0], t.sample])).toEqual([
      ["shop", "webhook", { order: "A-1" }],
      ["beat", "schedule", undefined],
      ["ask", "form", { question: "Open on Sunday?" }],
    ]);
    expect(triggersOf({ name: "x", trigger: { webhook: {} } })).toEqual([{ trigger: { webhook: {} } }]);
    expect(triggersOf({ name: "x" })).toEqual([{ trigger: undefined }]);
  });

  it("turn into a list when one is added - the first named after its kind - and back when one is left", () => {
    const one: Definition = { name: "x", trigger: { webhook: { token: "a" } }, sample: { id: 1 }, steps: [] };
    const { definition: two, index } = addTrigger(one, { schedule: { every: "1h" } });
    expect(index).toBe(1);
    expect(two.trigger).toBeUndefined();
    expect(two.triggers).toEqual([
      { name: "webhook", webhook: { token: "a" } },
      { name: "schedule", schedule: { every: "1h" } },
    ]);
    // The workflow's own sample stays: a trigger with none of its own is tested on it.
    expect(two.sample).toEqual({ id: 1 });
    // A second webhook is not called the same as the first.
    expect((addTrigger(two).definition.triggers?.[2] as { name: string }).name).toBe("webhook_2");
    const back = removeTrigger(two, 1);
    expect(back.triggers).toBeUndefined();
    expect(back.trigger).toEqual({ webhook: { token: "a" } });
    // The one left with a sample of its own: that sample is the workflow's.
    const left = removeTrigger(intake, 1);
    expect(left.triggers).toHaveLength(2);
    const last = removeTrigger(left, 0);
    expect(last.trigger).toEqual({ form: { title: "Ask a question", fields: [{ name: "question" }] } });
    expect(last.sample).toEqual({ question: "Open on Sunday?" });
  });

  it("keep each one's name and sample when one is changed or renamed", () => {
    const changed = withTrigger(intake, 1, { schedule: { every: "5m" } });
    expect(changed.triggers?.[1]).toEqual({ name: "beat", schedule: { every: "5m" } });
    expect(changed.triggers?.[0]).toEqual(intake.triggers?.[0]);
    const renamed = withTriggerName(intake, 0, "orders");
    expect(renamed.triggers?.[0]).toEqual({ name: "orders", webhook: { token: "t-1" }, sample: { order: "A-1" } });
    // The one trigger: changed in place, still `trigger:`.
    expect(withTrigger({ name: "x", trigger: "manual" }, 0, { webhook: {} })).toEqual({ name: "x", trigger: { webhook: {} } });
  });

  it("are named as the studio checks names", () => {
    expect(nameProblem("mail", ["form"])).toBe("");
    expect(nameProblem("", [])).toMatch(/Give it a name/);
    expect(nameProblem("2nd", [])).toMatch(/starting with a letter/);
    expect(nameProblem("form", ["form"])).toMatch(/Another trigger has this name/);
    expect(freeName("gmail", ["gmail", "gmail_2"])).toBe("gmail_3");
  });

  it("each get a webhook token of their own when made from a template", () => {
    vi.stubGlobal("crypto", { getRandomValues: (b: Uint8Array) => b.fill(7) });
    const made = withOwnToken({ name: "x", triggers: [{ name: "a", webhook: { token: "" } }, { name: "b", webhook: { token: "kept" } }] });
    const [a, b] = made.triggers as { name: string; webhook: { token: string } }[];
    expect(a?.name).toBe("a");
    expect(a?.webhook.token).not.toBe("");
    expect(b?.webhook.token).toBe("kept");
  });

  it("show which one started a run, and the record of each one's own address", () => {
    expect(startedBy({ trigger: "webhook", name: "shop" })).toBe("webhook · shop");
    expect(startedBy({ trigger: "schedule" })).toBe("schedule");
    expect(startedBy(null)).toBe("");
    expect(recordFor(record, "shop").hook).toBe("/hooks/h1/shop");
    expect(recordFor(record, "ask").form).toBe("/forms/h1/ask");
    expect(recordFor(record, "beat").hook).toBeNull();
    expect(recordFor(record, undefined)).toBe(record);
  });
});

describe("the canvas", () => {
  it("stands several triggers side by side above the steps, each joined to the first step", () => {
    const laid = layout(intake);
    const triggers = laid.nodes.filter((n) => n.kind === "trigger");
    expect(triggers.map((n) => [n.id, n.label, n.index])).toEqual([
      ["trigger:0", "shop", 0],
      ["trigger:1", "beat", 1],
      ["trigger:2", "ask", 2],
    ]);
    expect(new Set(triggers.map((n) => n.y)).size).toBe(1);
    expect(triggers[0]!.x + NODE_W).toBeLessThan(triggers[1]!.x);
    const step = laid.nodes.find((n) => n.id === "step:0")!;
    expect(step.y).toBeGreaterThan(triggers[0]!.y + triggers[0]!.height);
    expect(laid.edges.filter((e) => e.target === "join:triggers").map((e) => e.source)).toEqual(["trigger:0", "trigger:1", "trigger:2"]);
    expect(laid.edges.find((e) => e.source === "join:triggers")).toMatchObject({ target: "step:0", insert: { list: [], index: 0 } });
    expect(laid.width).toBeGreaterThanOrEqual(3 * NODE_W);
    // One trigger: as it always was.
    const one = layout({ name: "x", trigger: { webhook: {} }, steps: [] });
    expect(one.nodes.filter((n) => n.kind === "trigger").map((n) => n.id)).toEqual(["trigger"]);
  });
});

describe("the trigger's window", () => {
  it("picks one of several by name, at its own address, and changes only it", () => {
    let definition = intake;
    const picked: number[] = [];
    const shown = (index: number) => (
      <TriggerSettings definition={definition} record={record} index={index} onPick={(i) => picked.push(i)} onChange={(d) => (definition = d)} />
    );
    const { rerender } = render(shown(0));
    expect(screen.getAllByRole("tab").map((t) => t.textContent)).toEqual(["shop", "beat", "ask"]);
    expect(screen.getByText(`${location.origin}/hooks/h1/shop`)).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "ask" }));
    expect(picked).toEqual([2]);
    rerender(shown(2));
    expect(screen.getByRole("tab", { name: "ask" }).getAttribute("aria-selected")).toBe("true");
    fireEvent.change(screen.getByLabelText("The trigger's name"), { target: { value: "question" } });
    expect((definition.triggers?.[2] as { name: string }).name).toBe("question");
    expect(definition.triggers?.[0]).toEqual(intake.triggers?.[0]);
    rerender(shown(2));
    fireEvent.click(screen.getByRole("button", { name: "Remove this trigger" }));
    expect(definition.triggers).toHaveLength(2);
    expect(picked.at(-1)).toBe(1);
  });

  it("offers another trigger beside the one, which then gets its name", () => {
    let definition: Definition = { name: "x", trigger: { webhook: {} }, steps: [] };
    const picked: number[] = [];
    render(<TriggerSettings definition={definition} record={{ ...record, triggers: null }} onPick={(i) => picked.push(i)} onChange={(d) => (definition = d)} />);
    expect(screen.queryByRole("tab")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /Add another trigger/ }));
    expect(definition.triggers).toEqual([{ name: "webhook", webhook: {} }, { name: "webhook_2", webhook: {} }]);
    expect(picked).toEqual([1]);
  });
});

describe("a step's input", () => {
  it("offers trigger.name and each trigger's own sample fields", () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ values: {} }), { status: 200, headers: { "content-type": "application/json" } }));
    const step = intake.steps![0]!;
    render(<InputPane definition={intake} at={{ list: [], index: 0 }} step={step} input={undefined} run={null} box={{ current: null }} />);
    expect(screen.getByText(/trigger\.name/, { selector: "code" }).parentElement?.textContent).toContain("shop, beat, ask");
    expect(screen.getByText("As shop gives it (its sample):")).toBeTruthy();
    expect(screen.getByText("As ask gives it (its sample):")).toBeTruthy();
    expect(screen.getByTitle("Put value.order where you are writing")).toBeTruthy();
    expect(screen.getByTitle("Put value.question where you are writing")).toBeTruthy();
    // How a run started, as a real one gives it: with the first trigger's name.
    expect(screen.getByTitle("Put trigger.name where you are writing")).toBeTruthy();
  });
});
