// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An AI model's credential, against a stand-in API: the service chosen fills in its address and its shape, and how
// its thinking is turned off (`no_thinking`) is one of its API settings, named in plain words, not a field of its own.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Credentials } from "./Credentials";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("an AI model's credential", () => {
  it("keeps how thinking is turned off among its API settings, and sends it when it is set", async () => {
    const sent: { route: string; body: unknown }[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      const route = `${init.method ?? "GET"} ${path}`;
      sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
      const fields = ["base_url", "api_key", "api", "key_header", "headers", "provider", "no_thinking", "model", "embedding_model"];
      const answers: Record<string, unknown> = {
        "GET /api/credentials": { credentials: [] },
        "GET /api/credential-kinds": {
          kinds: [{ kind: "ai", label: "A model's API", fields: fields.map((name) => ({ name, optional: name !== "base_url", secret: name === "api_key" })) }],
        },
        "POST /api/credentials": { name: "local", kind: "ai", fields: [], updated: 1 },
      };
      return new Response(JSON.stringify(answers[route] ?? {}), { status: route.startsWith("POST") ? 201 : 200 });
    });
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Add a credential"));
    fireEvent.click(await screen.findByText("AI model"));
    fireEvent.click(screen.getByText("Ollama, on this machine"));
    expect(screen.queryByLabelText("no_thinking")).toBeNull();
    const off = screen.getByLabelText("Turn thinking off with") as HTMLInputElement;
    expect(off.closest("details.advanced")).toBeTruthy();
    expect(off.value).toBe("");
    fireEvent.change(screen.getByLabelText(/Name/), { target: { value: "local" } });
    fireEvent.change(off, { target: { value: "enable_thinking" } });
    fireEvent.click(screen.getByText("Keep it"));
    await waitFor(() => expect(sent.some((s) => s.route === "POST /api/credentials")).toBe(true));
    expect((sent.find((s) => s.route === "POST /api/credentials")?.body as { fields: Record<string, string> }).fields).toMatchObject({
      provider: "ollama",
      api: "chat_completions",
      no_thinking: "enable_thinking",
    });
  });
});
