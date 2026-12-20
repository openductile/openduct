// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The Pipelines page against a stand-in API: a workspace's pipelines, a file checked as it is written, previewed on
// the newest messages of its topic (read only, nothing written), and turned on.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { App } from "./App";

type Answer = { status?: number; body: unknown };

/** A fetch that answers from `routes` ("GET /api/status") and keeps what was sent. */
function stand_in(routes: Record<string, Answer>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
    const answer = routes[route] ?? routes[route.split("?")[0]!] ?? { status: 404, body: { error: "no such request" } };
    return new Response(JSON.stringify(answer.body), { status: answer.status ?? 200 });
  });
  return sent;
}

const session = {
  account: { id: "u1", email: "ada@example.com", name: "Ada", admin: true },
  workspaces: [{ id: "w1", name: "My workspace", role: "admin" }],
  csrf: "tok",
};

afterEach(() => {
  cleanup();
  localStorage.clear();
  vi.unstubAllGlobals();
  history.replaceState(null, "", "/");
});

describe("pipelines", () => {
  const pipe = {
    id: "p1",
    name: "orders-clean",
    active: false,
    updated: 1,
    source: "name: orders-clean\nfrom:\n  topic: orders\nto:\n  topic: orders-clean\n",
    from: "orders",
    to: "orders-clean",
    error_topic: null,
    running: false,
    since: null,
    read: 0,
    written: 0,
    set_aside: 0,
    error: null,
  };

  it("lists a workspace's pipelines, checks a file as it is written, previews it on its topic's newest messages, and turns it on", async () => {
    history.replaceState(null, "", "/pipelines");
    const sent = stand_in({
      "GET /api/status": { body: { setup: false } },
      "GET /api/session": { body: session },
      "GET /api/overview": { body: { workspaces: [] } },
      "GET /api/pipelines": { body: { pipelines: [pipe] } },
      "POST /api/pipelines/check": { body: { ok: true, name: "orders-clean", from: "orders", to: "orders-clean", error_topic: null } },
      "POST /api/pipelines/preview": {
        body: {
          topic: "orders",
          messages: [
            { in: { offset: 41, key: "A-1", value: { id: "A-1", qty: 2, price: 5 } }, out: [{ key: "A-1", value: { total: 10 } }] },
            { in: { offset: 42, key: "T-1", value: { id: "T-1", status: "test" } }, out: [] },
            { in: { offset: 43, key: "A-2", value: { id: "A-2", qty: "lots" } }, error: "map.total: a number" },
          ],
        },
      },
      "POST /api/pipelines/p1/active": { body: { ...pipe, active: true, running: true, since: 1 } },
    });
    render(<App />);
    expect((await screen.findAllByText("orders-clean")).length).toBeGreaterThan(0);
    expect(await screen.findByText("✓ reads orders, writes orders-clean")).toBeTruthy();
    // No box of pasted messages: Preview reads the newest of the topic, sending only the file as it is being edited.
    expect(screen.queryByLabelText("Sample messages")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect(await screen.findByText("#41")).toBeTruthy();
    expect(screen.getByText(/A-1: \{"total":10\}/)).toBeTruthy();
    expect(screen.getByText("left out")).toBeTruthy();
    expect(screen.getByText(/map.total: a number/)).toBeTruthy();
    expect(Object.keys(sent.find((x) => x.route === "POST /api/pipelines/preview")!.body as object)).toEqual(["source"]);
    fireEvent.click(screen.getByLabelText("Turn on"));
    await waitFor(() => expect(sent.some((x) => x.route === "POST /api/pipelines/p1/active")).toBe(true));
    expect(sent.find((x) => x.route === "POST /api/pipelines/p1/active")?.body).toEqual({ active: true });
  });

  it("says plainly when the pipeline's topic has no message to preview it on", async () => {
    history.replaceState(null, "", "/pipelines");
    stand_in({
      "GET /api/status": { body: { setup: false } },
      "GET /api/session": { body: session },
      "GET /api/overview": { body: { workspaces: [] } },
      "GET /api/pipelines": { body: { pipelines: [pipe] } },
      "POST /api/pipelines/check": { body: { ok: true, name: "orders-clean", from: "orders", to: "orders-clean", error_topic: null } },
      "POST /api/pipelines/preview": { body: { topic: "orders", messages: [] } },
    });
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "Preview" }));
    expect(await screen.findByText("Nothing on orders yet: once a message is written there, Preview runs on the newest.")).toBeTruthy();
  });
});
