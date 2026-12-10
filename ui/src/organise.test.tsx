// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Folders and tags on the Workflows and Credentials pages, against a stand-in API: a folder opened, made, renamed
// and deleted; a workflow moved and tagged in one small form; the list narrowed by a tag across every folder; a tag
// the studio would refuse said before anything is sent; and a viewer offered no change.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Workflows } from "./Workflows";
import { Credentials } from "./Credentials";
import { tagProblem, tagsFrom } from "./organiseApi";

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

const LIMITS = { depth: 5, folders: 1000, tags: 20, workspace_tags: 500 };
const FOLDERS = [
  { id: "c", name: "Clients", parent: null, path: "Clients", depth: 1, workflows: 0, folders: 1 },
  { id: "a", name: "Acme", parent: "c", path: "Clients / Acme", depth: 2, workflows: 1, folders: 0 },
];
const WORKFLOWS = [
  { id: "w1", name: "Daily invoices", active: true, trigger: "schedule", updated: 1, folder: "a", folder_path: "Clients / Acme", tags: ["Billing"] },
  { id: "w2", name: "Weekly report", active: false, trigger: "manual", updated: 1, folder: null, folder_path: null, tags: [] },
];

function organised(change = true) {
  return { body: { folders: FOLDERS, tags: [{ tag: "Billing", workflows: 1, credentials: 0 }], change, limits: LIMITS } };
}

