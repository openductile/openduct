// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The HTTP step on the page: the credentials it offers - OpenDuct's own HTTP kinds and any app's own sign-in, not a
// database's or a mail server's - its pages and batches, its certificate and proxy, and its own kinds of credential
// on the Credentials page; a webhook answered with a file, and its callers signed in with a credential.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Credentials } from "./Credentials";
import { fieldLook, kindLook } from "./credentialLook";
import { CredentialPicker, CredentialsContext, takes } from "./Steps";
import { HttpBatch, HttpPages, HttpWay } from "./StepsHttp";
import { RespondBody } from "./StepsMore";
import { TriggerSettings } from "./Trigger";
import type { Definition, WorkflowRecord } from "./api";

afterEach(cleanup);

describe("the HTTP step", () => {
  it("offers its own kinds and an app's sign-in, not other steps' credentials", () => {
    for (const kind of ["bearer", "header", "basic", "github_oauth", "stripe"]) expect(takes("http", kind)).toBe(true);
    for (const kind of ["postgres", "smtp", "ai", "sftp", "imap"]) expect(takes("http", kind)).toBe(false);
    // Other steps keep their lists.
    expect(takes("postgres", "postgres")).toBe(true);
    expect(takes("mcp", "github_oauth")).toBe(false);
  });

  it("lists an app's credential among those an HTTP step may name", () => {
    const credentials = [
      { name: "desk", kind: "desk_key", fields: ["key"], updated: 1 },
      { name: "shop-db", kind: "postgres", fields: ["url"], updated: 1 },
    ];
    render(
      <CredentialsContext.Provider value={credentials}>
        <CredentialPicker kind="http" value="" onChange={() => {}} optional />
      </CredentialsContext.Provider>,
    );
    expect(screen.getByText("desk (desk_key)")).toBeTruthy();
    expect(screen.queryByText("shop-db (postgres)")).toBeNull();
  });

  it("reads page after page by the next page's address, or by a value that changes", () => {
    let fields: Record<string, unknown> = { url: "https://api.example.com/items" };
    const set = (name: string, value: unknown) => (fields = { ...fields, [name]: value });
    const { rerender } = render(<HttpPages fields={fields} set={set} />);
    const way = screen.getByLabelText("Read page after page");
    fireEvent.change(way, { target: { value: "next" } });
    expect(fields.pages).toEqual({ next: "{{ page.links.next }}" });
    rerender(<HttpPages fields={fields} set={set} />);
    expect(screen.getByText("Next page's address (blank when there is none)")).toBeTruthy();
    fields = { ...fields, pages: { next: "{{ page.links.next }}", items: "{{ page.body.data }}", max: 20 } };
    rerender(<HttpPages fields={fields} set={set} />);
    fireEvent.change(screen.getByLabelText("Read page after page"), { target: { value: "values" } });
    // What reads each page is kept; the way to the next one changes.
    expect(fields.pages).toEqual({ query: { page: "{{ page.number + 1 }}" }, items: "{{ page.body.data }}", max: 20 });
    rerender(<HttpPages fields={fields} set={set} />);
    fireEvent.change(screen.getByLabelText("Read page after page"), { target: { value: "off" } });
    expect(fields.pages).toBeUndefined();
  });

  it("pauses after each batch of requests", () => {
    let fields: Record<string, unknown> = {};
    const set = (name: string, value: unknown) => (fields = { ...fields, [name]: value });
    render(<HttpBatch fields={fields} set={set} />);
    fireEvent.click(screen.getByRole("checkbox"));
    expect(fields.batch).toEqual({ size: 10, wait: "1s" });
  });

  it("offers the step's own kinds of credential, and a person signs in for an OAuth 2.0 one", async () => {
    for (const kind of ["query", "custom", "digest", "oauth2", "oauth1"]) {
      expect(kindLook(kind).name).not.toBe(kind);
      expect(takes("http", kind)).toBe(true);
    }
    expect(fieldLook("oauth2", "grant").options).toEqual(["client_credentials", "authorization_code"]);
    expect(fieldLook("query", "name").label).toBe("Name in the query");
    const sent: { route: string; body: unknown }[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      const route = `${init.method ?? "GET"} ${path}`;
      sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
      const answers: Record<string, unknown> = {
        "GET /api/credentials": { credentials: [{ name: "crm", kind: "oauth2", fields: ["token_url", "client_id"], updated: 1 }] },
        "GET /api/credential-kinds": {
          kinds: [
            {
              kind: "oauth2",
              label: "Any OAuth 2.0 service",
              fields: ["token_url", "client_id", "client_secret", "grant", "access_token", "refresh_token", "expires_at"].map((name) => ({
                name,
                optional: name !== "token_url" && name !== "client_id",
                secret: name.endsWith("secret") || name.endsWith("token"),
              })),
            },
          ],
        },
        "POST /api/oauth/start": { error: "its grant is client_credentials: no one signs in" },
      };
      const status = route === "POST /api/oauth/start" ? 422 : 200;
      return new Response(JSON.stringify(answers[route] ?? {}), { status });
    });
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Sign in"));
    await waitFor(() => expect(sent.some((s) => s.route === "POST /api/oauth/start")).toBe(true));
    expect(sent.find((s) => s.route === "POST /api/oauth/start")?.body).toEqual({ sign_in: "oauth2", name: "crm" });
    expect(await screen.findByText(/no one signs in/)).toBeTruthy();
    // Its form asks for what a person gives, not the tokens OpenDuct keeps itself.
    fireEvent.click(screen.getByText("Change"));
    expect(screen.getByLabelText("How it gets a token")).toBeTruthy();
    expect(screen.queryByLabelText("Access token")).toBeNull();
    vi.unstubAllGlobals();
  });

  it("takes any certificate only when asked, saying plainly it is unsafe, and goes through a proxy", () => {
    let fields: Record<string, unknown> = {};
    const set = (name: string, value: unknown) => (fields = { ...fields, [name]: value });
    const credentials = [
      { name: "office", kind: "basic", fields: ["username", "password"], updated: 1 },
      { name: "api", kind: "bearer", fields: ["token"], updated: 1 },
    ];
    const shown = () => (
      <CredentialsContext.Provider value={credentials}>
        <HttpWay fields={fields} set={set} />
      </CredentialsContext.Provider>
    );
    const { rerender } = render(shown());
    expect(screen.queryByText(/Unsafe/)).toBeNull();
    fireEvent.click(screen.getByRole("checkbox"));
    expect(fields.certificate).toBe("unchecked");
    rerender(shown());
    expect(screen.getByText(/Unsafe: whoever sits between/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Proxy"), { target: { value: "http://proxy.example.com:3128" } });
    expect(fields.proxy).toBe("http://proxy.example.com:3128");
    rerender(shown());
    // Only a user name and password sign in to a proxy.
    expect(screen.queryByText("api")).toBeNull();
    fireEvent.change(screen.getByLabelText("Signed in to it with"), { target: { value: "office" } });
    expect(fields.proxy).toEqual({ url: "http://proxy.example.com:3128", credential: "office" });
  });

  it("answers a webhook with a body or a file, and holds the caller as long as it says", () => {
    // As the step window writes it: each change from the fields as they were drawn.
    let fields: Record<string, unknown> = { status: 200, body: { ok: true } };
    const setBody = (v: unknown) => (fields = JSON.parse(JSON.stringify(v)));
    const shown = () => {
      const drawn = fields;
      return <RespondBody fields={drawn} set={(name, value) => setBody({ ...drawn, [name]: value })} setBody={setBody} />;
    };
    const { rerender } = render(shown());
    fireEvent.change(screen.getByLabelText("Answer with"), { target: { value: "file" } });
    expect(fields).toEqual({ status: 200, file: "{{ steps.convert }}" });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("The caller's browser"), { target: { value: "inline" } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("The caller waits up to"), { target: { value: "2m" } });
    expect(fields).toEqual({ status: 200, file: "{{ steps.convert }}", disposition: "inline", within: "2m" });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Answer with"), { target: { value: "body" } });
    expect(fields).toEqual({ status: 200, body: { ok: true }, within: "2m" });
  });

  it("lets a webhook's callers sign in with a credential of the kinds it checks", () => {
    const credentials = [
      { name: "shop-hook", kind: "basic", fields: ["username", "password"], updated: 1 },
      { name: "id-hook", kind: "jwt", fields: ["secret"], updated: 1 },
      { name: "shop-db", kind: "postgres", fields: ["url"], updated: 1 },
    ];
    let definition: Definition = { name: "Orders", trigger: { webhook: { token: "made-up-token" } }, steps: [] };
    const record = { id: "w-1", name: "Orders", active: true, version: 1, definition, created: 1, updated: 1, hook: "/hooks/abc" } as WorkflowRecord;
    const shown = () => (
      <CredentialsContext.Provider value={credentials}>
        <TriggerSettings definition={definition} record={record} onChange={(d) => (definition = d)} />
      </CredentialsContext.Provider>
    );
    const { rerender } = render(shown());
    expect(screen.getByLabelText("Token")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Callers sign in with"), { target: { value: "credential" } });
    expect(definition.trigger).toEqual({ webhook: { credential: "" } });
    rerender(shown());
    expect(screen.queryByLabelText("Token")).toBeNull();
    expect(screen.getByText("id-hook (Token signing key)")).toBeTruthy();
    expect(screen.queryByText("shop-db (postgres)")).toBeNull();
    fireEvent.change(screen.getByLabelText(/Credential/), { target: { value: "shop-hook" } });
    expect(definition.trigger).toEqual({ webhook: { credential: "shop-hook" } });
    rerender(shown());
    expect(screen.getByText(/-u '<user name>:<password>'/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Callers sign in with"), { target: { value: "token" } });
    expect(definition.trigger).toEqual({ webhook: {} });
    // A token signing key checks webhooks' callers' tokens (and signs in JWT steps), not an HTTP step's requests.
    expect(takes("http", "jwt")).toBe(false);
    expect(fieldLook("jwt", "public_key").label).toBe("Public key");
    // The private key's placeholder is the armour's first line, as it always was (written in two pieces).
    expect(fieldLook("jwt", "private_key").placeholder).toBe("-----BEGIN PRIVATE" + " KEY-----");
    expect(fieldLook("jwt", "issuer").label).toBe("Issuer");
  });
});
