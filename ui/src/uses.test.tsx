// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What uses what, against a stand-in API: the editor's Uses view shows each kind, says what is missing and opens a
// workflow that uses this one; the Credentials page says which workflows use each credential.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { UsesView } from "./Uses";
import { Credentials } from "./Credentials";

function stand_in(routes: Record<string, unknown>) {
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const found = routes[`${init.method ?? "GET"} ${path}`];
    return new Response(JSON.stringify(found ?? { error: "no such request" }), { status: found ? 200 : 404 });
  });
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("what uses what", () => {
  it("shows a workflow's uses, what is missing, and who uses it", async () => {
    stand_in({
      "GET /api/workflows/w1/uses": {
        uses: {
          credentials: [{ name: "shop", there: true }],
          apps: ["slack"],
          workflows: [],
          variables: [
            { name: "missing", there: false },
            { name: "region", there: true },
          ],
          topics: { read: [], written: ["orders.done"] },
          tables: [],
          files: [],
        },
        used_by: [{ id: "w2", name: "Nightly", active: true, how: "runs it, or starts when it fails" }],
        fed_by: [],
      },
    });
    const opened = vi.fn();
    render(<UsesView id="w1" onOpen={opened} />);
    const variables = await screen.findByRole("region", { name: "Variables" });
    expect(within(variables).getAllByText("missing").length).toBe(2); // the name, and the mark
    expect(screen.getByText(/1 of them the workspace does not have/)).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "Topics it writes" })).getByText("orders.done")).toBeTruthy();
    expect(within(screen.getByRole("region", { name: "Apps" })).getByText("slack")).toBeTruthy();
    fireEvent.click(within(screen.getByRole("region", { name: "Used by" })).getByRole("button", { name: "Nightly" }));
    expect(opened).toHaveBeenCalledWith("w2");
  });

  it("says which workflows use each credential", async () => {
    stand_in({
      "GET /api/credentials": { credentials: [
        { name: "shop", kind: "bearer", fields: ["token"], updated: 1, tags: [] },
        { name: "spare", kind: "bearer", fields: ["token"], updated: 1, tags: [] },
      ] },
      "GET /api/credential-kinds": { kinds: [] },
      "GET /api/dependencies": { credential: { shop: [{ id: "w1", name: "Orders" }, { id: "w2", name: "Nightly" }] } },
    });
    render(<Credentials canEdit={false} />);
    expect(await screen.findByText("2 workflows")).toBeTruthy();
    expect(screen.getByText("2 workflows").getAttribute("title")).toBe("Orders, Nightly");
    expect(screen.getByText("Not used")).toBeTruthy();
  });
});
