// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's memory in the builder: kept masked unless ticked, written as the engine reads it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

afterEach(cleanup);

const card = (memory: Record<string, unknown>) => {
  const changed = vi.fn();
  const step: Step = { name: "helper", agent: { credential: "model", input: "{{ value.text }}", memory } };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const memoryOf = (changed: ReturnType<typeof vi.fn>) =>
  ((changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>).memory as Record<string, unknown>;

const box = () => screen.getByLabelText(/Keep it as said/) as HTMLInputElement;

describe("an agent's memory, masked or as said", () => {
  it("is masked unless ticked, and masked: false when it is", () => {
    const changed = card({ key: "{{ value.chat }}" });
    expect(box().checked).toBe(false);
    fireEvent.click(box());
    expect(memoryOf(changed)).toEqual({ key: "{{ value.chat }}", masked: false });
    cleanup();
    const again = card({ key: "{{ value.chat }}", masked: false });
    expect(box().checked).toBe(true);
    fireEvent.click(box());
    expect(memoryOf(again).masked).toBeUndefined();
  });
});

describe("an agent's memory looked through by meaning", () => {
  it("is ticked on with its defaults, its embedding model and counts written as the engine reads them, and off again", () => {
    const changed = card({ key: "{{ value.chat }}" });
    fireEvent.click(screen.getByLabelText(/older turns nearest each message, by meaning/));
    expect(memoryOf(changed).by_meaning).toEqual({ embed_with: "", top_k: 3, keep: 100 });
    cleanup();
    const again = card({ key: "{{ value.chat }}", by_meaning: { embed_with: "openai", top_k: 3, keep: 100 } });
    fireEvent.change(screen.getByPlaceholderText("the credential's"), { target: { value: "text-embedding-3-small" } });
    expect(memoryOf(again).by_meaning).toEqual({ embed_with: "openai", embedding_model: "text-embedding-3-small", top_k: 3, keep: 100 });
    fireEvent.change(screen.getByLabelText(/Turns kept to look through/), { target: { value: "200" } });
    expect((memoryOf(again).by_meaning as Record<string, unknown>).keep).toBe(200);
    fireEvent.click(screen.getByLabelText(/older turns nearest each message, by meaning/));
    expect(memoryOf(again).by_meaning).toBeUndefined();
  });
});
