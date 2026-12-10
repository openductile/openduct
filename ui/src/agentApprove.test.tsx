// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's tools that ask a person first (`approve`), and a tool's tries (`retry`), in the builder: written as the
// engine reads them, and kept in step when a tool is renamed or removed.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

type Agent = { tools: Record<string, unknown>[]; approve?: unknown };

const refund = { name: "refund", description: "Refunds an order.", http: { url: "https://shop.example.com/refunds" } };
const status = { name: "status", description: "An order's status.", http: { url: "https://shop.example.com/status" } };
const restart = { name: "restart", description: "Restarts a service.", ssh: { credential: "web-1", command: "systemctl" } };

const card = (approve?: unknown, tools: unknown[] = [refund, status]) => {
  const changed = vi.fn();
  const step: Step = {
    name: "helper",
    agent: { credential: "model", input: "{{ value.text }}", tools, ...(approve ? { approve } : {}) },
  };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const first = (label: string) => screen.getAllByLabelText(label)[0]!;

const agentOf = (changed: ReturnType<typeof vi.fn>) => (changed.mock.calls.at(-1)![0] as Step).agent as Agent;

describe("tools that ask a person first", () => {
  it("names a tool in approve when ticked, and leaves approve out when none is", () => {
    let changed = card();
    fireEvent.click(first("asks a person first"));
    expect(agentOf(changed).approve).toEqual(["refund"]);
    cleanup();
    changed = card(["refund"]);
    expect((first("asks a person first") as HTMLInputElement).checked).toBe(true);
    fireEvent.click(first("asks a person first"));
    expect(agentOf(changed).approve).toBeUndefined();
  });

  it("keeps how long an approval waits and its page's words, and sets the wait", () => {
    let changed = card({ tools: ["refund"], timeout: "3d", title: "Refund?" });
    expect((first("asks a person first") as HTMLInputElement).checked).toBe(true);
    fireEvent.click(screen.getAllByLabelText("asks a person first")[1]!);
    expect(agentOf(changed).approve).toEqual({ tools: ["refund", "status"], timeout: "3d", title: "Refund?" });
    cleanup();
    changed = card(["refund"]);
    fireEvent.change(first("An approval waits up to"), { target: { value: "2d" } });
    expect(agentOf(changed).approve).toEqual({ tools: ["refund"], timeout: "2d" });
    cleanup();
    changed = card({ tools: ["refund"], timeout: "2d" });
    fireEvent.change(first("An approval waits up to"), { target: { value: "" } });
    expect(agentOf(changed).approve).toEqual(["refund"]);
    cleanup();
    card();
    expect(screen.queryByLabelText("An approval waits up to")).toBeNull();
  });

  it("follows a renamed tool, and lets a removed one go", () => {
    let changed = card(["refund"]);
    fireEvent.change(first("Tool name"), { target: { value: "give_back" } });
    expect(agentOf(changed).approve).toEqual(["give_back"]);
    cleanup();
    changed = card(["refund"]);
    fireEvent.click(first("Remove the tool"));
    expect(agentOf(changed).approve).toBeUndefined();
  });

  it("offers no tick for a server's commands, which a person approves already", () => {
    card(undefined, [restart]);
    expect(screen.queryByLabelText("asks a person first")).toBeNull();
  });

  it("writes a tool's tries as retry", () => {
    const changed = card();
    fireEvent.change(first("Tries"), { target: { value: "3" } });
    expect(agentOf(changed).tools[0]!.retry).toEqual({ attempts: 3 });
  });
});
