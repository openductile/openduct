// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A webhook's guards in the trigger's window: the addresses it takes calls from, written as a list beside its token,
// and what this node refused.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TriggerSettings } from "./Trigger";
import { addressesOf } from "./WebhookGuards";
import type { Definition, WorkflowRecord } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const refusals = {
  since: Date.UTC(2026, 11, 4, 8),
  not_allowed: 2,
  sign_in: 12,
  cooling_off: 40,
  recent: [{ address: "203.0.113.9", why: "cooling_off", at: Date.UTC(2026, 11, 4, 9) }],
  shut_out: [{ address: "203.0.113.9", seconds: 40 }],
};

describe("a webhook's guards", () => {
  it("lists the addresses it takes calls from, kept beside its token, and shows what this node refused", async () => {
    const asked: string[] = [];
    vi.stubGlobal("fetch", async (path: string) => {
      asked.push(path);
      return new Response(JSON.stringify(path.endsWith("/hook") ? refusals : {}), { status: 200, headers: { "content-type": "application/json" } });
    });
    let definition: Definition = { name: "Orders", trigger: { webhook: { token: "made-up-token" } }, steps: [] };
    const record = { id: "w-1", name: "Orders", active: true, version: 1, definition, created: 1, updated: 1, hook: "/hooks/abc" } as WorkflowRecord;
    const shown = () => <TriggerSettings definition={definition} record={record} onChange={(d) => (definition = d)} />;
    const { rerender } = render(shown());
    fireEvent.change(screen.getByLabelText("Calls only from"), { target: { value: "203.0.113.7, 198.51.100.0/24 2001:db8::/32" } });
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", allow_from: ["203.0.113.7", "198.51.100.0/24", "2001:db8::/32"] } });
    rerender(shown());
    // A new token keeps the list; so does signing in with a credential instead.
    fireEvent.change(screen.getByLabelText("Token"), { target: { value: "another-made-up-token" } });
    expect(definition.trigger).toEqual({ webhook: { token: "another-made-up-token", allow_from: ["203.0.113.7", "198.51.100.0/24", "2001:db8::/32"] } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Callers sign in with"), { target: { value: "credential" } });
    expect(definition.trigger).toEqual({ webhook: { credential: "", allow_from: ["203.0.113.7", "198.51.100.0/24", "2001:db8::/32"] } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Calls only from"), { target: { value: "" } });
    expect(definition.trigger).toEqual({ webhook: { credential: "" } });

    await waitFor(() => expect(screen.getByText(/Shut out now: 203.0.113.9 \(40 s more\)/)).toBeTruthy());
    expect(screen.getByText(/2 from addresses it does not take, 12 failed sign-ins, 40 during a cool-off/)).toBeTruthy();
    expect(asked).toContain("/api/workflows/w-1/hook");
  });

  it("reads a list typed with commas, spaces or lines", () => {
    expect(addressesOf(" 203.0.113.7,198.51.100.0/24\n2001:db8::1 ,, ")).toEqual(["203.0.113.7", "198.51.100.0/24", "2001:db8::1"]);
    expect(addressesOf("")).toEqual([]);
  });
});
