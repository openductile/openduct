// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's tools in the builder: an agent elsewhere, reached over A2A, and a tool handed the conversation - written
// as the engine reads them.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(cleanup);

const card = (tools: unknown[]) => {
  const changed = vi.fn();
  const step: Step = { name: "desk", agent: { credential: "model", input: "{{ value.text }}", tools } };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const toolsOf = (changed: ReturnType<typeof vi.fn>) => ((changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>).tools as Record<string, unknown>[];

describe("an agent elsewhere, over A2A", () => {
  it("is added with its address, has no arguments of its own to write, and may be handed the conversation", () => {
    const added = card([]);
    fireEvent.change(screen.getByLabelText("Add a tool"), { target: { value: "a2a_agent" } });
    expect(toolsOf(added)[0]).toEqual({ name: "tool_1", description: "", a2a_agent: { url: "" } });
    cleanup();
    const changed = card([{ name: "billing", description: "Answers billing questions.", a2a_agent: { url: "" } }]);
    expect(screen.queryByText("Arguments the model fills")?.closest("details")?.hidden).toBe(true);
    fireEvent.change(screen.getByPlaceholderText(/agent-card.json/), { target: { value: "https://agents.example.com/a2a" } });
    expect(toolsOf(changed)[0]!.a2a_agent).toEqual({ url: "https://agents.example.com/a2a" });
    fireEvent.click(screen.getByLabelText(/Hand the conversation over/));
    expect(toolsOf(changed)[0]!.handoff).toBe(true);
  });

  it("is not offered a handoff for a tool that is not an agent", () => {
    card([{ name: "lookup", description: "Looks an order up.", http: { url: "https://shop.example.com" } }]);
    expect(screen.queryByLabelText(/Hand the conversation over/)).toBeNull();
  });
});

describe("a chat served to other agents over A2A", () => {
  it("is ticked on as a2a: true, its description written, and off again", async () => {
    const { ChatTrigger } = await import("./ChatTrigger");
    const record = { id: "w1", name: "Desk", active: false, version: 1, definition: { name: "Desk" }, created: 0, updated: 0 };
    const changed = vi.fn();
    render(<ChatTrigger definition={{ name: "Desk" }} record={record} settings={{}} onChange={changed} />);
    fireEvent.click(screen.getByLabelText(/Other agents may talk to it/));
    expect(changed.mock.calls.at(-1)![0]).toEqual({ a2a: true });
    cleanup();
    const again = vi.fn();
    render(<ChatTrigger definition={{ name: "Desk" }} record={record} settings={{ a2a: true }} onChange={again} />);
    expect(screen.getByText(/agent-card.json/)).toBeTruthy();
    fireEvent.change(screen.getByPlaceholderText("the workflow's description"), { target: { value: "Answers about orders." } });
    expect(again.mock.calls.at(-1)![0]).toEqual({ a2a: { description: "Answers about orders." } });
    fireEvent.click(screen.getByLabelText(/Other agents may talk to it/));
    expect(again.mock.calls.at(-1)![0]).toEqual({});
  });
});
