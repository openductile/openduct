// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The side's foot: who is signed in, light or dark, settings and Sign out on one row, folded or not, with a short
// name or a long one - the name gives way (an ellipsis, the whole of it in its tooltip), the buttons never do.
// @vitest-environment jsdom

import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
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

function side(account: string, folded: boolean, onSignOut = () => {}) {
  render(
    <Sidebar
      workspaces={[{ id: "w1", name: "Mine" }]}
      workspace="w1"
      onChoose={() => {}}
      canMake={false}
      onMade={() => {}}
      installationAdmin
      account={account}
      onSignOut={onSignOut}
      page="workflows"
      inWorkflow={false}
      admin
      canEdit
      folded={folded}
      onFold={() => {}}
      onGo={() => {}}
      onNewWorkflow={() => {}}
    />,
  );
  return document.querySelector("nav.side .account") as HTMLElement;
}

describe("the side's foot", () => {
  for (const folded of [false, true]) {
    for (const account of ["Studio Admin", "Studio Administrator for Operations"]) {
      it(`keeps Sign out on its row, reachable, ${folded ? "folded" : "open"}, for ${account}`, () => {
        const signedOut = vi.fn();
        const row = side(account, folded, signedOut);
        // Its parts, in order: who, light or dark, settings, Sign out.
        const buttons = within(row).getAllByRole("button");
        expect(buttons.map((b) => b.getAttribute("aria-label"))).toEqual([expect.stringMatching(/^(Dark|Light)$/), "Settings", "Sign out"]);
        const out = screen.getByRole("button", { name: "Sign out" });
        expect(out.closest(".account")).toBe(row);
        expect(out.hasAttribute("disabled")).toBe(false);
        out.focus();
        expect(document.activeElement).toBe(out);
        fireEvent.click(out);
        expect(signedOut).toHaveBeenCalledOnce();
        // The whole name is said where it is cut short.
        const name = row.querySelector(".name") as HTMLElement;
        expect(name.title).toBe(account);
      });
    }
  }

  it("has room for a name as short as Studio Admin, open, the three buttons whole and at least 24px", () => {
    // jsdom lays nothing out: the room is summed from the sheets' own lengths (16px to the rem, as on the page).
    const px = (value: string) => {
      let total = 0;
      for (const [, sign, n, unit] of value.matchAll(/([+-]?)\s*(\d*\.?\d+)(px|rem)?/g)) total += (sign === "-" ? -1 : 1) * Number(n) * (unit === "rem" ? 16 : 1);
      return total;
    };
    const row = side("Studio Admin", false);
    const shell = document.createElement("div");
    shell.className = "shell";
    document.body.appendChild(shell);
    const nav = getComputedStyle(row.closest("nav.side")!);
    const width = px(getComputedStyle(shell).gridTemplateColumns.split(/\s+/)[0]!);
    expect(width).toBe(216);
    const own = getComputedStyle(row);
    const avatar = getComputedStyle(row.querySelector(".avatar")!);
    const name = getComputedStyle(row.querySelector(".name")!);
    const buttons = within(row).getAllByRole("button").map((b) => getComputedStyle(b));
    const parts = 2 + buttons.length;
    const room =
      width - px(nav.paddingLeft) - px(nav.paddingRight) - 1 /* the side's right edge */ - px(own.paddingLeft) - px(own.paddingRight) -
      px(own.columnGap || "0") * (parts - 1) - px(avatar.width) - px(name.marginLeft) - px(name.marginRight) -
      buttons.reduce((sum, b) => sum + px(b.width), 0);
    // "Studio Admin" is 78px wide at the side's size in Chrome on macOS; before, the name had 56px.
    expect(room).toBeGreaterThanOrEqual(80);
    // The name at the side's own size, that of the pages above it.
    expect(name.fontSize).toBe(getComputedStyle(document.querySelector("nav.side a")!).fontSize);
    for (const b of buttons) expect([px(b.width), px(b.height)].every((n) => n >= 24)).toBe(true);
    shell.remove();
  });

  it("keeps its buttons at least 24px on the folded rail", () => {
    const row = side("Studio Admin", true);
    for (const b of within(row).getAllByRole("button")) {
      const look = getComputedStyle(b);
      expect([look.width, look.height]).toEqual(["26px", "26px"]);
    }
  });

  it("lets the name give way, not the buttons: the row is held to the side's width", () => {
    const row = side("Studio Administrator for Operations", false);
    // As an item of the foot's grid it may be narrower than all it holds (jsdom lays nothing out: the rules are read).
    expect(getComputedStyle(row).minWidth).toBe("0px");
    const name = getComputedStyle(row.querySelector(".name")!);
    expect([name.minWidth, name.overflow, name.textOverflow, name.whiteSpace]).toEqual(["0px", "hidden", "ellipsis", "nowrap"]);
    for (const button of within(row).getAllByRole("button")) expect(getComputedStyle(button).flexShrink).toBe("0");
  });
});
