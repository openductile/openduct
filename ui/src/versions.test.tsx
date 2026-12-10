// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The editor's Versions view, against a stand-in API: a version named; two versions side by side, each step marked
// and each change shown before and after, the settings in the editor's words; an earlier version restored, the
// editor told to load the newest; and a refusal said.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Versions } from "./VersionsView";

type Answer = { status?: number; body: unknown };

function stand_in(routes: Record<string, Answer | ((body: unknown) => Answer)>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    const body = init.body ? JSON.parse(String(init.body)) : undefined;
    sent.push({ route, body });
    const found = routes[route];
    const answer = typeof found === "function" ? found(body) : (found ?? { status: 404, body: { error: "no such request" } });
    return new Response(JSON.stringify(answer.body), { status: answer.status ?? 200 });
  });
  return sent;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const definition = { name: "Orders", steps: [] };
const VERSIONS = {
  versions: [
    { number: 3, hash: "c", created: 3, by: "u", definition, name: null, note: null },
    { number: 2, hash: "b", created: 2, by: "u", definition, name: null, note: null },
    { number: 1, hash: "a", created: 1, by: "u", definition, name: "Before the big change", note: "as it ran in May" },
  ],
};
const COMPARED = {
  from: { number: 1, name: "Before the big change", note: "as it ran in May" },
  to: { number: 3, name: null, note: null },
  compared: {
    settings: [{ field: "timeout", before: null, after: "5m" }],
    steps: [
      { step: "Big", place: "Check › then", kind: "set", change: "changed", fields: [{ field: "set.size", before: "big", after: "large" }] },
      { step: "Done", place: "", kind: "set", change: "removed" },
      { step: "Tell", place: "", kind: "set", change: "added" },
    ],
    left: [
      { step: "Check", place: "", kind: "if", change: "same" },
      { step: "Big", place: "Check › then", kind: "set", change: "changed" },
      { step: "Done", place: "", kind: "set", change: "removed" },
    ],
    right: [
      { step: "Check", place: "", kind: "if", change: "same" },
      { step: "Big", place: "Check › then", kind: "set", change: "changed" },
      { step: "Tell", place: "", kind: "set", change: "added" },
    ],
    reordered: false,
    same: false,
  },
};

describe("the Versions view", () => {
  it("names a version and shows two side by side", async () => {
    const sent = stand_in({
      "GET /api/workflows/w1/versions": { body: VERSIONS },
      "PUT /api/workflows/w1/versions/2/name": { body: {} },
      "GET /api/workflows/w1/compare?from=1&to=3": { body: COMPARED },
    });
    render(<Versions id="w1" onOpen={() => undefined} onRestored={() => undefined} />);
    expect(await screen.findByText("Before the big change")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Name v2" }));
    fireEvent.change(screen.getByLabelText("Version name"), { target: { value: "Tried prices" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(sent.some((s) => s.route === "PUT /api/workflows/w1/versions/2/name")).toBe(true));
    expect(sent.find((s) => s.route === "PUT /api/workflows/w1/versions/2/name")?.body).toEqual({ name: "Tried prices", note: "" });

    fireEvent.change(screen.getByLabelText("Compare from"), { target: { value: "1" } });
    fireEvent.click(screen.getByRole("button", { name: "Compare" }));
    const view = await screen.findByRole("region", { name: "Two versions side by side" });
    expect(within(view).getByText("1 added, 1 removed, 1 changed.")).toBeTruthy();
    const left = within(view).getByRole("region", { name: "v1 · Before the big change" });
    expect(within(left).getByText("Done").closest("li")?.className).toBe("mark-removed");
    const right = within(view).getByRole("region", { name: "v3" });
    expect(within(right).getByText("Tell").closest("li")?.className).toBe("mark-added");
    // The settings in the editor's words; a step's change before and after.
    expect(within(view).getByText("Stop a run after")).toBeTruthy();
    const big = within(view).getByRole("table", { name: "Big (in Check › then)" });
    expect(within(big).getByText("big")).toBeTruthy();
    expect(within(big).getByText("large")).toBeTruthy();
  });

  it("restores an earlier version and says a refusal", async () => {
    const restored = vi.fn();
    const sent = stand_in({
      "GET /api/workflows/w1/versions": { body: VERSIONS },
      "POST /api/workflows/w1/versions/1/restore": { body: { version: 4, restored: 1 } },
      "POST /api/workflows/w1/versions/2/restore": { status: 403, body: { error: "this needs an editor's role in the workspace" } },
    });
    render(<Versions id="w1" onOpen={() => undefined} onRestored={restored} />);
    await screen.findByText("Before the big change");
    const rows = screen.getAllByRole("row");
    fireEvent.click(within(rows[3]!).getByRole("button", { name: "Restore" }));
    expect(await screen.findByText("v1 restored as v4.")).toBeTruthy();
    expect(restored).toHaveBeenCalled();
    expect(sent.filter((s) => s.route === "GET /api/workflows/w1/versions").length).toBe(2);
    fireEvent.click(within(screen.getAllByRole("row")[2]!).getByRole("button", { name: "Restore" }));
    expect(await screen.findByText(/needs an editor's role/)).toBeTruthy();
  });
});
