// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Policies' settings, against a stand-in API: the policy for every workspace is shown and sent as set; a
// workspace's own is picked and removed; a refusal is said; the editor says why a workflow does not run.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { PolicySettings } from "./PolicySettings";

type Asked = { path: string; method: string; body: Record<string, unknown> };

const ALL = { mode: "all", names: [] };
const HELD = {
  policies: [
    { scope: "installation", steps: { mode: "except", names: ["command", "ssh"] }, apps: ALL, credentials: ALL },
    { scope: "w2", steps: ALL, apps: { mode: "only", names: ["slack"] }, credentials: ALL },
  ],
  steps: ["command", "http", "javascript", "ssh"],
  credentials: ["bearer", "s3"],
};
const WORKSPACES = [
  { id: "w1", name: "Sales", role: "admin" },
  { id: "w2", name: "Finance", role: "admin" },
] as never;

function stand_in(answer: (path: string, method: string) => { status?: number; body: unknown }) {
  const asked: Asked[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    const method = init?.method ?? "GET";
    asked.push({ path, method, body: init?.body ? JSON.parse(String(init.body)) : {} });
    const { status, body } = answer(path, method);
    return new Response(JSON.stringify(body), { status: status ?? 200 });
  });
  return asked;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("policies", () => {
  it("shows the policy for every workspace and sends it as changed", async () => {
    const asked = stand_in((_, method) => (method === "PUT" ? { body: HELD.policies[0] } : { body: HELD }));
    render(<PolicySettings workspaces={WORKSPACES} />);
    const names = (await screen.findByLabelText("Kinds of steps: names")) as HTMLInputElement;
    expect(names.value).toBe("command, ssh");
    fireEvent.change(names, { target: { value: "command, ssh, javascript" } });
    fireEvent.change(screen.getByLabelText("Kinds of credentials: which"), { target: { value: "except" } });
    fireEvent.change(screen.getByLabelText("Kinds of credentials: names"), { target: { value: "s3" } });
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(asked.some((a) => a.method === "PUT")).toBe(true));
    const put = asked.find((a) => a.method === "PUT")!;
    expect(put.path).toBe("/api/policies/installation");
    expect(put.body).toEqual({
      steps: { mode: "except", names: ["command", "ssh", "javascript"] },
      apps: { mode: "all", names: [] },
      credentials: { mode: "except", names: ["s3"] },
    });
    expect(await screen.findByText(/Saved/)).toBeTruthy();
  });

  it("picks a workspace's own, and removes it", async () => {
    const asked = stand_in((_, method) => (method === "DELETE" ? { body: { removed: "w2" } } : { body: HELD }));
    render(<PolicySettings workspaces={WORKSPACES} />);
    fireEvent.change(await screen.findByLabelText("For"), { target: { value: "w2" } });
    expect(((await screen.findByLabelText("Apps: names")) as HTMLInputElement).value).toBe("slack");
    fireEvent.click(screen.getByText("Remove this policy"));
    await waitFor(() => expect(asked.some((a) => a.method === "DELETE")).toBe(true));
    expect(asked.find((a) => a.method === "DELETE")!.path).toBe("/api/policies/w2");
  });

  it("says what was refused", async () => {
    stand_in((_, method) => (method === "PUT" ? { status: 422, body: { error: 'steps: "comand" is not one' } } : { body: HELD }));
    render(<PolicySettings workspaces={WORKSPACES} />);
    fireEvent.click(await screen.findByText("Save"));
    expect(await screen.findByText(/"comand" is not one/)).toBeTruthy();
  });
});
