// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A run whose agent called tools, made into a new workflow from its own page, against a stand-in API: offered only
// for a run that ended well with an agent that called tools; the person told what became of each call, and given
// the workflow to open - switched off - and asked which agent when more than one called tools.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Run } from "./api";
import { RunView } from "./Editor";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const agent = (name: string, calls: unknown[]) => ({ name, kind: "agent", attempts: 1, ms: 9, result: { text: "Done.", calls }, error: null });
const RUN = {
  run: "0-9",
  status: "done",
  error: null,
  ms: 30,
  steps: [agent("helper", [{ turn: 1, tool: "order_status", arguments: { id: "A-1" } }])],
} as unknown as Run;
const MAKE = "Make a workflow from this run";

describe("a run of an agent", () => {
  it("is made into a workflow, switched off, the person told what became of each call", async () => {
    const sent: string[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      sent.push(`${init.method} ${path} ${String(init.body)}`);
      const body = {
        workflow: { id: "w-2", name: "Shop helper - one run, fixed", active: false },
        calls: 1,
        left_out: ["cancel, turn 2: it failed (no such order)"],
        from_trigger: ["order_status.id is the trigger's value.order"],
        masked: { email: 1 },
      };
      return new Response(JSON.stringify(body), { status: 201 });
    });
    render(<RunView run={RUN} workflow="shop" />);
    fireEvent.click(screen.getByRole("button", { name: MAKE }));
    expect(
      await screen.findByText(
        "Made the workflow Shop helper - one run, fixed, switched off: 1 call as steps. Read from the trigger: order_status.id is the trigger's value.order. Left out: cancel, turn 2: it failed (no such order). Masked, to be put in by hand: 1 email. Check each step before you switch it on.",
      ),
    ).toBeTruthy();
    expect(screen.getByRole("link", { name: "Open Shop helper - one run, fixed" }).getAttribute("href")).toBe("/workflows/w-2");
    expect(sent).toEqual(['POST /api/workflows/shop/draft {"run":"0-9"}']);
  });

  it("asks which agent when more than one called tools, and says a refusal as the studio says it", async () => {
    const sent: string[] = [];
    vi.stubGlobal("fetch", async (_path: string, init: RequestInit = {}) => {
      sent.push(String(init.body));
      return new Response(JSON.stringify({ error: "the tool lookup is a agent step, which asks a model" }), { status: 422 });
    });
    vi.stubGlobal("prompt", () => "second");
    const two = { ...RUN, steps: [...RUN.steps, agent("second", [{ turn: 1, tool: "lookup", arguments: {} }])] } as Run;
    render(<RunView run={two} workflow="shop" />);
    fireEvent.click(screen.getByRole("button", { name: MAKE }));
    expect(await screen.findByText(/which asks a model/)).toBeTruthy();
    expect(sent).toEqual(['{"run":"0-9","step":"second"}']);
  });

  it("is not offered for a run that failed, or one whose agent called no tool", () => {
    const failed = { ...RUN, status: "failed", error: "no" } as Run;
    const quiet = { ...RUN, steps: [agent("helper", [])] } as unknown as Run;
    for (const run of [failed, quiet]) {
      render(<RunView run={run} workflow="shop" />);
      expect(screen.queryByRole("button", { name: MAKE })).toBeNull();
      cleanup();
    }
  });
});
