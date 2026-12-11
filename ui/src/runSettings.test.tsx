// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What a workflow says of its runs, against a stand-in API: the workflow its failed runs go to (only one started by
// the failed runs sent to it), what its history keeps, its values hidden, the time a run saves; a run's own data saved
// by a step and searched for on the Runs page.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import type { Definition, WorkflowRecord } from "./api";
import { RunSettings } from "./RunSettings";
import { TriggerSettings } from "./Trigger";
import { DataBody } from "./StepsData";
import { summaryOf } from "./flow/look";
import { Runs, dataWanted } from "./Watch";
import { savedText } from "./Dashboard";

type Answer = { status?: number; body: unknown };

function stand_in(routes: Record<string, Answer>) {
  const asked: string[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    asked.push(route);
    const answer = routes[route] ?? { status: 404, body: { error: "no such request" } };
    return new Response(JSON.stringify(answer.body), { status: answer.status ?? 200 });
  });
  return asked;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const RECORD = { id: "orders", name: "Orders", active: false, version: 1, definition: { name: "Orders" } } as unknown as WorkflowRecord;

function harness(start: Definition, Shown: typeof RunSettings = RunSettings) {
  const seen: { d: Definition } = { d: start };
  function Harness() {
    const [d, setD] = useState(start);
    return (
      <Shown
        definition={d}
        record={RECORD}
        onChange={(next) => {
          seen.d = next;
          setD(next);
        }}
      />
    );
  }
  render(<Harness />);
  return seen;
}

describe("a workflow's run settings", () => {
  it("send failed runs to a workflow started by them, and say what the history keeps, hides and saves", async () => {
    stand_in({
      "GET /api/workflows": {
        body: {
          workflows: [
            { id: "alerts", name: "Tell the team", active: true, trigger: "failed", updated: 1 },
            { id: "other", name: "Other", active: true, trigger: "webhook", updated: 1 },
          ],
        },
      },
    });
    const seen = harness({ name: "Orders", trigger: "webhook" });
    const to = screen.getByLabelText("When a run fails, also send it to", { exact: false }) as HTMLSelectElement;
    await waitFor(() => expect(to.options.length).toBe(2));
    expect([...to.options].map((o) => o.textContent)).toEqual(["Choose a workflow", "Tell the team"]);
    fireEvent.change(to, { target: { value: "alerts" } });
    expect(seen.d.on_failure).toBe("alerts");

    fireEvent.click(screen.getByRole("radio", { name: "30 days" }));
    fireEvent.change(screen.getByPlaceholderText("no limit"), { target: { value: "500" } });
    fireEvent.click(screen.getByLabelText("successful runs"));
    expect(seen.d.keep_runs).toEqual({ for: "30d", most: 500, successful: "steps" });
    fireEvent.click(screen.getByLabelText("Hide its runs' values", { exact: false }));
    expect(seen.d.hide_values).toBe(true);
    fireEvent.click(screen.getByRole("radio", { name: "5 min" }));
    expect(seen.d.time_saved).toBe("5m");

    // Back to what the installation says: nothing left in the file.
    fireEvent.click(screen.getByRole("radio", { name: "As the installation says" }));
    fireEvent.change(screen.getByPlaceholderText("no limit"), { target: { value: "" } });
    fireEvent.click(screen.getByLabelText("successful runs"));
    fireEvent.click(screen.getByRole("radio", { name: "Not counted" }));
    expect(seen.d.keep_runs).toBeUndefined();
    expect(seen.d.time_saved).toBeUndefined();
  });

  it("hold its model calls to a most in a run and in a day, written as the engine reads it", () => {
    stand_in({ "GET /api/workflows": { body: { workflows: [] } } });
    const seen = harness({ name: "Orders", trigger: "webhook" });
    fireEvent.change(screen.getByLabelText("Most a run's model calls may cost"), { target: { value: "0.50" } });
    expect(seen.d.budget).toEqual({ per_run: 0.5 });
    fireEvent.change(screen.getByLabelText("Most its model calls may cost in a day"), { target: { value: "20" } });
    expect(seen.d.budget).toEqual({ per_run: 0.5, per_day: 20 });
    fireEvent.change(screen.getByLabelText("Most a run's model calls may cost"), { target: { value: "" } });
    fireEvent.change(screen.getByLabelText("Most its model calls may cost in a day"), { target: { value: "" } });
    expect(seen.d.budget).toBeUndefined();
  });

  it("start a workflow from the failed runs sent to it, or from one workflow's", () => {
    stand_in({ "GET /api/workflows": { body: { workflows: [] } } });
    const seen = harness({ name: "Alerts", trigger: { failed: {} } }, TriggerSettings as unknown as typeof RunSettings);
    expect(screen.getByRole("radio", { name: "Those sent here" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(screen.getByRole("radio", { name: "One workflow's" }));
    expect(seen.d.trigger).toEqual({ failed: { workflow: "" } });
    fireEvent.click(screen.getByRole("radio", { name: "Those sent here" }));
    expect(seen.d.trigger).toEqual({ failed: {} });
  });
});

describe("a run's own data", () => {
  it("is saved by a step of names and values", () => {
    const seen: { body: Record<string, unknown> } = { body: { order: "{{ value.id }}" } };
    function Harness() {
      const [body, setBody] = useState(seen.body);
      return <DataBody kind="run_data" fields={body} set={() => undefined} setBody={(v) => { seen.body = v as Record<string, unknown>; setBody(seen.body); }} />;
    }
    render(<Harness />);
    fireEvent.change(screen.getAllByLabelText("Value, as {{ value.id }}")[0]!, { target: { value: "{{ value.number }}" } });
    expect(seen.body).toEqual({ order: "{{ value.number }}" });
    expect(summaryOf("run_data", { run_data: seen.body })).toBe("save order");
  });

  it("finds runs on the Runs page: name=value asks the studio, other words filter what it gave", async () => {
    expect(dataWanted("order=A-1 late customer:c-9")).toEqual({ data: { order: "A-1", customer: "c-9" }, words: ["late"] });
    const run = (id: string, order: string) => ({ run: id, at: 1, status: "done", error: null, ms: 3, steps: [], data: { order }, workflow: { id: "orders", name: "Orders" } });
    const asked = stand_in({
      "GET /api/runs": { body: { runs: [run("0-1", "A-1"), run("0-2", "B-7")] } },
      "GET /api/runs?data.order=B-7": { body: { runs: [run("0-2", "B-7")] } },
    });
    render(<Runs onOpen={() => undefined} />);
    expect(await screen.findByText("order=A-1")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Search runs"), { target: { value: "order=B-7" } });
    await waitFor(() => expect(asked).toContain("GET /api/runs?data.order=B-7"));
    await waitFor(() => expect(screen.queryByText("order=A-1")).toBeNull());
    expect(screen.getByText("order=B-7")).toBeTruthy();
  });
});

describe("time saved", () => {
  it("is said as a person says it", () => {
    expect(savedText(undefined)).toBe("0 min");
    expect(savedText(45 * 60000)).toBe("45 min");
    expect(savedText(200 * 60000)).toBe("3 h 20 min");
    expect(savedText(52 * 3600000)).toBe("2 days 4 h");
  });
});
