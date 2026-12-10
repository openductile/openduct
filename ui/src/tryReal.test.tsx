// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Preview and Run: the same two for every workflow, whatever its trigger and steps, each on what the trigger really
// gives - the page sends no record of its own, made up or kept - Preview changing nothing, Run making the changes.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TryBar } from "./Editor";
import type { Definition, Run } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const RAN: Run = { status: "done", error: null, ms: 12, steps: [] };

function studio(answers: Record<string, { status?: number; body: unknown }>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
    const answer = answers[route];
    return new Response(JSON.stringify(answer?.body ?? {}), { status: answer ? (answer.status ?? 200) : 404 });
  });
  return sent;
}

const TRIGGERS: Record<string, unknown> = {
  "an app's check": { gmail: { when: "new_email", credential: "gmail", q: "in:inbox" } },
  "an app's webhook": { stripe: { when: "event", credential: "stripe" } },
  "by hand": "manual",
  "a schedule": { every: "1h" },
};

describe("trying a workflow", () => {
  it("offers Preview and Run alone, named the same whatever the trigger", () => {
    for (const trigger of Object.values(TRIGGERS)) {
      render(<TryBar id="w1" definition={{ name: "x", trigger, steps: [] } as Definition} onRun={vi.fn()} />);
      const buttons = screen.getAllByRole("button").map((b) => b.textContent);
      expect(buttons).toEqual(["Preview", "Run"]);
      cleanup();
    }
  });

  it("previews on what the trigger really gives, sending only the workflow as it is being edited", async () => {
    const sent = studio({ "POST /api/workflows/w1/preview": { body: { run: RAN, input: { id: "real-1" } } } });
    const onRun = vi.fn();
    const definition = { name: "Mail", trigger: TRIGGERS["an app's check"], steps: [], sample: { id: "made-up" } } as Definition;
    render(<TryBar id="w1" definition={definition} onRun={onRun} />);
    fireEvent.click(screen.getByText("Preview"));
    await waitFor(() => expect(onRun).toHaveBeenCalledWith({ run: RAN, input: { id: "real-1" } }));
    expect(sent.map((s) => s.route)).toEqual(["POST /api/workflows/w1/preview"]);
    expect(Object.keys(sent[0]!.body as object)).toEqual(["definition"]);
    expect(screen.getByText(/It ran through, nothing changed, in 12 ms/)).toBeTruthy();
  });

  it("runs for real, here and now, and says what failed where it failed", async () => {
    const failed: Run = { status: "failed", error: "Gmail answered 403", ms: 40, steps: [{ name: "file", kind: "gmail", attempts: 1, ms: 40, error: "Gmail answered 403", result: null }] } as Run;
    const sent = studio({ "POST /api/workflows/w1/run": { body: { run: failed, input: { id: "real-1" } } } });
    render(<TryBar id="w1" definition={{ name: "Mail", trigger: TRIGGERS["an app's check"], steps: [] } as Definition} onRun={vi.fn()} />);
    fireEvent.click(screen.getByText("Run"));
    await waitFor(() => expect(screen.getByText(/It failed at file, its changes made, in 40 ms/)).toBeTruthy());
    expect(sent[0]!.body).toMatchObject({ here: true });
    expect(Object.keys(sent[0]!.body as object).sort()).toEqual(["definition", "here"]);
  });

  it("says plainly when there is nothing real to run on", async () => {
    studio({ "POST /api/workflows/w1/preview": { status: 404, body: { error: "its trigger finds nothing there right now: once there is something, it runs on the newest" } } });
    render(<TryBar id="w1" definition={{ name: "Mail", trigger: TRIGGERS["an app's check"], steps: [] } as Definition} onRun={vi.fn()} />);
    fireEvent.click(screen.getByText("Preview"));
    await waitFor(() => expect(screen.getByText(/finds nothing there right now/)).toBeTruthy());
  });
});
