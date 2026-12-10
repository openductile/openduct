// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow's kept cases, against a stand-in API: run from the workflow's settings, with which passed and what
// differed; and a workflow whose cases fail turned on only after a person is shown which and says yes.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { api, type Definition, type WorkflowRecord } from "./api";
import { CasesPanel, failingWords, withCases } from "./Cases";

const RECORD = { id: "month-end", name: "Month end", active: false, version: 1, definition: { name: "Month end" } } as unknown as WorkflowRecord;
const FAILING = { case: "a-poor-month", passed: false, differed: ["tally.paid: expected 1, got 2", "another"], goal: null };
const PROVES = "Cases run on stand-ins: nothing is sent and no model is asked. They prove the workflow's fixed steps, not a model's judgement.";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("a workflow's kept cases", () => {
  it("are run from its settings: which passed, what differed, and what cases prove", async () => {
    const asked: string[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      asked.push(`${init.method} ${path}`);
      const body = { cases: [{ case: "the-sample-month", passed: true, differed: [], goal: { says: "3 of 4 (75.0%) - target at least 75%: met" } }, FAILING], passed: 1, failed: 1, proves: PROVES };
      return new Response(JSON.stringify(body), { status: 200 });
    });
    const definition: Definition = { name: "Month end", cases: [{ name: "the-sample-month" }, { name: "a-poor-month" }] };
    render(<CasesPanel definition={definition} record={RECORD} />);
    expect(screen.getByText("2 kept cases")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Run the cases" }));
    expect(await screen.findByText("tally.paid: expected 1, got 2")).toBeTruthy();
    expect(screen.getByText("3 of 4 (75.0%) - target at least 75%: met")).toBeTruthy();
    expect(screen.getByText(`1 of 2 passed. ${PROVES}`)).toBeTruthy();
    expect(asked).toEqual(["POST /api/workflows/month-end/cases/run"]);
    cleanup();
    // A workflow with no cases shows nothing of them.
    const { container } = render(<CasesPanel definition={{ name: "Month end" }} record={RECORD} />);
    expect(container.textContent).toBe("");
  });

  it("hold a workflow back from being turned on until a person, shown which fail, says yes", async () => {
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", async (_path: string, init: RequestInit = {}) => {
      const body = JSON.parse(String(init.body)) as { confirm_failing_cases?: boolean };
      sent.push(body);
      if (!body.confirm_failing_cases) return new Response(JSON.stringify({ error: "1 of its 2 kept cases fail", failing_cases: [FAILING] }), { status: 409 });
      return new Response(JSON.stringify({ ...RECORD, active: true }), { status: 200 });
    });
    const asked: string[] = [];
    vi.stubGlobal("confirm", (words: string) => {
      asked.push(words);
      return asked.length > 1;
    });
    // A no leaves it off, with the studio's words.
    await expect(withCases((confirmed) => api.setActive("month-end", true, confirmed))).rejects.toThrow("1 of its 2 kept cases fail");
    expect(asked[0]).toBe("1 of its kept cases fails:\n- a-poor-month: tally.paid: expected 1, got 2\n\nMake it live all the same?");
    // A yes turns it on, saying a person confirmed.
    const on = await withCases((confirmed) => api.setActive("month-end", true, confirmed));
    expect(on.active).toBe(true);
    expect(sent).toEqual([{ active: true }, { active: true }, { active: true, confirm_failing_cases: true }]);
    expect(failingWords([FAILING, { ...FAILING, case: "b" }])).toContain("2 of its kept cases fail:");
  });

  it("leave any other refusal as it is", async () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ error: "this needs an editor's role in the workspace" }), { status: 403 }));
    const confirm = vi.fn();
    vi.stubGlobal("confirm", confirm);
    await expect(withCases((confirmed) => api.setActive("month-end", true, confirmed))).rejects.toThrow("an editor's role");
    expect(confirm).not.toHaveBeenCalled();
  });
});
