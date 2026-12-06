// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What Ask AI, the AI steps and an agent share beyond their model, in the builder: the run's files given to the model,
// and fallback models asked in turn.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { fresh, StepCard } from "./Steps";
import { fallbackRows } from "./StepsModelMore";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const card = (step: Step) => {
  const changed = vi.fn();
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const last = (changed: ReturnType<typeof vi.fn>) => changed.mock.calls.at(-1)![0] as Step;

describe("files and fallback models", () => {
  it("reads a fallback written as a name, a record or a list", () => {
    expect(fallbackRows("backup")).toEqual([{ credential: "backup" }]);
    expect(fallbackRows({ credential: "b", model: "small-1" })).toEqual([{ credential: "b", model: "small-1" }]);
    expect(fallbackRows(["a", { credential: "b" }])).toEqual([{ credential: "a" }, { credential: "b", model: undefined }]);
    expect(fallbackRows(undefined)).toEqual([]);
  });

  it("gives Ask AI the run's files and a fallback model", () => {
    const changed = card(fresh("ai", new Set()));
    fireEvent.change(screen.getByLabelText(/Files for the model/), { target: { value: "{{ value.photo }}" } });
    expect((last(changed).ai as { files?: string }).files).toBe("{{ value.photo }}");
    fireEvent.click(screen.getByText("+ Fallback model"));
    expect((last(changed).ai as { fallback?: unknown }).fallback).toEqual([{ credential: "" }]);
  });

  it("offers files to extract and an agent, but not to summarise, which works on text", () => {
    card(fresh("extract", new Set()));
    expect(screen.getByLabelText(/Files for the model/)).toBeTruthy();
    cleanup();
    card(fresh("summarise", new Set()));
    expect(screen.queryByLabelText(/Files for the model/)).toBeNull();
    cleanup();
    const changed = card(fresh("agent", new Set()));
    fireEvent.change(screen.getByLabelText(/Files for the model/), { target: { value: "{{ value.scan }}" } });
    expect((last(changed).agent as { files?: string }).files).toBe("{{ value.scan }}");
  });
});
