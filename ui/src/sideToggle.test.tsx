// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The side's show and hide button: open, at the end of the logo's row; folded, under the logo and over Find,
// highlighted; its label and its arrows saying what it does, reached by the keyboard.
// @vitest-environment jsdom

import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { Sidebar } from "./Sidebar";

afterEach(cleanup);

beforeAll(async () => {
  // The studio's own style sheets, read from their files as the page gets them (a test's own CSS import is empty).
  const fs = (await import(/* @vite-ignore */ `node:${"fs"}`)) as { readFileSync: (file: URL, encoding: "utf8") => string };
  for (const file of ["./styles.css", "./styles-shell.css"]) {
    const el = document.createElement("style");
    el.textContent = fs.readFileSync(new URL(file, import.meta.url), "utf8");
    document.head.appendChild(el);
  }
  expect([...document.styleSheets].map((sheet) => sheet.cssRules.length > 100)).toEqual([true, true]);
});

function side(folded: boolean, onFold: (folded: boolean) => void) {
  render(
    <Sidebar
      workspaces={[{ id: "w1", name: "Mine" }]}
      workspace="w1"
      onChoose={() => {}}
      canMake={false}
      onMade={() => {}}
      installationAdmin={false}
      account="Studio Admin"
      onSignOut={() => {}}
      page="workflows"
      inWorkflow={false}
      admin={false}
      canEdit
      folded={folded}
      onFold={onFold}
      onGo={() => {}}
      onNewWorkflow={() => {}}
    />,
  );
  return document.querySelector("nav.side .brand-row") as HTMLElement;
}

describe("the side's show and hide button", () => {
  it("folded, sits under the mark and over Find, highlighted, and shows the side", () => {
    const fold = vi.fn();
    const row = side(true, fold);
    // The logo's row holds the mark alone.
    expect([...row.children].map((c) => c.tagName)).toEqual(["IMG"]);
    const button = screen.getByRole("button", { name: "Show the side menu" });
    expect(button.title).toBe("Show the side menu");
    // Under the mark, right before Find, for contrast.
    expect(button.previousElementSibling).toBe(row);
    expect(button.nextElementSibling).toBe(document.querySelector("nav.side .top"));
    expect(button.nextElementSibling?.querySelector(".find")).toBeTruthy();
    // Find's size and centred on the rail as Find is, kept whole, highlighted in the accent's tint, still ("no bliking").
    const look = getComputedStyle(button);
    expect([look.alignSelf, look.width, look.height, look.flex]).toEqual(["center", "36px", "30px", "0 0 auto"]);
    expect(look.backgroundColor).toMatch(/^color\(srgb [\d. ]+ \/ 0\.1\)$/); // the blue at a tenth
    expect(look.animationName || "none").toBe("none");
    // Its arrows point the way the side opens: right.
    expect(button.querySelector("path")?.getAttribute("d")).toBe("M6 7l5 5-5 5M12 7l5 5-5 5");
    button.focus();
    expect(document.activeElement).toBe(button);
    fireEvent.click(button);
    expect(fold).toHaveBeenCalledWith(false);
  });

  it("folded, leaves the mark alone and centred on the rail's top row", () => {
    const row = side(true, () => {});
    const look = getComputedStyle(row);
    expect(look.justifyContent).toBe("center");
    expect(row.querySelector("button")).toBeNull();
  });

  it("ends the logo's row when the side is open, and hides it", () => {
    const fold = vi.fn();
    const row = side(false, fold);
    const button = screen.getByRole("button", { name: "Hide the side menu" });
    expect(row.lastElementChild).toBe(button);
    expect(row.querySelector(".label svg, .label img")).toBeTruthy();
    expect(getComputedStyle(row).flexDirection).toBe("row");
    expect(button.querySelector("path")?.getAttribute("d")).toBe("M12 7l-5 5 5 5M18 7l-5 5 5 5");
    fireEvent.click(button);
    expect(fold).toHaveBeenCalledWith(true);
  });
});

