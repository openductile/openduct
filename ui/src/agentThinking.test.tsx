// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's thinking in the builder: off unless chosen, written as the engine reads it, and a way it does not list kept.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(cleanup);

const card = (thinking?: unknown) => {
  const changed = vi.fn();
  const step: Step = { name: "helper", agent: { credential: "model", input: "{{ value.text }}", ...(thinking === undefined ? {} : { thinking }) } };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const agentOf = (changed: ReturnType<typeof vi.fn>) => (changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>;

describe("an agent's thinking", () => {
  it("is off unless chosen, and true or a named way when it is", () => {
    let changed = card();
    const select = () => screen.getByLabelText("Thinking") as HTMLSelectElement;
    expect(select().value).toBe("");
    fireEvent.change(select(), { target: { value: "true" } });
    expect(agentOf(changed).thinking).toBe(true);
    fireEvent.change(select(), { target: { value: "adaptive" } });
    expect(agentOf(changed).thinking).toBe("adaptive");
    cleanup();
    changed = card(true);
    expect(select().value).toBe("true");
    fireEvent.change(select(), { target: { value: "" } });
    expect(agentOf(changed).thinking).toBeUndefined();
  });

  it("keeps a way of the service's own that it does not list", () => {
    card("between_tools");
    expect((screen.getByLabelText("Thinking") as HTMLSelectElement).value).toBe("between_tools");
  });
});
