// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The workflow as a PDF document: what starts it, its steps in order with their branches and loops, its settings,
// cases and notes; saved by the browser's printing under the workflow's name; put away with Close or Escape.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { WorkflowDocument } from "./WorkflowDocument";
import type { Definition } from "./api";

afterEach(cleanup);

const definition: Definition = {
  name: "Order alerts",
  description: "Tells the team about large orders.",
  trigger: { webhook: {} },
  steps: [
    { name: "total", set: { total: "{{ input.amount }}" } },
    {
      name: "large",
      if: {
        condition: "{{ total > 100 }}",
        then: [{ name: "tell", http: { url: "https://example.test/hook", method: "POST" }, retry: { attempts: 3, wait: "5s" } }],
        else: [],
      },
    },
    { name: "each line", for_each: { items: "{{ input.lines }}", steps: [{ name: "count", set: { n: "1" } }] }, on_error: "continue" },
  ],
  timeout: "10m",
  runs_at_once: 2,
  cases: [{ name: "a large order" }],
  notes: [{ text: "Ask finance before changing the limit.", step: "large" }],
};

function show(onClose = () => {}) {
  render(<WorkflowDocument of={{ definition, active: false, version: 4, updated: Date.UTC(2026, 11, 8, 10, 0) / 1000, dirty: true }} onClose={onClose} />);
  return screen.getByRole("dialog", { name: "The workflow as a document" });
}

describe("the workflow as a document", () => {
  it("names it, its status and version, and what starts it", () => {
    const doc = show();
    expect(within(doc).getByRole("heading", { level: 1, name: "Order alerts" })).toBeTruthy();
    expect(within(doc).getByText("Tells the team about large orders.")).toBeTruthy();
    expect(within(doc).getByText("Draft: nothing starts it but a test")).toBeTruthy();
    expect(within(doc).getByText(/^v4, saved .*2026.*\(with changes not yet saved, shown here\)$/)).toBeTruthy();
    expect(within(doc).getByText("A webhook")).toBeTruthy();
    expect(within(doc).getByText(/a webhook is called/)).toBeTruthy();
  });

  it("lists its steps in order, numbered, a branch's and a loop's steps under theirs", () => {
    const doc = show();
    const numbers = [...doc.querySelectorAll(".doc-n")].map((n) => n.textContent);
    expect(numbers).toEqual(["1", "2", "2a.1", "3", "3.1"]);
    const names = [...doc.querySelectorAll(".doc-step-head b")].map((b) => b.textContent);
    expect(names).toEqual(["total", "large", "tell", "each line", "count"]);
    const labels = [...doc.querySelectorAll(".doc-branch-label")].map((l) => l.textContent);
    expect(labels).toEqual(["then", "else", "for each item"]);
    expect(within(doc).getByText("No steps.")).toBeTruthy(); // the empty else
    expect(within(doc).getByText(/Tried up to 3 times, 5s apart\./)).toBeTruthy();
    expect(within(doc).getByText("If it fails, the run goes on to the next step.")).toBeTruthy();
  });

  it("gives the settings that are set, its kept cases and its notes", () => {
    const doc = show();
    const rows = [...doc.querySelectorAll(".doc-table tr")].map((r) => [r.querySelector("th")?.textContent, r.querySelector("td")?.textContent]);
    expect(rows).toEqual([
      ["Runs at once", "at most 2"],
      ["Longest run", "10m, then it is stopped and fails"],
    ]);
    expect(within(doc).getByText("a large order")).toBeTruthy();
    expect(within(doc).getByText("Ask finance before changing the limit.")).toBeTruthy();
  });

  it("is saved as a PDF by the browser's printing, under the workflow's name, and put away with Close or Escape", () => {
    const print = vi.spyOn(window, "print").mockImplementation(() => {});
    document.title = "OpenDuct";
    const onClose = vi.fn();
    const doc = show(onClose);
    expect(document.title).toBe("Order alerts");
    expect(document.documentElement.classList.contains("printing-document")).toBe(true);
    // Over the studio, not in it: printed, only it shows.
    expect(doc.parentElement).toBe(document.body);
    fireEvent.click(within(doc).getByRole("button", { name: "Save as PDF" }));
    expect(print).toHaveBeenCalledTimes(1);
    fireEvent.click(within(doc).getByRole("button", { name: "Close" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
    cleanup();
    expect(document.title).toBe("OpenDuct");
    expect(document.documentElement.classList.contains("printing-document")).toBe(false);
    print.mockRestore();
  });
});
