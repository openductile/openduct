// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's cache marks in the builder: on unless unticked, written as the engine reads it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(cleanup);

const card = (fields: Record<string, unknown>) => {
  const changed = vi.fn();
  const step: Step = { name: "helper", agent: { credential: "model", input: "{{ value.text }}", ...fields } };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const agentOf = (changed: ReturnType<typeof vi.fn>) => (changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>;

const box = () => screen.getByLabelText(/for the model's service to keep in its cache/) as HTMLInputElement;

describe("an agent's cache marks", () => {
  it("are on unless unticked, and cache: off when they are", () => {
    const changed = card({});
    expect(box().checked).toBe(true);
    fireEvent.click(box());
    expect(agentOf(changed).cache).toBe("off");
    cleanup();
    const again = card({ cache: "off" });
    expect(box().checked).toBe(false);
    fireEvent.click(box());
    expect(agentOf(again).cache).toBeUndefined();
  });
});
