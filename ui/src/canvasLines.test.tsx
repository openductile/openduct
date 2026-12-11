// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The canvas's lines are seen: the branch and connection lines and their arrowheads at least 3:1 on the canvas's
// ground, light and dark, inside a loop's box too; a step that did not run stays faded, its second line still read -
// all from the studio's own style sheets, read from their files.
// @vitest-environment jsdom

import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { cleanup, render } from "@testing-library/react";
import type { Definition, Run } from "./api";
import { Canvas } from "./flow/Canvas";

afterEach(() => {
  cleanup();
  delete document.documentElement.dataset.theme;
});

class Unmeasured {
  observe() {}
  unobserve() {}
  disconnect() {}
}
(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= Unmeasured;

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

// WCAG 2's contrast ratio, of colours as #rrggbb or [r, g, b].
type Rgb = [number, number, number];
const rgb = (hex: string): Rgb => {
  const h = hex.trim().replace("#", "");
  expect(h).toMatch(/^[0-9a-f]{6}$/i);
  return [0, 2, 4].map((i) => parseInt(h.slice(i, i + 2), 16)) as Rgb;
};
const lum = ([r, g, b]: Rgb) => {
  const lin = (c: number) => ((c /= 255) <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
};
const ratio = (a: Rgb, b: Rgb) => {
  const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
};
/** `top` at `alpha` over `under`. */
const over = (top: Rgb, alpha: number, under: Rgb): Rgb => top.map((c, i) => c * alpha + under[i]! * (1 - alpha)) as Rgb;

/** A variable as the sheets declare it for a theme: the last declaration wins, as on the page. */
function declared(theme: "light" | "dark" | "system dark", name: string): string {
  const selector = theme === "light" ? ":root" : theme === "dark" ? ':root[data-theme="dark"]' : ':root:not([data-theme="light"])';
  let value = "";
  const look = (rules: CSSRuleList, inDark: boolean) => {
    for (const rule of rules) {
      if (rule instanceof CSSMediaRule) look(rule.cssRules, rule.conditionText.includes("prefers-color-scheme: dark"));
      else if (rule instanceof CSSStyleRule && rule.selectorText === selector && inDark === (theme === "system dark")) {
        value = rule.style.getPropertyValue(name).trim() || value;
      }
    }
  };
  for (const sheet of document.styleSheets) look(sheet.cssRules, false);
  // Dark is light's, but for what it changes.
  return value || (theme === "light" ? "" : declared("light", name));
}

const THEMES = ["light", "dark", "system dark"] as const;

describe("the canvas's lines", () => {
  for (const theme of THEMES) {
    it(`are at least 3:1 on the canvas's ground and in a loop's box, ${theme}`, () => {
      const line = rgb(declared(theme, "--flow-edge"));
      const ground = rgb(declared(theme, "--flow-canvas"));
      // A loop's box: its tint at 45% over the ground (.flow-box).
      const box = over(rgb(declared(theme, "--fam-logic-tint")), 0.45, ground);
      expect(ratio(line, ground)).toBeGreaterThanOrEqual(3);
      expect(ratio(line, box)).toBeGreaterThanOrEqual(3);
      // The words on the lines (then, else, for each, + add a step) stay as readable as text: 4.5:1.
      expect(ratio(rgb(declared(theme, "--muted")), ground)).toBeGreaterThanOrEqual(4.5);
    });
  }

  it("are the same in the dark theme chosen in the studio and in the system's", () => {
    for (const name of ["--flow-edge", "--flow-canvas", "--ink", "--panel"]) expect(declared("dark", name)).toBe(declared("system dark", name));
  });

  it("are drawn in --flow-edge, the arrowheads too", () => {
    const definition: Definition = {
      name: "w",
      steps: [
        { name: "first", set: { a: "1" } },
        { name: "pick", if: { when: "{{ true }}", then: [{ name: "yes", set: { b: "2" } }], else: [{ name: "no", set: { c: "3" } }] } },
      ],
    } as Definition;
    const { container } = render(<Canvas definition={definition} run={null} selection={null} onSelect={() => {}} onAdd={() => {}} />);
    const flow = container.querySelector(".canvas .react-flow") as HTMLElement;
    expect(getComputedStyle(flow).getPropertyValue("--xy-edge-stroke").trim()).toBe(declared("light", "--flow-edge"));
    // No colour of its own on an arrowhead: it takes --xy-edge-stroke, as the lines do.
    const heads = [...container.querySelectorAll(".react-flow__arrowhead polyline")] as SVGElement[];
    expect(heads.length).toBeGreaterThan(0);
    for (const head of heads) expect([head.style.stroke, head.style.fill]).toEqual(["", ""]);
  });
});

describe("the canvas's ground", () => {
  const definition: Definition = { name: "w", steps: [{ name: "only", set: { a: "1" } }] } as Definition;

  it("is white in the light theme, with light grey dots, and its steps and End edged a shade darker than --line", () => {
    const white = rgb("#ffffff");
    expect(declared("light", "--flow-canvas")).toBe("#ffffff");
    expect(ratio(rgb(declared("light", "--flow-dot")), white)).toBeLessThan(ratio(rgb(declared("light", "--flow-edge")), white));
    const edge = rgb(declared("light", "--flow-card-line"));
    expect(ratio(edge, white)).toBeGreaterThan(ratio(rgb(declared("light", "--line")), white));
    expect(ratio(edge, white)).toBeGreaterThanOrEqual(1.5);
    const { container } = render(<Canvas definition={definition} run={null} selection={null} onSelect={() => {}} onAdd={() => {}} />);
    for (const part of [".flow-node.trigger", ".react-flow__node-step .flow-node", ".flow-end"]) {
      expect([part, getComputedStyle(container.querySelector(part)!).borderTopColor]).toEqual([part, `rgb(${edge.join(", ")})`]);
    }
  });

  it("stays as it was in the dark theme: near-black, its steps edged with --line", () => {
    for (const theme of ["dark", "system dark"] as const) {
      expect([declared(theme, "--flow-canvas"), declared(theme, "--flow-card-line")]).toEqual(["#101217", "var(--line)"]);
    }
  });
});

describe("a step that did not run", () => {
  const definition: Definition = {
    name: "w",
    steps: [{ name: "pick", if: { when: "{{ true }}", then: [{ name: "yes", set: { b: "2" } }], else: [{ name: "no", set: { c: "3" } }] } }],
  } as Definition;
  const run = { status: "done", error: null, ms: 3, steps: [{ name: "pick", kind: "if", attempts: 1, ms: 1, error: null, result: true }, { name: "yes", kind: "set", attempts: 1, ms: 1, error: null, result: { b: "2" } }] } as unknown as Run;

  for (const theme of THEMES) {
    it(`stays faded, unlike one that ran, and its second line reads at 3:1, ${theme}`, () => {
      if (theme === "dark") document.documentElement.dataset.theme = "dark";
      const { container } = render(<Canvas definition={definition} run={run} selection={null} onSelect={() => {}} onAdd={() => {}} />);
      const ran = container.querySelectorAll(".flow-node.status-done");
      const skipped = container.querySelector(".flow-node.status-unreached") as HTMLElement;
      expect([ran.length, skipped.querySelector("strong")?.textContent]).toEqual([2, "no"]);
      // Faded as a whole, with no mark; a step that ran is whole, with its mark.
      const faded = Number(getComputedStyle(skipped).opacity);
      expect(faded).toBe(0.5);
      expect(getComputedStyle(ran[0]!).opacity).toBe("1");
      expect(skipped.querySelector(".mark")).toBeNull();
      expect(ran[0]!.querySelector(".mark-done")).not.toBeNull();
      // Its second line in ink: the computed colour is the sheet's, then faded with the step over the ground.
      const line = getComputedStyle(skipped.querySelector(".words span")!).color;
      expect(line).toMatch(/^rgb\(/);
      const ink = rgb(declared(theme, "--ink"));
      if (theme !== "system dark") expect(line).toBe(`rgb(${ink.join(", ")})`);
      const ground = rgb(declared(theme, "--flow-canvas"));
      const card = over(rgb(declared(theme, "--panel")), faded, ground);
      expect(ratio(over(ink, faded, ground), card)).toBeGreaterThanOrEqual(3);
      // In grey, as before, it was not.
      expect(ratio(over(rgb(declared(theme, "--muted")), faded, ground), card)).toBeLessThan(3);
    });
  }
});
