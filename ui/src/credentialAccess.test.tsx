// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A connection's access, against a stand-in API: Gmail's connection is updated to the way in that sorts mail too by
// signing in again under its own name - never removed and made again - and keeps the Google client it has.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Credentials } from "./Credentials";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const client = [
  { name: "client_id", optional: false, secret: false },
  { name: "client_secret", optional: false, secret: true },
];

function serve(sent: { route: string; body: unknown }[]) {
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
    const answers: Record<string, unknown> = {
      "GET /api/credentials": { credentials: [{ name: "gmail", kind: "gmail", fields: ["client_id", "client_secret", "access_token"], updated: 1 }] },
      "GET /api/credential-kinds": {
        callback: "http://localhost:5481/oauth/callback",
        kinds: [
          { kind: "gmail", label: "Gmail: Sign in with Google", fields: client, app: "gmail", service: "Gmail", connect: true },
          { kind: "gmail_sorting", label: "Gmail: Sign in with Google, to sort mail too", fields: client, app: "gmail", service: "Gmail", connect: true },
          { kind: "slack", label: "Slack: Sign in with Slack", fields: client, app: "slack", service: "Slack", connect: true },
        ],
      },
      "POST /api/oauth/start": { url: "about:blank#google" },
    };
    return new Response(JSON.stringify(answers[route] ?? {}), { status: 200 });
  });
}

describe("a connection's access", () => {
  it("is chosen among its own app's ways in, and updated by signing in again under its name", async () => {
    const sent: { route: string; body: unknown }[] = [];
    serve(sent);
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Change"));
    const window = await screen.findByRole("dialog");
    expect(within(window).getByText("Update gmail")).toBeTruthy();
    const access = within(window).getByRole("group", { name: "Access" });
    const ways = within(access).getAllByRole("radio") as HTMLInputElement[];
    // Gmail's two, not another app's; the one it has now checked and said.
    expect(ways.map((w) => w.closest("label")?.textContent)).toEqual(["Sign in with Googlenow", "Sign in with Google, to sort mail too"]);
    expect(ways[0]!.checked).toBe(true);
    // The wider one: it keeps the client it has, so it asks for none.
    fireEvent.click(ways[1]!);
    expect(within(window).queryByLabelText(/Client ID/i)).toBeNull();
    expect(within(window).getByText(/signs in again with the client it has/)).toBeTruthy();
    fireEvent.click(within(window).getByText("Connect again"));
    await waitFor(() => expect(sent.some((s) => s.route === "POST /api/oauth/start")).toBe(true));
    expect(sent.find((s) => s.route === "POST /api/oauth/start")?.body).toEqual({ sign_in: "gmail_sorting", name: "gmail", update: true });
  });

  it("is signed in again as it is when it stays the same, still as an update of that connection", async () => {
    const sent: { route: string; body: unknown }[] = [];
    serve(sent);
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Change"));
    const window = await screen.findByRole("dialog");
    fireEvent.click(within(window).getByText("Connect again"));
    await waitFor(() => expect(sent.some((s) => s.route === "POST /api/oauth/start")).toBe(true));
    expect(sent.find((s) => s.route === "POST /api/oauth/start")?.body).toEqual({ sign_in: "gmail", name: "gmail", update: true });
  });
});

describe("a credential renamed", () => {
  it("says which workflows take the new name, and sends the new name", async () => {
    const sent: { route: string; body: unknown }[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      const route = `${init.method ?? "GET"} ${path}`;
      sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
      const answers: Record<string, unknown> = {
        "GET /api/credentials": { credentials: [{ name: "gmail", kind: "gmail", fields: ["client_id"], updated: 1 }] },
        "GET /api/credential-kinds": { kinds: [] },
        "GET /api/dependencies": { credential: { gmail: [{ id: "w1", name: "Sort my inbox" }] } },
        "POST /api/credentials/gmail/rename": { workflows: [{ id: "w1", name: "Sort my inbox", version: 3 }], alert_channels: 0, assistant: false },
      };
      return new Response(JSON.stringify(answers[route] ?? {}), { status: 200 });
    });
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Rename"));
    const window = await screen.findByRole("dialog", { name: "Rename gmail" });
    expect(within(window).getByText(/1 workflow uses it/)).toBeTruthy();
    expect(within(window).getByText("Sort my inbox")).toBeTruthy();
    const name = within(window).getByLabelText(/New name/) as HTMLInputElement;
    const go = within(window).getByText("Rename") as HTMLButtonElement;
    // Its own name, and a name with a space, are not offered.
    expect(go.disabled).toBe(true);
    fireEvent.change(name, { target: { value: "my gmail" } });
    expect(go.disabled).toBe(true);
    fireEvent.change(name, { target: { value: "gmail-sorting" } });
    fireEvent.click(go);
    await waitFor(() => expect(screen.getByText("Renamed gmail to gmail-sorting, and 1 workflow with it.")).toBeTruthy());
    expect(sent.find((s) => s.route === "POST /api/credentials/gmail/rename")?.body).toEqual({ to: "gmail-sorting" });
  });
});
