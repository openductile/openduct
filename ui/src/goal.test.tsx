// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow's goal, against a stand-in API: set in the window of what starts the workflow, said with each run on
// the Runs page and on the run's own page, and counted in the workflow's metrics.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import type { Definition, Run, WorkflowRecord } from "./api";
import { RunView } from "./Editor";
import { GoalSettings, GoalStat } from "./Goal";
import { Runs } from "./Watch";

function stand_in(routes: Record<string, unknown>) {
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const body = routes[`${init.method ?? "GET"} ${path}`];
    return new Response(JSON.stringify(body ?? { error: "no such request" }), { status: body ? 200 : 404 });
  });
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const RECORD = { id: "month-end", name: "Month end", active: false, version: 1, definition: { name: "Month end" } } as unknown as WorkflowRecord;
const MET = "412 of 415 invoices paid in full (99.3%) - target at least 95%: met";
const goal = (status: "met" | "missed", says: string) => ({ status, what: "Every invoice of the month is paid in full", value: 412, of: 415, share: 99.28, target: "at least 95%", says });

describe("a workflow's goal", () => {
  it("is set in plain fields, and taken out of the file when they are emptied", async () => {
    stand_in({ "GET /api/workflows": { workflows: [{ id: "tell-finance", name: "Tell finance", active: true, trigger: "failed", updated: 1 }] } });
    const seen: { d: Definition } = { d: { name: "Month end" } };
    function Harness() {
      const [d, setD] = useState(seen.d);
      return <GoalSettings definition={d} record={RECORD} onChange={(next) => { seen.d = next; setD(next); }} />;
    }
    render(<Harness />);
    fireEvent.change(screen.getByLabelText("What each run should achieve"), { target: { value: "Every invoice of the month is paid in full" } });
    fireEvent.change(screen.getByLabelText("Measured by"), { target: { value: "{{ steps.tally.paid }}" } });
    fireEvent.change(screen.getByLabelText("Out of (optional)"), { target: { value: "{{ steps.tally.invoices }}" } });
    fireEvent.change(screen.getByLabelText("Target"), { target: { value: "at least 95%" } });
    const to = screen.getByLabelText("When a run misses it, also send it to", { exact: false }) as HTMLSelectElement;
    await waitFor(() => expect(to.options.length).toBe(2));
    fireEvent.change(to, { target: { value: "tell-finance" } });
    expect(seen.d.goal).toEqual({
      what: "Every invoice of the month is paid in full",
      measure: "{{ steps.tally.paid }}",
      of: "{{ steps.tally.invoices }}",
      target: "at least 95%",
      on_missed: "tell-finance",
    });
    for (const label of ["What each run should achieve", "Measured by", "Out of (optional)", "Target"]) fireEvent.change(screen.getByLabelText(label), { target: { value: "" } });
    fireEvent.change(to, { target: { value: "" } });
    expect(seen.d.goal).toBeUndefined();
  });

  it("is said with each run: on the Runs page and on the run's own page", async () => {
    const run = (id: string, g: unknown) => ({ run: id, at: 1, status: "done", error: null, ms: 3, steps: [], goal: g, workflow: { id: "month-end", name: "Month end" } });
    stand_in({ "GET /api/runs": { runs: [run("0-2", goal("missed", "300 of 415 (72.3%) - target at least 95%: missed")), run("0-1", goal("met", MET))] } });
    render(<Runs onOpen={() => undefined} />);
    expect(await screen.findByText(MET, { exact: false })).toBeTruthy();
    expect(screen.getByText("goal missed")).toBeTruthy();
    cleanup();
    render(<RunView run={{ status: "done", error: null, ms: 3, steps: [], goal: goal("met", MET) } as Run} />);
    expect(screen.getByText("goal met")).toBeTruthy();
    expect(screen.getByText(MET, { exact: false })).toBeTruthy();
    cleanup();
    // A run of a workflow with no goal says nothing of one.
    render(<RunView run={{ status: "done", error: null, ms: 3, steps: [] } as Run} />);
    expect(screen.queryByText(/goal/)).toBeNull();
  });

  it("is counted in the workflow's metrics", () => {
    render(<GoalStat goal={{ met: 11, missed: 1, not_measured: 2, met_percent: 91.7, value: 4900, of: 4980, target: "at least 95%", unit: "invoices paid in full", latest: MET, by_day: [] }} />);
    expect(screen.getByText("11 of 12")).toBeTruthy();
    expect(screen.getByText("runs met the goal (at least 95% invoices paid in full), 2 not measured")).toBeTruthy();
    expect(screen.getByText(`Latest: ${MET}`)).toBeTruthy();
    cleanup();
    const { container } = render(<GoalStat goal={null} />);
    expect(container.textContent).toBe("");
  });
});
