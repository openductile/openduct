// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's guard on its tools' results in the builder: off unless ticked, written as the engine reads it, and rules of
// its own kept until it is unticked.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(cleanup);

const card = (guard: Record<string, unknown>) => {
  const changed = vi.fn();
  const step: Step = { name: "helper", agent: { credential: "model", input: "{{ value.text }}", guard } };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const guardOf = (changed: ReturnType<typeof vi.fn>) =>
  ((changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>).guard as Record<string, unknown>;

const box = () => screen.getByLabelText(/Check each tool's result too/) as HTMLInputElement;

describe("an agent's guard on its tools' results", () => {
  it("is off unless ticked, and true when it is", () => {
    const changed = card({ mask: "personal" });
    expect(box().checked).toBe(false);
    fireEvent.click(box());
    expect(guardOf(changed)).toEqual({ mask: "personal", tool_results: true });
    cleanup();
    const again = card({ mask: "personal", tool_results: true });
    expect(box().checked).toBe(true);
    fireEvent.click(box());
    expect(guardOf(again).tool_results).toBeUndefined();
    expect(guardOf(again).mask).toBe("personal");
  });

  it("shows rules of its own as ticked, saying they are set in YAML", () => {
    card({ mask: "personal", tool_results: { mask: ["email"] } });
    expect(box().checked).toBe(true);
    expect(screen.getByText(/with rules of its own, set in YAML/)).toBeTruthy();
  });
});
