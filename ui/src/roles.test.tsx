// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Custom roles on the Members page, against a stand-in API: a workspace's own roles offered beside the three built
// in, given as a custom role; a role made with the permissions ticked; and why a role was not removed.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Members } from "./Members";

type Asked = { path: string; method: string; body: Record<string, unknown> };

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

const builder = { id: "r1", name: "Builder", permissions: ["edit_workflows", "run_workflows"], level: "viewer", members: 1 };

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("custom roles", () => {
  it("are offered beside the built-in roles and given as a custom role", async () => {
    const asked = stand_in((path, method) => {
      if (path.endsWith("/members") && method === "GET")
        return { body: { members: [{ user: "u2", email: "grace@example.com", name: "Grace", role: "viewer", custom_role: "r1", by_groups: true }] } };
      if (path === "/api/roles") return { body: { roles: [builder] } };
      return { body: {} };
    });
    render(<Members workspace="w1" me="u1" />);
    const select = (await screen.findByLabelText("Grace's role")) as HTMLSelectElement;
    await waitFor(() => expect(select.value).toBe("custom:r1"));
    expect(screen.getByText(/from the identity provider's groups/)).toBeTruthy();
    expect(screen.getByText(/Looks, and may build and change workflows, run workflows by hand/)).toBeTruthy();
    fireEvent.change(select, { target: { value: "editor" } });
    await waitFor(() => expect(asked.some((a) => a.method === "PUT")).toBe(true));
    expect(asked.find((a) => a.method === "PUT")).toEqual({ path: "/api/workspaces/w1/members/u2", method: "PUT", body: { role: "editor" } });
  });

  it("is made with the permissions ticked, and says why one was not removed", async () => {
    const asked = stand_in((path, method) => {
      if (path.endsWith("/members")) return { body: { members: [] } };
      if (path === "/api/roles" && method === "GET") return { body: { roles: [builder] } };
      if (method === "DELETE") return { status: 409, body: { error: "someone holds this role: give them another first" } };
      return { status: 201, body: builder };
    });
    render(<Members workspace="w1" me="u1" />);
    fireEvent.click(await screen.findByText("Make a role"));
    fireEvent.change(screen.getByLabelText("Role name"), { target: { value: "Operator" } });
    fireEvent.click(screen.getByText("Build and change workflows"));
    fireEvent.click(screen.getByText("Turn workflows on and off"));
    fireEvent.click(screen.getByText("Save the role"));
    await waitFor(() => expect(asked.some((a) => a.method === "POST")).toBe(true));
    expect(asked.find((a) => a.method === "POST")?.body).toEqual({ name: "Operator", permissions: ["publish_workflows"] });
    fireEvent.click(await screen.findByText("Remove"));
    expect(await screen.findByText("someone holds this role: give them another first")).toBeTruthy();
  });
});
