// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A webhook's repeats taken as one in the trigger's window: a sender's preset or a key of one's own, how long it is
// kept, what a call with no key and a failed run's repeat get; and what this node's repeats came to.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { TriggerSettings } from "./Trigger";
import { repeatsOf } from "./WebhookRepeats";
import { RunView } from "./Editor";
import type { Definition, Run, WorkflowRecord } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const seen = {
  since: Date.UTC(2026, 11, 13, 8),
  not_allowed: 0,
  sign_in: 0,
  cooling_off: 0,
  recent: [],
  shut_out: [],
  repeats: { since: Date.UTC(2026, 11, 13, 8), answered_again: 5, in_flight: 2, other_call: 1, without_key: 3, ran_again: 0, keys: 42 },
};

describe("a webhook's repeats taken as one", () => {
  it("sets the key by a sender's preset or one's own, and shows what this node's repeats came to", async () => {
    vi.stubGlobal("fetch", async (path: string) => new Response(JSON.stringify(path.endsWith("/hook") ? seen : {}), { status: 200, headers: { "content-type": "application/json" } }));
    let definition: Definition = { name: "Payments", trigger: { webhook: { token: "made-up-token" } }, steps: [] };
    const record = { id: "w-1", name: "Payments", active: true, version: 1, definition, created: 1, updated: 1, hook: "/hooks/abc" } as WorkflowRecord;
    const shown = () => <TriggerSettings definition={definition} record={record} onChange={(d) => (definition = d)} />;
    const { rerender } = render(shown());
    expect(screen.queryByLabelText("Key")).toBeNull();

    fireEvent.change(screen.getByLabelText("Treat repeats as one"), { target: { value: "stripe" } });
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", idempotency: { key: "{{ value.id }}", keep: "4d" } } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Treat repeats as one"), { target: { value: "header" } });
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", idempotency: { key: '{{ trigger.headers["idempotency-key"] }}' } } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("A call with no key"), { target: { value: "runs" } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("A repeat of a failed run"), { target: { value: "run_again" } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Kept for"), { target: { value: "2h" } });
    expect(definition.trigger).toEqual({
      webhook: { token: "made-up-token", idempotency: { key: '{{ trigger.headers["idempotency-key"] }}', keep: "2h", required: false, failed: "run_again" } },
    });
    rerender(shown());
    // A key of one's own: the select says so.
    fireEvent.change(screen.getByLabelText("Key"), { target: { value: "{{ value.order.number }}" } });
    rerender(shown());
    expect((screen.getByLabelText("Treat repeats as one") as HTMLSelectElement).value).toBe("own");
    // A new token keeps the setting.
    fireEvent.change(screen.getByLabelText("Token"), { target: { value: "another-made-up-token" } });
    expect((definition.trigger as { webhook: Record<string, unknown> }).webhook.idempotency).toEqual({ key: "{{ value.order.number }}", keep: "2h", required: false, failed: "run_again" });

    await waitFor(() => expect(screen.getByText(/5 answered again, 2 while the first still ran, 1 with another call, 3\s+without a key/)).toBeTruthy());
    expect(screen.getByText(/Keys kept now: 42/)).toBeTruthy();
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Treat repeats as one"), { target: { value: "" } });
    expect(definition.trigger).toEqual({ webhook: { token: "another-made-up-token" } });
  });

  it("is not offered beside an answer written as it comes", () => {
    const definition: Definition = { name: "Ask", trigger: { webhook: { stream: "answer" } }, steps: [{ name: "answer", ai: { prompt: "hi" } }] };
    const record = { id: "w-2", name: "Ask", active: true, version: 1, definition, created: 1, updated: 1 } as WorkflowRecord;
    render(<TriggerSettings definition={definition} record={record} onChange={() => undefined} />);
    expect((screen.getByLabelText("Treat repeats as one") as HTMLSelectElement).disabled).toBe(true);
    expect(screen.getByText(/a streamed answer is not given again/)).toBeTruthy();
  });

  it("reads the setting with its defaults, and a run shows its key", () => {
    expect(repeatsOf({ key: "{{ value.id }}" })).toEqual({ key: "{{ value.id }}", required: true, failed: "answer" });
    expect(repeatsOf(undefined)).toBeNull();
    const run = { status: "done", error: null, ms: 12, steps: [], trigger: { trigger: "webhook", idempotency_key: "evt_1" } } as unknown as Run;
    render(<RunView run={run} />);
    expect(screen.getByText("evt_1")).toBeTruthy();
  });
});