describe("the workspaces, open side and column", () => {
  type Hands = { onFold?: (f: boolean) => void; onPane?: (shown: boolean) => void; onChoose?: (id: string, path?: string) => void; onGo?: (path: string) => void };
  function side(at: { folded: boolean; narrow?: boolean; pane?: boolean }, hands: Hands = {}) {
    render(
      <Sidebar
        workspaces={[
          { id: "w1", name: "Mine", role: "admin" },
          { id: "w2", name: "Shared", role: "admin" },
        ]}
        workspace="w1"
        onChoose={hands.onChoose ?? (() => {})}
        canMake
        onMade={() => {}}
        onRenamed={() => {}}
        onRemoved={() => {}}
        installationAdmin
        account="Studio Admin"
        page="runs"
        inWorkflow={false}
        admin
        canEdit
        folded={at.folded}
        narrow={at.narrow}
        onFold={hands.onFold ?? (() => {})}
        pane={at.pane ?? false}
        onPane={hands.onPane ?? (() => {})}
        onGo={hands.onGo ?? (() => {})}
        onNewWorkflow={() => {}}
      />,
    );
  }

  it("open on a wide window, are labels - the heading, each one's mark and name, the current one marked - and nothing else", () => {
    side({ folded: false });
    expect(screen.getByRole("button", { name: "Show the workspaces" }).textContent).toBe("Workspaces");
    const mine = screen.getByRole("button", { name: "Mine" });
    const shared = screen.getByRole("button", { name: "Shared" });
    expect([mine.textContent, shared.textContent]).toEqual(["MMine", "SShared"]);
    expect([mine.getAttribute("aria-current"), shared.getAttribute("aria-current")]).toEqual(["true", null]);
    expect(screen.queryByRole("button", { name: "New workspace" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^More for/ })).toBeNull();
    expect(screen.queryByText("All workspaces")).toBeNull();
  });

  it("open on a wide window, clicked anywhere - the heading, a workspace - fold the side and show the column", () => {
    for (const [where, chosen, went] of [
      ["Show the workspaces", null, null],
      ["Mine", null, "/workflows"],
      ["Shared", "w2", null],
    ] as const) {
      const fold = vi.fn();
      const pane = vi.fn();
      const choose = vi.fn();
      const go = vi.fn();
      side({ folded: false }, { onFold: fold, onPane: pane, onChoose: choose, onGo: go });
      fireEvent.click(screen.getByRole("button", { name: where }));
      expect(fold).toHaveBeenCalledWith(true);
      expect(pane).toHaveBeenCalledWith(true);
      if (chosen) expect(choose).toHaveBeenCalledWith(chosen, "/workflows");
      else expect(choose).not.toHaveBeenCalled();
      if (went) expect(go).toHaveBeenCalledWith(went);
      cleanup();
    }
  });

  it("in the column, hold every workspace, made, renamed and deleted there; one clicked opens its workflows", () => {
    const go = vi.fn();
    const choose = vi.fn();
    side({ folded: true, pane: true }, { onGo: go, onChoose: choose });
    const column = screen.getByRole("navigation", { name: "Workspaces column" });
    expect(column.textContent).toContain("Shared");
    expect(screen.getByRole("button", { name: "New workspace" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "More for Mine" })).toBeTruthy();
    // The current one: its workflows, without choosing it again.
    fireEvent.click(screen.getByRole("button", { name: "Mine" }));
    expect(go).toHaveBeenCalledWith("/workflows");
    expect(choose).not.toHaveBeenCalled();
    // Another: chosen, and its workflows.
    fireEvent.click(screen.getByRole("button", { name: "Shared" }));
    expect(choose).toHaveBeenCalledWith("w2", "/workflows");
  });

  it("on a phone, with no column, keep the whole list in the drawer, and fold nothing", () => {
    const fold = vi.fn();
    const pane = vi.fn();
    const choose = vi.fn();
    side({ folded: false, narrow: true }, { onFold: fold, onPane: pane, onChoose: choose });
    expect(screen.getByRole("button", { name: "New workspace" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Shared" }));
    expect(choose).toHaveBeenCalledWith("w2", "/workflows");
    expect(fold).not.toHaveBeenCalled();
    expect(pane).not.toHaveBeenCalled();
  });
});
