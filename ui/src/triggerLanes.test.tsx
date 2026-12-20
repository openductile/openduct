// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Messages that come in bursts in the trigger's window: who sent it, a sender's quick messages gathered with the
// defaults left out, one run at a time per sender - beside a webhook's own settings and an app's.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { TriggerSettings } from "./Trigger";
import { gatherOf } from "./TriggerLanes";
import type { Definition, WorkflowRecord } from "./api";

afterEach(cleanup);

describe("messages that come in bursts", () => {
  it("writes the key, the gathering and one at a time beside the webhook's own settings", () => {
    let definition: Definition = { name: "Desk", trigger: { webhook: { token: "made-up-token" } }, steps: [] };
    const record = { id: "w-1", name: "Desk", active: true, version: 1, definition, created: 1, updated: 1, hook: "/hooks/abc" } as WorkflowRecord;
    const shown = () => <TriggerSettings definition={definition} record={record} onChange={(d) => (definition = d)} />;
    const { rerender } = render(shown());
    fireEvent.click(screen.getByLabelText("Gather quick messages"));
    rerender(shown());
    expect(screen.getByText(/Needed to gather/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Who sent it"), { target: { value: "{{ value.from }}" } });
    rerender(shown());
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", gather: true, key: "{{ value.from }}" } });
    fireEvent.change(screen.getByLabelText("Wait for the next one"), { target: { value: "2s" } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Messages in one run"), { target: { value: "5" } });
    rerender(shown());
    fireEvent.click(screen.getByLabelText("One at a time for each sender"));
    rerender(shown());
    expect(definition.trigger).toEqual({
      webhook: { token: "made-up-token", gather: { wait: "2s", max_events: 5 }, key: "{{ value.from }}", one_at_a_time: true },
    });
    // Back to the defaults: written as true; off: gone, the rest kept.
    fireEvent.change(screen.getByLabelText("Wait for the next one"), { target: { value: "4s" } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Messages in one run"), { target: { value: "20" } });
    rerender(shown());
    expect((definition.trigger as { webhook: Record<string, unknown> }).webhook.gather).toBe(true);
    fireEvent.click(screen.getByLabelText("Gather quick messages"));
    rerender(shown());
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", key: "{{ value.from }}", one_at_a_time: true } });
  });

  it("reads gather as written, and an app's trigger needs no key of its own", () => {
    expect(gatherOf(true)).toEqual({ wait: "4s", most: "30s", max_events: 20 });
    expect(gatherOf({ most: "1m" })).toEqual({ wait: "4s", most: "1m", max_events: 20 });
    expect(gatherOf(undefined)).toBeNull();
    let definition: Definition = { name: "Shop", trigger: { whatsapp: { when: "new_message", credential: "shop" } }, steps: [] };
    const record = { id: "w-2", name: "Shop", active: true, version: 1, definition, created: 1, updated: 1 } as WorkflowRecord;
    const shown = () => <TriggerSettings definition={definition} record={record} onChange={(d) => (definition = d)} />;
    const { rerender } = render(shown());
    fireEvent.click(screen.getByLabelText("Gather quick messages"));
    rerender(shown());
    expect(screen.queryByText(/Needed to gather/)).toBeNull();
    expect(definition.trigger).toEqual({ whatsapp: { when: "new_message", credential: "shop", gather: true } });
  });
});
