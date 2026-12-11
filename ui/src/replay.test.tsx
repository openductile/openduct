// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A kept run on its own page, against a stand-in API: replayed through the workflow as it is now, with what
// differed step by step; kept as a case; and neither offered for a run shown without its values.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Run } from "./api";
import { RunView } from "./Editor";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const RUN = { run: "0-7", status: "done", error: null, ms: 3, steps: [] } as unknown as Run;
const STORED = "Nothing was sent and nothing is stored: outside steps were answered from the kept run, and the replay is not kept.";

describe("a kept run", () => {
  it("is replayed on this version, with what differed step by step", async () => {
    const asked: string[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      asked.push(`${init.method} ${path} ${String(init.body)}`);
      const body = {
        same: false,
        says: "This version does not do the same with this record: 0 step(s) the same, 2 answered from the kept run, 1 different.",
        steps: [
          { step: "customer", replay: "from the kept run", differs: false, detail: [] },
          { step: "total", replay: "differs", differs: true, detail: ["total.due: was 180, now 200"] },
        ],
        ended: { then: "done", now: "done" },
        goal: { then: "180 - target at least 1: met", now: "200 - target at least 1: met" },
        stored: STORED,
      };
      return new Response(JSON.stringify(body), { status: 200 });
    });
    render(<RunView run={RUN} workflow="orders" />);
    fireEvent.click(screen.getByRole("button", { name: "Replay on this version" }));
    expect(await screen.findByText("total.due: was 180, now 200")).toBeTruthy();
    expect(screen.getByText("from the kept run")).toBeTruthy();
    expect(screen.getByText(/The run ended done then and now\. Goal then: 180 - target at least 1: met\. Now: 200 - target at least 1: met\./)).toBeTruthy();
    expect(screen.getByText(new RegExp(STORED))).toBeTruthy();
    expect(asked).toEqual(['POST /api/workflows/orders/replay {"run":"0-7"}']);
  });

  it("is kept as a case by the person, who is told what the case holds - and a refusal is said as the studio says it", async () => {
    const answers = [
      new Response(JSON.stringify({ case: {}, version: 4, result: { case: "ada", passed: true, differed: [] }, stores: "The case holds the run's input and its outside steps' results, masked as a request to a model is." }), { status: 201 }),
      new Response(JSON.stringify({ error: "Keeping a run as a case needs Keep run data and tables: this installation keeps no record values" }), { status: 409 }),
    ];
    const sent: string[] = [];
    vi.stubGlobal("fetch", async (_path: string, init: RequestInit = {}) => {
      sent.push(String(init.body));
      return answers.shift()!;
    });
    vi.stubGlobal("prompt", () => "ada");
    render(<RunView run={RUN} workflow="orders" />);
    fireEvent.click(screen.getByRole("button", { name: "Keep as a case" }));
    expect(await screen.findByText(/Kept as the case ada, in version 4\. It passes on this version\. The case holds the run's input/)).toBeTruthy();
    expect(sent[0]).toBe('{"run":"0-7","name":"ada"}');
    fireEvent.click(screen.getByRole("button", { name: "Keep as a case" }));
    expect(await screen.findByText(/needs Keep run data and tables/)).toBeTruthy();
  });

  it("offers neither for a run shown without its values, one still waiting, or a run with no workflow at hand", () => {
    for (const run of [{ ...RUN, kept: "nothing" }, { ...RUN, hidden: true }, { ...RUN, status: "waiting" }] as Run[]) {
      render(<RunView run={run} workflow="orders" />);
      expect(screen.queryByRole("button", { name: "Replay on this version" })).toBeNull();
      cleanup();
    }
    render(<RunView run={RUN} />);
    expect(screen.queryByRole("button", { name: "Keep as a case" })).toBeNull();
  });
});
