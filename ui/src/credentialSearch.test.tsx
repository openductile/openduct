// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The kinds of credential, every app's sign-in among them, are too many to scroll: a search above them keeps the
// tiles whose name, words or id hold every word typed, and Enter picks the first one left. A short list has none.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Credentials, tilesFound } from "./Credentials";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const field = (name: string) => ({ name, optional: false, secret: true });
const BUILT_IN = ["bearer", "header", "basic", "query", "headers", "digest", "oauth2", "oauth1", "postgres", "mysql", "sqlserver", "vnc"];
const KINDS = [
  ...BUILT_IN.map((kind) => ({ kind, label: kind, fields: [field("token")] })),
  { kind: "gmail", label: "Sign in with Google", fields: [], app: "gmail", connect: true },
  { kind: "gmail_sorting", label: "Sign in with Google, to sort mail too", fields: [], app: "gmail", connect: true },
];

function stand() {
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    const answers: Record<string, unknown> = { "GET /api/credentials": { credentials: [] }, "GET /api/credential-kinds": { kinds: KINDS } };
    return new Response(JSON.stringify(answers[route] ?? {}), { status: 200 });
  });
}

describe("searching the kinds of credential", () => {
  it("keeps the tiles holding every word, and picks the first with Enter", async () => {
    stand();
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Add a credential"));
    const search = await screen.findByLabelText("Search the kinds of credential");
    fireEvent.change(search, { target: { value: "google sort" } });
    expect(screen.getByText("Sign in with Google, to sort mail too")).toBeTruthy();
    expect(screen.queryByText("Sign in with Google")).toBeNull();
    expect(screen.queryByText("Bearer token")).toBeNull();
    fireEvent.keyDown(search, { key: "Enter" });
    expect(await screen.findByText(/A new gmail_sorting credential/)).toBeTruthy();
  });

  it("says when nothing matches", async () => {
    stand();
    render(<Credentials canEdit />);
    fireEvent.click(await screen.findByText("Add a credential"));
    fireEvent.change(await screen.findByLabelText("Search the kinds of credential"), { target: { value: "plumber" } });
    expect(screen.getByText('Nothing matches "plumber".')).toBeTruthy();
  });

  it("matches a tile's name, words or id, whatever the case", () => {
    const tiles = [
      { id: "gmail", name: "gmail", blurb: "Sign in with Google", family: "call", icon: null },
      { id: "ai", name: "AI model", blurb: "Any model with a chat-completions or messages API", family: "ai", icon: null },
    ];
    expect(tilesFound(tiles, "GMAIL").map((t) => t.id)).toEqual(["gmail"]);
    expect(tilesFound(tiles, "messages api").map((t) => t.id)).toEqual(["ai"]);
    expect(tilesFound(tiles, "  ").map((t) => t.id)).toEqual(["gmail", "ai"]);
  });
});
