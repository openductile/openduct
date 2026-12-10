// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's window after a preview: its Input shows how the trigger really started the run, not an example of it; a
// field picked with no box to put it in is copied as a formula in braces; and an agent's remembered turn of tool
// calls shows the calls, not an empty line.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { InputPane } from "./flow/Input";
import { AiResult } from "./Editor";
import type { Definition, Run, Step, StepRun } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const step = { name: "answer", set: { text: "{{ value.message }}" } } as unknown as Step;
const definition = { format: 2, name: "Chat", trigger: { chat: {} }, steps: [step] } as unknown as Definition;
const record = { message: "Where is A-1042?", session: "s-real-1" };

function pane(run: Run | null) {
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ values: {}, change: true })));
  render(<InputPane definition={definition} at={{ list: [], index: 0 }} step={step} input={record} run={run} box={{ current: null }} />);
  return screen.getByRole("region", { name: "Input" });
}

describe("a step's input", () => {
  it("shows the trigger as the last preview really gave it", () => {
    const run = { status: "done", error: null, ms: 3, steps: [], trigger: { trigger: "chat", session: "s-real-1", at: "2026-12-10T20:17:34Z" } } as unknown as Run;
    const input = pane(run);
    expect(within(input).getByText('"2026-12-10T20:17:34Z"')).toBeTruthy();
    expect(within(input).getByText("What it really gave.")).toBeTruthy();
    expect(within(input).queryByText("As a real run gives it.")).toBeNull();
  });

  it("shows what a real run's trigger gives before the first preview", () => {
    const input = pane(null);
    expect(within(input).getByText("As a real run gives it.")).toBeTruthy();
    expect(within(input).getByText('"chat"')).toBeTruthy();
  });

  it("copies a field picked with no box to put it in as a formula in braces", () => {
    const input = pane(null);
    fireEvent.click(within(input).getByText("message"));
    expect(within(input).getByText("Copied {{ value.message }}: click in a box first to put it there.")).toBeTruthy();
  });
});

describe("an agent's transcript", () => {
  it("shows a remembered turn of tool calls as its calls, marked remembered", () => {
    const agent = {
      name: "assistant",
      kind: "agent",
      attempts: 1,
      ms: 578,
      error: null,
      result: {
        transcript: [
          { role: "user", content: "Where is A-1042?", remembered: true },
          { role: "assistant", content: null, remembered: true, tool_calls: [{ id: "c1", type: "function", function: { name: "order_status", arguments: '{"id":"A-1042"}' } }] },
          { role: "assistant", content: "It was sent on 2026-12-08." },
        ],
      },
    } as unknown as StepRun;
    const { container } = render(<AiResult step={agent} />);
    expect(screen.getByText('order_status({"id":"A-1042"})')).toBeTruthy();
    expect(container.querySelectorAll(".said.remembered")).toHaveLength(2);
    expect(screen.getAllByText("remembered")).toHaveLength(2);
    expect([...container.querySelectorAll(".said .what")].every((w) => w.textContent !== "")).toBe(true);
  });
});
