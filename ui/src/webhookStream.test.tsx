// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A webhook's answer as it is written, in the trigger's window: how it is sent and by which step, kept beside its
// token; an agent with a guard never offered.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { TriggerSettings } from "./Trigger";
import { streamOf, streamable } from "./WebhookStream";
import type { Definition, WorkflowRecord } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const STEPS = [
  { name: "look", set: { id: "{{ value.id }}" } },
  { name: "answer", ai: { credential: "model", prompt: "{{ value.q }}" } },
  { name: "helper", agent: { credential: "model", instructions: "Help.", guard: { mask: "personal" } } },
];

describe("a webhook's answer as it is written", () => {
  it("is sent as events or as text, by an AI or agent step without a guard, beside the webhook's token", () => {
    vi.stubGlobal("fetch", async () => new Response("{}", { status: 200, headers: { "content-type": "application/json" } }));
    let definition = { name: "Ask", trigger: { webhook: { token: "made-up-token" } }, steps: STEPS } as unknown as Definition;
    const record = { id: "w-2", name: "Ask", active: true, version: 1, definition, created: 1, updated: 1, hook: "/hooks/def" } as WorkflowRecord;
    const shown = () => <TriggerSettings definition={definition} record={record} onChange={(d) => (definition = d)} />;
    const { rerender } = render(shown());
    fireEvent.change(screen.getByLabelText("Answer as it is written"), { target: { value: "events" } });
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", stream: { step: "answer", as: "events" } } });
    rerender(shown());
    // The guarded agent is not offered.
    const steps = screen.getByLabelText("Written by the step") as HTMLSelectElement;
    expect([...steps.options].map((o) => o.value)).toEqual(["answer"]);
    fireEvent.change(screen.getByLabelText("Answer as it is written"), { target: { value: "text" } });
    expect(definition.trigger).toEqual({ webhook: { token: "made-up-token", stream: { step: "answer", as: "text" } } });
    rerender(shown());
    // A new token keeps it.
    fireEvent.change(screen.getByLabelText("Token"), { target: { value: "another-made-up-token" } });
    expect(definition.trigger).toEqual({ webhook: { token: "another-made-up-token", stream: { step: "answer", as: "text" } } });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Answer as it is written"), { target: { value: "" } });
    expect(definition.trigger).toEqual({ webhook: { token: "another-made-up-token" } });
  });

  it("finds the steps it can stream in branches too, and reads the short form", () => {
    const branched = [{ name: "which", if: { when: "{{ value.n > 1 }}", then: [{ name: "inner", ai: {} }], else: [{ name: "agent", agent: {} }] } }];
    expect(streamable(branched)).toEqual(["inner", "agent"]);
    expect(streamable(STEPS)).toEqual(["answer"]);
    expect(streamOf("answer")).toEqual({ step: "answer", as: "events" });
    expect(streamOf({ step: "answer", as: "text", within: "2m" })).toEqual({ step: "answer", as: "text", within: "2m" });
    expect(streamOf(undefined)).toBeNull();
  });
});
