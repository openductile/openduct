// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Embedding on the settings page, against a stand-in API: the sites that may frame the studio named and saved, a
// refusal shown as the studio says it, and how the site's server asks for a frame once a site is named.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { EmbedSettings } from "./EmbedSettings";
import { TokenScopes } from "./TokenScopes";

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

const none = { sites: [], minutes: 480, max_sites: 20, max_minutes: 1440 };

describe("embedding", () => {
  it("names the sites that frame the studio, and shows how a site's server asks for a frame", async () => {
    const sent = stand_in({
      "GET /api/embed": { body: none },
      "PUT /api/embed": (body) => {
        const asked = body as { sites: string[]; minutes: number };
        return asked.sites.some((s) => s.startsWith("http:"))
          ? { status: 422, body: { error: "http://portal.example.com: a site on https" } }
          : { body: { ...none, ...asked } };
      },
    });
    render(<EmbedSettings workspace="w1" />);
    const sites = (await screen.findByLabelText("Sites that may frame the studio")) as HTMLTextAreaElement;
    expect(screen.queryByText(/POST \/api\/embed\/sessions/)).toBeNull();
    fireEvent.change(sites, { target: { value: "http://portal.example.com" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("http://portal.example.com: a site on https")).toBeTruthy();
    fireEvent.change(sites, { target: { value: "https://portal.example.com\n\nhttps://intranet.example.com" } });
    fireEvent.change(screen.getByLabelText("Minutes a frame lasts"), { target: { value: "60" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText("Saved.")).toBeTruthy();
    expect(sent.filter((s) => s.route === "PUT /api/embed").pop()?.body).toEqual({
      sites: ["https://portal.example.com", "https://intranet.example.com"],
      minutes: 60,
    });
    expect(screen.getByText(/POST \/api\/embed\/sessions/).textContent).toContain('"site": "https://portal.example.com"');
  });

  it("is a scope of a token: signing members in, never read", () => {
    const changed = vi.fn();
    render(<TokenScopes value={["workflows:read"]} onChange={changed} />);
    const embedding = screen.getByLabelText("Signing members in to frames") as HTMLSelectElement;
    expect(Array.from(embedding.options).map((o) => [o.value, o.text])).toEqual([
      ["", "No"],
      ["change", "Yes"],
    ]);
    fireEvent.change(embedding, { target: { value: "change" } });
    expect(changed).toHaveBeenCalledWith(["workflows:read", "embedding"]);
  });
});