describe("folders and tags", () => {
  it("open a folder, show only its workflows, and make a folder in it", async () => {
    const sent = stand_in({
      "GET /api/workflows": { body: { workflows: WORKFLOWS } },
      "GET /api/folders": organised(),
      "POST /api/folders": (body) => ({ status: 201, body: { id: "n", ...(body as object), path: "Clients / New", depth: 2 } }),
    });
    render(<Workflows onOpen={() => undefined} onTemplates={() => undefined} />);
    // At the top: the loose workflow, and Clients as a folder.
    expect(await screen.findByText("Weekly report")).toBeTruthy();
    expect(screen.queryByText("Daily invoices")).toBeNull();
    const here = screen.getByRole("list", { name: "Folders here" });
    fireEvent.click(within(here).getByText("Clients"));
    expect(within(screen.getByRole("list", { name: "Folders here" })).getByText("Acme")).toBeTruthy();
    expect(screen.getByText(/No workflow in this folder yet/)).toBeTruthy();
    fireEvent.click(within(screen.getByRole("list", { name: "Folders here" })).getByText("Acme"));
    expect(await screen.findByText("Daily invoices")).toBeTruthy();
    const trail = screen.getByRole("navigation", { name: "Folder trail" });
    expect(within(trail).getByText("Acme").getAttribute("aria-current")).toBe("page");
    // A new folder in Acme.
    fireEvent.click(screen.getByRole("button", { name: "New folder" }));
    fireEvent.change(screen.getByLabelText("Folder name"), { target: { value: "2026" } });
    fireEvent.click(screen.getByRole("button", { name: "Make" }));
    await waitFor(() => expect(sent.some((s) => s.route === "POST /api/folders")).toBe(true));
    expect(sent.find((s) => s.route === "POST /api/folders")?.body).toEqual({ name: "2026", parent: "a" });
    // Back to the top by the trail.
    fireEvent.click(within(trail).getByText("All workflows"));
    expect(await screen.findByText("Weekly report")).toBeTruthy();
  });

  it("move and tag a workflow in one form, saying a wrong tag before sending", async () => {
    const sent = stand_in({
      "GET /api/workflows": { body: { workflows: WORKFLOWS } },
      "GET /api/folders": organised(),
      "PUT /api/workflows/w2/folder": { body: {} },
      "PUT /api/workflows/w2/tags": (body) => ({ body }),
    });
    render(<Workflows onOpen={() => undefined} onTemplates={() => undefined} />);
    fireEvent.click(await screen.findByRole("button", { name: "Folder and tags of Weekly report" }));
    const form = screen.getByRole("form", { name: "Folder and tags of Weekly report" });
    fireEvent.change(within(form).getByLabelText("Folder"), { target: { value: "a" } });
    const tags = within(form).getByLabelText("Tags");
    fireEvent.change(tags, { target: { value: "reports, a+b" } });
    expect(within(form).getByText(/a\+b: letters, digits/)).toBeTruthy();
    expect((within(form).getByRole("button", { name: "Save" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(tags, { target: { value: "reports,  Billing , reports" } });
    fireEvent.click(within(form).getByRole("button", { name: "Save" }));
    await waitFor(() => expect(sent.some((s) => s.route === "PUT /api/workflows/w2/tags")).toBe(true));
    expect(sent.find((s) => s.route === "PUT /api/workflows/w2/folder")?.body).toEqual({ folder: "a" });
    expect(sent.find((s) => s.route === "PUT /api/workflows/w2/tags")?.body).toEqual({ tags: ["reports", "Billing"] });
  });

  it("narrow the list by a tag across every folder, and delete a folder after asking", async () => {
    const sent = stand_in({
      "GET /api/workflows": { body: { workflows: WORKFLOWS } },
      "GET /api/folders": organised(),
      "DELETE /api/folders/c": { body: { moved_up: { folders: 1, workflows: 0 } } },
    });
    render(<Workflows onOpen={() => undefined} onTemplates={() => undefined} />);
    const filter = await screen.findByRole("group", { name: "Tags" });
    fireEvent.click(within(filter).getByRole("button", { name: /Billing/ }));
    expect(await screen.findByText("Daily invoices")).toBeTruthy();
    expect(screen.queryByText("Weekly report")).toBeNull();
    expect(screen.getByText(/Clients \/ Acme/)).toBeTruthy();
    fireEvent.click(within(filter).getByRole("button", { name: /Billing/ }));
    fireEvent.click(await screen.findByRole("button", { name: "Delete Clients" }));
    expect(screen.getByText(/What is in it goes up a level/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await waitFor(() => expect(sent.some((s) => s.route === "DELETE /api/folders/c")).toBe(true));
  });

  it("offer a viewer no change", async () => {
    stand_in({ "GET /api/workflows": { body: { workflows: WORKFLOWS } }, "GET /api/folders": organised(false) });
    render(<Workflows onOpen={() => undefined} onTemplates={() => undefined} />);
    expect(await screen.findByText("Weekly report")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "New folder" })).toBeNull();
    expect(screen.queryByRole("button", { name: /Folder and tags of/ })).toBeNull();
    expect(screen.queryByRole("button", { name: "Delete Clients" })).toBeNull();
  });

  it("tag a credential and narrow the credentials by a tag", async () => {
    const sent = stand_in({
      "GET /api/credentials": {
        body: { credentials: [
          { name: "stripe-live", kind: "bearer", fields: ["token"], updated: 1, tags: ["Billing"] },
          { name: "slack", kind: "bearer", fields: ["token"], updated: 1, tags: [] },
        ] },
      },
      "GET /api/credential-kinds": { body: { kinds: [] } },
      "PUT /api/credentials/slack/tags": (body) => ({ body }),
    });
    render(<Credentials canEdit={true} />);
    expect(await screen.findByText("slack")).toBeTruthy();
    fireEvent.click(within(screen.getByRole("group", { name: "Tags" })).getByRole("button", { name: "Billing" }));
    expect(screen.queryByText("slack")).toBeNull();
    fireEvent.click(within(screen.getByRole("group", { name: "Tags" })).getByRole("button", { name: "Billing" }));
    fireEvent.click(screen.getByRole("button", { name: "Tags of slack" }));
    fireEvent.change(screen.getByLabelText("Tags of slack"), { target: { value: "chat, alerts" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(sent.some((s) => s.route === "PUT /api/credentials/slack/tags")).toBe(true));
    expect(sent.find((s) => s.route === "PUT /api/credentials/slack/tags")?.body).toEqual({ tags: ["chat", "alerts"] });
  });

  it("read tags as typed", () => {
    expect(tagsFrom(" a ,b,, A, c  d ")).toEqual(["a", "b", "c d"]);
    expect(tagProblem("EU clients")).toBe("");
    expect(tagProblem("x".repeat(41))).toMatch(/at most 40/);
  });
});
