// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent that makes its whole plan first, in the builder: written as the engine reads it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(cleanup);

const card = (plan?: unknown) => {
  const changed = vi.fn();
  const agent: Record<string, unknown> = { credential: "model", input: "{{ value.text }}", tools: [{ name: "lookup", description: "Looks an order up.", http: { url: "https://shop.example.com" } }] };
  if (plan !== undefined) agent.plan = plan;
  const step: Step = { name: "helper", agent };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const planOf = (changed: ReturnType<typeof vi.fn>) => ((changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>).plan;

describe("an agent that plans first", () => {
  it("is ticked on as plan: true, given its limits, and off again", () => {
    const changed = card();
    fireEvent.click(screen.getByLabelText(/Make the whole plan first/));
    expect(planOf(changed)).toBe(true);
    cleanup();
    const again = card(true);
    fireEvent.change(screen.getByLabelText(/Most calls in a plan/), { target: { value: "4" } });
    expect(planOf(again)).toEqual({ max_steps: 4 });
    cleanup();
    const limited = card({ max_steps: 4 });
    fireEvent.change(screen.getByLabelText(/Most calls in a plan/), { target: { value: "" } });
    expect(planOf(limited)).toBe(true);
    fireEvent.click(screen.getByLabelText(/Make the whole plan first/));
    expect(planOf(limited)).toBeUndefined();
  });
});
