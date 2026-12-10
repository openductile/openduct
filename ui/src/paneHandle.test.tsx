// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's window: Input and Output hidden and shown from a handle on their border, the choice kept in this browser;
// and a window that can be enlarged to the page and back, moved by its title bar and sized from its corner.
// @vitest-environment jsdom

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, renderHook, screen } from "@testing-library/react";
import { PaneHandle, usePanes } from "./flow/PaneHandle";
import { Popup } from "./flow/Popup";

beforeEach(() => localStorage.clear());
afterEach(cleanup);

describe("a step's window's panes", () => {
  it("are both shown until hidden, and the choice is kept", () => {
    const first = renderHook(() => usePanes());
    expect(first.result.current[0]).toEqual({ input: true, output: true });
    act(() => first.result.current[1]({ input: false, output: true }));
    expect(first.result.current[0]).toEqual({ input: false, output: true });
    const again = renderHook(() => usePanes());
    expect(again.result.current[0]).toEqual({ input: false, output: true });
  });

  it("have a handle that says what it does and points the way the pane goes", () => {
    const toggled = vi.fn();
    const { rerender } = render(<PaneHandle side="input" shown onToggle={toggled} />);
    fireEvent.click(screen.getByRole("button", { name: "Hide Input" }));
    expect(toggled).toHaveBeenCalledOnce();
    rerender(<PaneHandle side="input" shown={false} onToggle={toggled} />);
    expect(screen.getByRole("button", { name: "Show Input" }).getAttribute("aria-pressed")).toBe("true");
    rerender(<PaneHandle side="output" shown onToggle={toggled} />);
    expect(screen.getByRole("button", { name: "Hide Output" })).toBeTruthy();
  });

  it("shows a hidden pane again with a click", () => {
    const toggled = vi.fn();
    render(<PaneHandle side="output" shown={false} onToggle={toggled} />);
    fireEvent.click(screen.getByRole("button", { name: "Show Output" }), { detail: 1 });
    expect(toggled).toHaveBeenCalledOnce();
  });
});

describe("a window that can be enlarged", () => {
  it("grows to the page and back, and only when asked for", () => {
    const { rerender } = render(
      <Popup label="A step" title={<h3>A step</h3>} onClose={() => undefined} expandable>
        <p>inside</p>
      </Popup>,
    );
    const dialog = screen.getByRole("dialog", { name: "A step" });
    fireEvent.click(screen.getByRole("button", { name: "Make the window as large as the page" }));
    expect(dialog.className).toContain("big");
    fireEvent.click(screen.getByRole("button", { name: "Make the window smaller" }));
    expect(dialog.className).not.toContain("big");
    // Moved by its title bar, sized from its corner.
    fireEvent.pointerDown(screen.getByRole("heading", { name: "A step" }), { clientX: 100, clientY: 100, button: 0, pointerId: 5 });
    fireEvent.pointerMove(screen.getByRole("heading", { name: "A step" }), { clientX: 160, clientY: 130, button: 0, pointerId: 5 });
    fireEvent.pointerUp(screen.getByRole("heading", { name: "A step" }), { clientX: 160, clientY: 130, pointerId: 5 });
    expect(dialog.style.transform).toBe("translate(60px, 30px)");
    const grip = screen.getByRole("separator", { name: "Drag to make the window larger or smaller" });
    fireEvent.pointerDown(grip, { clientX: 0, clientY: 0, button: 0, pointerId: 6 });
    fireEvent.pointerMove(grip, { clientX: 700, clientY: 500, button: 0, pointerId: 6 });
    fireEvent.pointerUp(grip, { clientX: 700, clientY: 500, pointerId: 6 });
    expect([dialog.style.width, dialog.style.height]).toEqual(["700px", "500px"]);
    rerender(
      <Popup label="A step" title={<h3>A step</h3>} onClose={() => undefined}>
        <p>inside</p>
      </Popup>,
    );
    expect(screen.queryByRole("button", { name: /Make the window/ })).toBeNull();
    expect(screen.queryByRole("separator")).toBeNull();
  });
});
