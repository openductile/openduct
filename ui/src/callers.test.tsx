// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// "Used by", against a stand-in API: the workflows that run this one, with what of their calls its contract would
// break - the saved contract, or the draft's (sent with POST) while there are changes not yet saved.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, within } from "@testing-library/react";
import { CallersPanel } from "./Callers";
import type { Definition } from "./api";

type Sent = { method: string; path: string; body: unknown };

function stand_in(routes: Record<string, unknown>): Sent[] {
  const sent: Sent[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const method = init.method ?? "GET";
    sent.push({ method, path, body: init.body ? JSON.parse(String(init.body)) : undefined });
    const found = routes[`${method} ${path}`];
    return new Response(JSON.stringify(found ?? { error: "no such request" }), { status: found ? 200 : 404 });
  });
  return sent;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const contract = { input: { type: "object" }, answer: { type: "object" } };

describe("used by", () => {
  it("lists the workflows that run it and says which would break", async () => {
    stand_in({
      "GET /api/workflows/w1/callers": {
        contract,
        callers: [
          { id: "w2", name: "Lead intake", active: true, steps: ["book"], problems: ["book: it does not give `timezone`"] },
          { id: "w3", name: "Rebook", active: true, steps: ["again", "later"], problems: [] },
        ],
        breaks: 1,
      },
    });
    render(<CallersPanel id="w1" draft={null} />);
    const panel = await screen.findByRole("region", { name: "Used by" });
    expect(within(panel).getByRole("alert").textContent).toBe("1 caller would break: their calls do not fit the saved version.");
    expect(within(panel).getByText("book: it does not give `timezone`")).toBeTruthy();
    expect(within(panel).getByText("at again, later")).toBeTruthy();
    expect(within(panel).getByRole("button", { name: "Rebook" })).toBeTruthy();
  });

  it("checks a draft's contract before it is saved", async () => {
    const sent = stand_in({
      "POST /api/workflows/w1/callers": {
        contract,
        callers: [{ id: "w2", name: "Lead intake", active: true, steps: ["book"], problems: ["book: `tz` is not a field it takes"] }],
        breaks: 1,
      },
    });
    const draft: Definition = { name: "Booking rules", contract: { input: { lead_id: { type: "string", required: true } } } };
    render(<CallersPanel id="w1" draft={draft} />);
    expect(await screen.findByText("book: `tz` is not a field it takes")).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("the changes not yet saved");
    expect(sent).toEqual([{ method: "POST", path: "/api/workflows/w1/callers", body: { definition: draft } }]);
  });

  it("says when nothing runs it, and when it has no contract", async () => {
    stand_in({ "GET /api/workflows/w1/callers": { contract: null, callers: [], breaks: 0 } });
    render(<CallersPanel id="w1" draft={null} />);
    expect(await screen.findByText("No workflow of this workspace runs it.")).toBeTruthy();
    cleanup();
    stand_in({
      "GET /api/workflows/w1/callers": {
        contract: null,
        callers: [{ id: "w2", name: "Lead intake", active: false, steps: ["book"], problems: [] }],
        breaks: 0,
      },
    });
    render(<CallersPanel id="w1" draft={null} />);
    expect(await screen.findByText(/It has no contract/)).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
