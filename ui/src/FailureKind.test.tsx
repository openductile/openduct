// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A failed step's request, said plainly beside its error, and Run again asking first when a write may have arrived;
// and the opt-in under a step's "When it fails".
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { FailureKind, confirmTwice } from "./FailureKind";
import { StepCard } from "./Steps";

afterEach(() => {
  cleanup();
  vi.restoreAllMocks();
});

describe("what a failed step's request came to", () => {
  it("is said plainly, a write that may have arrived with its warning", () => {
    render(<FailureKind failure={{ error_kind: "may_have_arrived", error_status: 502, may_send_twice: true }} />);
    expect(screen.getByText(/sent - may have arrived 502: running it again may send it twice/)).toBeTruthy();
    cleanup();
    render(<FailureKind failure={{ error_kind: "not_sent" }} />);
    expect(screen.getByText(/not sent/)).toBeTruthy();
    cleanup();
    // A history that keeps no record values keeps it as a record.
    render(<FailureKind failure={{ error_kind: { kind: "may have arrived" } }} />);
    expect(screen.getByText(/sent - may have arrived/)).toBeTruthy();
    cleanup();
    const { container } = render(<FailureKind failure={{ error_kind: "failed" }} />);
    expect(container.textContent).toBe("");
  });

  it("asks before running again records that may send it twice, and only then", () => {
    const asked = vi.spyOn(window, "confirm").mockReturnValue(false);
    expect(confirmTwice(0)).toBe(true);
    expect(asked).not.toHaveBeenCalled();
    expect(confirmTwice(2)).toBe(false);
    expect(asked.mock.calls[0]![0]).toMatch(/^2 of these failed at a step whose request may have arrived/);
    asked.mockReturnValue(true);
    expect(confirmTwice(1)).toBe(true);
  });

  it("is tried again after it may have arrived only when the step says so", () => {
    const changed = vi.fn();
    const step: Step = { name: "post", retry: { attempts: 3, wait: "10s" }, http: { method: "POST", url: "https://x" } };
    render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
    fireEvent.click(screen.getByText("When it fails"));
    fireEvent.click(screen.getByLabelText(/Try again even if it may have arrived/));
    expect((changed.mock.calls.at(-1)![0] as Step).retry).toEqual({ attempts: 3, wait: "10s", after_may_have_arrived: true });
  });
});
