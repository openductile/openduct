// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's think tool and MCP servers' tools in the builder: written as the engine reads them, beside the step
// tools, which keep their own cards.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";
import { isKit } from "./StepsAgentKits";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const helper = (tools: unknown[], allow?: string[]): Step => ({
  name: "helper",
  agent: { credential: "model", input: "{{ value.text }}", tools, ...(allow ? { allow } : {}) },
});

const card = (step: Step) => {
  const changed = vi.fn();
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const agentOf = (changed: ReturnType<typeof vi.fn>) => (changed.mock.calls.at(-1)![0] as Step).agent as { tools: unknown[]; allow?: string[] };

const lookup = { name: "order_status", description: "An order's status.", http: { url: "https://shop.example.com/o" } };

describe("an agent's think tool and MCP servers", () => {
  it("tells them from step tools", () => {
    expect(isKit("think")).toBe(true);
    expect(isKit({ think: true, name: "plan" })).toBe(true);
    expect(isKit({ mcp_server: { url: "u" } })).toBe(true);
    expect(isKit(lookup)).toBe(false);
  });

  it("adds a place to think and a server, after the step tools", () => {
    let changed = card(helper([lookup]));
    fireEvent.click(screen.getByLabelText(/A place to think/));
    expect(agentOf(changed).tools).toEqual([lookup, "think"]);
    cleanup();
    changed = card(helper([lookup, "think"]));
    fireEvent.click(screen.getByText("+ An MCP server's tools"));
    expect(agentOf(changed).tools).toEqual([lookup, "think", { mcp_server: { url: "" } }]);
  });

  it("keeps the device tools, with their credential, devices and functions, and the names approve gives them", () => {
    expect(isKit({ device_connect: { credential: "lab-nats" } })).toBe(true);
    const devices = { device_connect: { credential: "lab-nats", limits: { rate: "2/s" } } };
    const step = helper([lookup, devices]);
    (step.agent as Record<string, unknown>).approve = ["call_device"];
    const changed = card(step);
    fireEvent.change(screen.getByPlaceholderText("move_to, home"), { target: { value: "move_to, home" } });
    expect(agentOf(changed).tools[1]).toEqual({ device_connect: { credential: "lab-nats", limits: { rate: "2/s" }, functions: ["move_to", "home"] } });
    expect((agentOf(changed) as { approve?: string[] }).approve).toEqual(["call_device"]);
    fireEvent.click(screen.getByLabelText(/A place to think/));
    expect(agentOf(changed).tools).toEqual([lookup, "think", devices]);
    expect(screen.queryByText("+ Devices on Device Connect")).toBeNull();
  });

  it("leaves a server's tools out by name, and keeps the names allow gives them", () => {
    const changed = card(helper([lookup, { mcp_server: { url: "https://tools.example.com/mcp" } }], ["order_status", "files_read"]));
    fireEvent.change(screen.getByPlaceholderText("the server's names, with commas"), { target: { value: "delete_all, wipe" } });
    const agent = agentOf(changed);
    expect(agent.tools[1]).toEqual({ mcp_server: { url: "https://tools.example.com/mcp", exclude: ["delete_all", "wipe"] } });
    expect(agent.allow).toEqual(["order_status", "files_read"]);
    expect(screen.getAllByLabelText("Tool name")).toHaveLength(1);
  });
});
