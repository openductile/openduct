// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Credential sharing on the Credentials page, against a stand-in API: who uses each credential; Share offered for
// one's own and the workspace's, not for someone else's personal one nor one shared from elsewhere; a personal one
// made; sharing sent as people and workspaces.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Credentials } from "./Credentials";

type Asked = { path: string; method: string; body: Record<string, unknown> };

const listed = [
  { name: "mine", kind: "bearer", fields: ["token"], updated: 1, personal: true, mine: true, owner: "ada@example.com", people: [], workspaces: [], usable: true },
  { name: "graces", kind: "bearer", fields: ["token"], updated: 1, personal: true, mine: false, owner: "grace@example.com", people: [], workspaces: [], usable: false },
  { name: "shop", kind: "bearer", fields: ["token"], updated: 1, personal: false, mine: false, owner: null, people: [], workspaces: [{ id: "w2", name: "Sales" }], usable: true },
  { name: "billing", kind: "bearer", fields: ["token"], updated: 1, personal: false, mine: false, owner: null, people: [], workspaces: [], shared_from: { id: "w3", name: "Finance" }, usable: true },
];

function stand_in() {
  const asked: Asked[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    const method = init?.method ?? "GET";
    asked.push({ path, method, body: init?.body ? JSON.parse(String(init.body)) : {} });
    let body: unknown = {};
    if (path === "/api/credentials" && method === "GET") body = { credentials: listed };
    if (path === "/api/credential-kinds") body = { kinds: [{ kind: "bearer", label: "Bearer token", fields: [{ name: "token", optional: false, secret: true }], app: null, connect: false, registered: false }] };
    if (path === "/api/workspaces") body = { workspaces: [{ id: "w1", name: "Ops", role: "admin" }, { id: "w2", name: "Sales", role: "editor" }, { id: "w4", name: "Board", role: "viewer" }] };
    return new Response(JSON.stringify(body), { status: method === "POST" ? 201 : 200 });
  });
  return asked;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("credential sharing", () => {
  it("says who uses each, and offers Share only where it may be shared", async () => {
    stand_in();
    render(<Credentials canEdit workspace="w1" />);
    const row = async (name: string) => (await screen.findByText(name)).closest("tr") as HTMLElement;
    expect(within(await row("mine")).getByText("Personal: yours")).toBeTruthy();
    expect(within(await row("mine")).getByText("Share")).toBeTruthy();
    expect(within(await row("graces")).getByText("Personal: grace@example.com")).toBeTruthy();
    expect(within(await row("graces")).queryByText("Share")).toBeNull();
    expect(within(await row("graces")).getByText(/not yours to use/)).toBeTruthy();
    expect(within(await row("shop")).getByText(/Also in Sales/)).toBeTruthy();
    expect(within(await row("billing")).getByText("Shared from Finance")).toBeTruthy();
    expect(within(await row("billing")).queryByText("Change")).toBeNull();
  });

  it("shares a personal one with people and a workspace where the person may change credentials", async () => {
    const asked = stand_in();
    render(<Credentials canEdit workspace="w1" />);
    const row = (await screen.findByText("mine")).closest("tr") as HTMLElement;
    fireEvent.click(within(row).getByText("Share"));
    fireEvent.change(await screen.findByLabelText("People"), { target: { value: "grace@example.com, bob@example.com" } });
    fireEvent.click(await screen.findByText("Sales"));
    expect(screen.queryByText("Board")).toBeNull();
    expect(screen.queryByText("Ops")).toBeNull();
    const form = document.querySelector(".share-form") as HTMLElement;
    fireEvent.click(within(form).getByRole("button", { name: /^Share$/ }));
    await waitFor(() => expect(asked.some((a) => a.method === "PUT")).toBe(true));
    expect(asked.find((a) => a.method === "PUT")).toEqual({
      path: "/api/credentials/mine/sharing",
      method: "PUT",
      body: { people: ["grace@example.com", "bob@example.com"], workspaces: ["w2"] },
    });
  });

  it("adds a personal credential", async () => {
    const asked = stand_in();
    render(<Credentials canEdit workspace="w1" />);
    fireEvent.click(await screen.findByText("Add a credential"));
    await screen.findByText("What is it for?");
    const popup = document.querySelector(".modal-backdrop") as HTMLElement;
    fireEvent.click(within(popup).getByText("Bearer token"));
    fireEvent.change(screen.getByPlaceholderText("model"), { target: { value: "my-key" } });
    fireEvent.click(screen.getByText(/Personal: only you use it/));
    const token = document.querySelector("input[type=password], input[name=token]") as HTMLInputElement;
    fireEvent.change(token, { target: { value: "made-up" } });
    fireEvent.submit(token.closest("form")!);
    await waitFor(() => expect(asked.some((a) => a.method === "POST")).toBe(true));
    expect(asked.find((a) => a.method === "POST")?.body).toMatchObject({ name: "my-key", kind: "bearer", personal: true });
  });
});

describe("outside stores of secrets", () => {
  it("are kinds of their own, and a secret field says it may name one", async () => {
    const { kindLook, fieldLook } = await import("./credentialLook");
    expect(kindLook("hashicorp_vault").name).toBe("HashiCorp Vault");
    expect(fieldLook("hashicorp_vault", "address").placeholder).toBe("https://vault.example.com:8200");
    expect(fieldLook("infisical", "address").hint).toBe("a server of your own");
    expect(fieldLook("aws_secrets_manager", "secret_access_key").label).toBe("Secret access key");
    stand_in();
    render(<Credentials canEdit workspace="w1" />);
    fireEvent.click(await screen.findByText("Add a credential"));
    await screen.findByText("What is it for?");
    fireEvent.click(within(document.querySelector(".modal-backdrop") as HTMLElement).getByText("Bearer token"));
    const token = document.querySelector("input[name=bearer-token]") as HTMLInputElement;
    expect(token.placeholder).toContain("secret://<store>/<path>#<key>");
  });
});
