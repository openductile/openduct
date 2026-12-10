// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's window: its arrows go to the step before and after it in the canvas's order - into a branch or a loop and
// out again - and stop, saying so, at the first and the last; Move puts it a place earlier or later in its own list,
// in a branch too, and says where it cannot.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { App } from "./App";
import { readingOrder } from "./flow/layout";
import { stepAt } from "./flow/paths";
import type { Step } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

// The canvas measures what it draws; jsdom has nothing to measure with.
class Unmeasured {
  observe() {}
  unobserve() {}
  disconnect() {}
}
(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= Unmeasured;

const steps: Step[] = [
  { name: "first", set: { a: "{{ 1 }}" } },
  {
    name: "pick",
    if: {
      when: "{{ value.total > 100 }}",
      then: [
        { name: "a1", set: { b: "{{ 2 }}" } },
        { name: "a2", set: { c: "{{ 3 }}" } },
      ],
      else: [{ name: "b1", set: { d: "{{ 4 }}" } }],
    },
  },
  { name: "each", for_each: { items: "{{ value.lines }}", steps: [{ name: "inner", wait: "1s" }] } },
  { name: "last", stop: {} },
];

const workflow = { id: "arrows", active: false, created: 1, updated: 1, hook: "/hooks/arrows", definition: { name: "Arrows", trigger: { webhook: { token: "t0k" } }, steps } };

/** The studio against a stand-in API, on the workflow above; what it saves is kept. */
function studio() {
  const saved: { steps: Step[] }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    const answers: Record<string, unknown> = {
      "GET /api/status": { setup: false },
      "GET /api/session": { account: { id: "u1", email: "admin@example.com", name: "Admin", admin: true }, workspaces: [{ id: "w1", name: "Mine", role: "admin" }], csrf: "tok" },
      "GET /api/credentials": { credentials: [] },
      "GET /api/workflows/arrows": workflow,
      "GET /api/variables": { values: {}, change: false },
    };
    if (route === "PUT /api/workflows/arrows") {
      const definition = JSON.parse(String(init.body)).definition;
      saved.push(definition);
      return new Response(JSON.stringify({ ...workflow, definition }));
    }
    const body = answers[route.split("?")[0]!];
    return new Response(JSON.stringify(body ?? { error: "no such request" }), { status: body ? 200 : 404 });
  });
  history.replaceState(null, "", "/workflows/arrows");
  render(<App />);
  return saved;
}

const windowName = () => screen.getByRole("dialog").getAttribute("aria-label");
const arrow = (label: "Previous step" | "Next step") => within(screen.getByRole("dialog")).getByRole("button", { name: label });

describe("a step's arrows", () => {
  it("follow the canvas's order: into each branch, left first, and into a loop", () => {
    expect(readingOrder(steps).map((at) => stepAt(steps, at)?.name)).toEqual(["first", "pick", "a1", "a2", "b1", "each", "inner", "last"]);
    expect(readingOrder(steps)[3]).toEqual({ list: [1, "then"], index: 1 });
  });

  it("go to the next and the previous step, and stop at the ends, saying so", async () => {
    studio();
    fireEvent.click(await screen.findByText("first"));
    expect(windowName()).toBe("first");
    // At the first step: not taken out of the keyboard's order, only marked, and its tooltip says why.
    const previous = arrow("Previous step");
    expect(previous.getAttribute("aria-disabled")).toBe("true");
    expect(previous.hasAttribute("disabled")).toBe(false);
    expect(previous.title).toBe("This is the first step");
    fireEvent.click(previous);
    expect(windowName()).toBe("first");
    expect(arrow("Next step").title).toBe("Next step: pick");

    const seen: string[] = [];
    for (let i = 0; i < 7; i++) {
      fireEvent.click(arrow("Next step"));
      seen.push(windowName() ?? "");
    }
    expect(seen).toEqual(["pick", "a1", "a2", "b1", "each", "inner", "last"]);
    expect(arrow("Next step").getAttribute("aria-disabled")).toBe("true");
    expect(arrow("Next step").title).toBe("This is the last step");
    fireEvent.click(arrow("Next step"));
    expect(windowName()).toBe("last");
    // Back up: out of the loop, into the else branch.
    fireEvent.click(arrow("Previous step"));
    expect(windowName()).toBe("inner");
    fireEvent.click(arrow("Previous step"));
    fireEvent.click(arrow("Previous step"));
    expect(windowName()).toBe("b1");
    // Going changes nothing in the workflow.
    expect(screen.getByText("All saved")).toBeTruthy();
  });
});

describe("Move", () => {
  const openMove = () => {
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Move" }));
    return screen.getByRole("menu", { name: "Move the step" });
  };

  it("puts a step in a branch a place earlier, the window staying on it", async () => {
    const saved = studio();
    fireEvent.click(await screen.findByText("a2"));
    const menu = openMove();
    const earlier = within(menu).getByRole("menuitem", { name: /Move earlier/ }) as HTMLButtonElement;
    const later = within(menu).getByRole("menuitem", { name: /Move later/ }) as HTMLButtonElement;
    expect(earlier.disabled).toBe(false);
    expect(earlier.textContent).toContain("Before a1");
    expect(later.disabled).toBe(true);
    expect(later.textContent).toContain("It is last in its branch");
    fireEvent.click(earlier);
    expect(screen.queryByRole("menu")).toBeNull();
    expect(windowName()).toBe("a2");
    expect(screen.getByText("Not saved yet")).toBeTruthy();
    // Now first in its branch: it can go later, not earlier; the arrows follow its new place.
    const again = openMove();
    expect((within(again).getByRole("menuitem", { name: /Move earlier/ }) as HTMLButtonElement).disabled).toBe(true);
    expect(again.textContent).toContain("It is first in its branch");
    expect(arrow("Previous step").title).toBe("Previous step: pick");
    expect(arrow("Next step").title).toBe("Next step: a1");
    fireEvent.keyDown(again, { key: "Escape" });
    expect(screen.queryByRole("menu")).toBeNull();
    // Escape closed the menu, not the window.
    expect(windowName()).toBe("a2");
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: /Save/ }));
    await waitFor(() => expect(saved.length).toBe(1));
    const branch = (saved[0]!.steps[1]!.if as { then: Step[]; else: Step[] }).then;
    expect(branch.map((s) => s.name)).toEqual(["a2", "a1"]);
    expect((saved[0]!.steps[1]!.if as { else: Step[] }).else.map((s) => s.name)).toEqual(["b1"]);
  });

  it("puts a step of the workflow a place later", async () => {
    const saved = studio();
    fireEvent.click(await screen.findByText("first"));
    fireEvent.click(within(openMove()).getByRole("menuitem", { name: /Move later/ }));
    expect(windowName()).toBe("first");
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: /Save/ }));
    await waitFor(() => expect(saved.length).toBe(1));
    expect(saved[0]!.steps.map((s) => s.name)).toEqual(["pick", "first", "each", "last"]);
  });

  it("changes nothing for a step alone in its branch, and says why", async () => {
    studio();
    fireEvent.click(await screen.findByText("b1"));
    const menu = openMove();
    for (const item of within(menu).getAllByRole("menuitem")) {
      expect((item as HTMLButtonElement).disabled).toBe(true);
      fireEvent.click(item);
    }
    expect(menu.textContent).toContain("It is first in its branch");
    expect(menu.textContent).toContain("It is last in its branch");
    expect(screen.getByText("All saved")).toBeTruthy();
  });
});
