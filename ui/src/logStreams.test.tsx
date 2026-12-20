// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Log streaming's settings, against a stand-in API: the places are listed with how each has done and never their
// secrets; a new one sends what was set; a try says what came of it; a change with no new secret keeps it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { LogStreams } from "./LogStreams";

type Asked = { path: string; method: string; body: Record<string, unknown> };

const SIEM = {
  id: "s1", name: "SIEM", kind: "webhook", on: true, events: ["audit", "runs"], address: "https://siem.example.com/in",
  port: 0, tls: true, ca: false, secret: true, sent: 12, dropped: 0, failed: 1, last_error: "the webhook answered 503",
};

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

describe("log streaming", () => {
  it("lists each place with how it has done", async () => {
    stand_in(() => ({ body: { destinations: [SIEM] } }));
    render(<LogStreams />);
    expect(await screen.findByText("SIEM")).toBeTruthy();
    expect(screen.getByText(/12 sent · 1 not sent/)).toBeTruthy();
    expect(screen.getByText("the webhook answered 503")).toBeTruthy();
  });

  it("adds a syslog server over TLS with what was set", async () => {
    const asked = stand_in((_, method) => (method === "POST" ? { status: 201, body: SIEM } : { body: { destinations: [] } }));
    render(<LogStreams />);
    fireEvent.click(await screen.findByText("Stream to a new place"));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Syslog" } });
    fireEvent.change(screen.getByLabelText("Kind"), { target: { value: "syslog" } });
    fireEvent.change(screen.getByLabelText("Server"), { target: { value: "logs.example.com" } });
    fireEvent.click(screen.getByLabelText("Failed runs"));
    fireEvent.click(screen.getByLabelText("Audit entries"));
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(asked.some((a) => a.method === "POST")).toBe(true));
    const sent = asked.find((a) => a.method === "POST")!;
    expect(sent.path).toBe("/api/log-streams");
    expect(sent.body).toEqual({ name: "Syslog", kind: "syslog", on: true, events: ["failed_runs"], address: "logs.example.com", port: 6514, tls: true });
  });

  it("keeps a secret when none is typed, and says what a try came to", async () => {
    const asked = stand_in((path, method) => {
      if (path.endsWith("/try")) return { status: 502, body: { error: "the webhook answered 503" } };
      if (method === "PUT") return { body: SIEM };
      return { body: { destinations: [SIEM] } };
    });
    render(<LogStreams />);
    fireEvent.click(await screen.findByLabelText("Send a test to SIEM"));
    expect(await screen.findByText(/SIEM: the webhook answered 503/)).toBeTruthy();
    fireEvent.click(screen.getByLabelText("Change SIEM"));
    expect((screen.getByLabelText("Signing secret (optional)") as HTMLInputElement).placeholder).toMatch(/Kept/);
    fireEvent.click(screen.getByText("Save"));
    await waitFor(() => expect(asked.some((a) => a.method === "PUT")).toBe(true));
    const put = asked.find((a) => a.method === "PUT")!;
    expect(put.path).toBe("/api/log-streams/s1");
    expect(put.body).not.toHaveProperty("secret");
    expect(put.body).not.toHaveProperty("port");
  });

  it("says when it is not the installation's admin's to see", async () => {
    stand_in(() => ({ status: 403, body: { error: "log streaming is the installation's admin's to set" } }));
    render(<LogStreams />);
    expect(await screen.findByText(/installation's admin's to set/)).toBeTruthy();
  });
});
