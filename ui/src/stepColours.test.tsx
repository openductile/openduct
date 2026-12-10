// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's window in colour: each part labelled (Input, Set, Output), the output's JSON and the input's fields marked
// by type, a formula in a box shown as a chip, and nothing in them bold - read from the studio's own style sheets.
// @vitest-environment jsdom

import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { Grow, InStepWindow, holdsFormula } from "./Grow";
import { InputPane, typeOf } from "./flow/Input";
import { JsonText, StepOutput } from "./flow/Output";
import { StepCard } from "./Steps";
import type { Definition, Run } from "./api";

afterEach(cleanup);

class Unmeasured {
  observe() {}
  unobserve() {}
  disconnect() {}
}
(globalThis as { ResizeObserver?: unknown }).ResizeObserver ??= Unmeasured;

const run: Run = {
  status: "done",
  error: null,
  ms: 4,
  steps: [
    {
      name: "notify",
      kind: "http",
      attempts: 1,
      ms: 2,
      error: null,
      result: { id: "note_7731", position: 4, urgent: true, error: null, said: "true 12", team: { size: 6, tags: ["a"] } },
    },
  ],
} as Run;

describe("the output's JSON", () => {
  it("marks names, text, numbers and null, true and false, each as itself", () => {
    const { container } = render(
      <pre className="json">
        <JsonText value={run.steps[0]!.result} />
      </pre>,
    );
    const marked = (kind: string) => [...container.querySelectorAll(`.j-${kind}`)].map((e) => e.textContent);
    expect(marked("key")).toEqual(['"id"', '"position"', '"urgent"', '"error"', '"said"', '"team"', '"size"', '"tags"']);
    // A number or a word inside a text is the text's.
    expect(marked("text")).toEqual(['"note_7731"', '"true 12"', '"a"']);
    expect(marked("number")).toEqual(["4", "6"]);
    expect(marked("literal")).toEqual(["true", "null"]);
    // What is drawn is the JSON, letter for letter.
    expect(container.textContent).toBe(JSON.stringify(run.steps[0]!.result, null, 2));
  });

  it("is a step's output in its window", () => {
    const { container } = render(<StepOutput run={run} name="notify" />);
    expect(container.querySelector("pre.json .j-key")?.textContent).toBe('"id"');
  });

  it("shows nothing for a step that gave nothing, and a lone value as itself", () => {
    expect(render(<JsonText value={undefined} />).container.textContent).toBe("");
    cleanup();
    const { container } = render(<JsonText value={-1.5e3} />);
    expect(container.querySelector(".j-number")?.textContent).toBe("-1500");
  });
});

describe("the input's fields", () => {
  it("are marked by type: text, a number, null or true or false, a count", () => {
    expect([typeOf("x"), typeOf(3), typeOf(null), typeOf(false), typeOf({ a: 1 }), typeOf([1])]).toEqual(["text", "number", "literal", "literal", "count", "count"]);
  });

  it("show each sample field's value with its type's mark", () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ values: {}, change: false })));
    const definition: Definition = { name: "w", steps: [{ name: "only", set: { a: "{{ value.id }}" } }] };
    const { container } = render(
      <InputPane
        definition={definition}
        at={{ list: [], index: 0 }}
        step={definition.steps![0]!}
        input={{ id: "A-1", total: 12, vip: true, coupon: null, customer: { name: "Ada" } }}
        run={null}
        box={{ current: null }}
      />,
    );
    const value = (name: string) => [...container.querySelectorAll(".input-field")].find((b) => b.querySelector(".input-name")?.textContent === name)?.querySelector(".input-value");
    expect(value("id")?.className).toContain("is-text");
    expect(value("total")?.className).toContain("is-number");
    expect(value("vip")?.className).toContain("is-literal");
    expect(value("coupon")?.className).toContain("is-literal");
    expect(value("customer")?.className).toContain("is-count");
    expect(screen.getByText("Input").className).toContain("pane-tag");
    vi.unstubAllGlobals();
  });
});

describe("a formula in a box", () => {
  it("is shown as a chip in a step's window, its box marked", () => {
    const { container } = render(
      <InStepWindow.Provider value={true}>
        <Grow value="Order {{ value.id }} for {{ value.name }}" onChange={() => {}} oneLine />
      </InStepWindow.Provider>,
    );
    const box = container.querySelector("textarea")!;
    expect(box.className).toContain("has-formula");
    const drawn = (el: Element) => el.getAttribute("data-text");
    expect([...container.querySelectorAll(".formula-chip")].map(drawn)).toEqual(["{{ value.id }}", "{{ value.name }}"]);
    // The chips' layer is a picture of the box's text, letter for letter: not read out, not clicked, and no words of
    // the label the box is in.
    const layer = container.querySelector(".formula-mirror")!;
    expect(layer.getAttribute("aria-hidden")).toBe("true");
    expect([...layer.querySelectorAll("[data-text]")].map(drawn).join("").replace("​", "")).toBe(box.value);
    expect(layer.textContent).toBe("");
  });

  it("leaves the label it is in its own words", () => {
    render(
      <InStepWindow.Provider value={true}>
        <label>
          Key
          <Grow value="{{ value.email }}" onChange={() => {}} oneLine />
        </label>
      </InStepWindow.Provider>,
    );
    expect((screen.getByLabelText("Key") as HTMLTextAreaElement).value).toBe("{{ value.email }}");
  });

  it("is not a chip when it is not closed, nor outside a step's window", () => {
    expect(holdsFormula("Order {{ value.id")).toBe(false);
    const { container } = render(
      <InStepWindow.Provider value={true}>
        <Grow value="Order {{ value.id" onChange={() => {}} />
      </InStepWindow.Provider>,
    );
    expect(container.querySelector(".formula-chip")).toBeNull();
    expect(container.querySelector("textarea")?.className).not.toContain("has-formula");
    cleanup();
    const outside = render(<Grow value="{{ value.id }}" onChange={() => {}} />);
    expect(outside.container.querySelector(".grow-box, .formula-chip")).toBeNull();
    expect(outside.container.firstElementChild?.tagName).toBe("TEXTAREA");
  });

  it("puts the label Set at the head of a step's settings in its window", () => {
    const step = { name: "tell", http: { method: "POST", url: "https://example.com/{{ value.id }}" } };
    render(
      <InStepWindow.Provider value={true}>
        <StepCard step={step} taken={new Set()} onChange={() => {}} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />
      </InStepWindow.Provider>,
    );
    expect(screen.getByText("Set").className).toContain("pane-tag");
    expect(document.querySelector(".formula-chip")?.getAttribute("data-text")).toBe("{{ value.id }}");
  });
});

describe("nothing in the data or in a box is bold", () => {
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

  it("in the output's JSON, the input's fields and a box with formulas", () => {
    vi.stubGlobal("fetch", async () => new Response(JSON.stringify({ values: {}, change: false })));
    const definition: Definition = { name: "w", steps: [{ name: "notify", http: { url: "{{ value.id }}" } }] };
    const { container } = render(
      <div className="modal popup wide with-input">
        <InputPane
          definition={definition}
          at={{ list: [], index: 0 }}
          step={definition.steps![0]!}
          input={{ id: "A-1", total: 12, vip: true }}
          run={null}
          box={{ current: null }}
        />
        <div className="popup-settings">
          <InStepWindow.Provider value={true}>
            <Grow value="Order {{ value.id }}" onChange={() => {}} oneLine />
          </InStepWindow.Provider>
        </div>
        <section className="popup-output">
          <StepOutput run={run} name="notify" />
        </section>
      </div>,
    );
    const inside = [
      ...container.querySelectorAll(".popup-output pre.json, .popup-output pre.json *"),
      ...container.querySelectorAll(".popup-input .input-fields *"),
      ...container.querySelectorAll(".grow-box, .grow-box *"),
    ];
    expect(container.querySelectorAll(".j-key").length).toBeGreaterThan(0);
    // The sample's three, and how the run started.
    expect(container.querySelectorAll(".input-value").length).toBeGreaterThanOrEqual(3);
    expect(container.querySelectorAll(".formula-chip").length).toBe(1);
    for (const el of inside) {
      const weight = getComputedStyle(el).fontWeight;
      expect([el.className, weight]).toEqual([el.className, "400"]);
    }
    // The sheets are the page's: each kind of value in its own colour (names ink, text green, numbers orange, null
    // blue), and the box's formula in blue on the box's light warm ground.
    const colour = (selector: string) => getComputedStyle(container.querySelector(selector)!).color;
    expect([".j-key", ".j-text", ".j-number", ".j-literal"].map(colour)).toEqual(["rgb(11, 17, 26)", "rgb(18, 134, 74)", "rgb(194, 87, 12)", "rgb(11, 95, 191)"]);
    expect([".input-value.is-text", ".input-value.is-number", ".input-value.is-literal"].map(colour)).toEqual(["rgb(18, 134, 74)", "rgb(194, 87, 12)", "rgb(11, 95, 191)"]);
    expect([colour(".formula-chip"), getComputedStyle(container.querySelector(".formula-mirror")!).backgroundColor]).toEqual(["rgb(11, 95, 191)", "rgb(255, 248, 241)"]);
    vi.unstubAllGlobals();
  });
});

describe("a box holding a formula", () => {
  // WCAG 2's contrast ratio, of colours as rgb(r, g, b).
  const parts = (css: string) => (css.match(/\d+(\.\d+)?/g) ?? []).slice(0, 3).map(Number);
  const lum = (css: string) => {
    const [r, g, b] = parts(css).map((c) => ((c /= 255) <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4)) as [number, number, number];
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const ratio = (a: string, b: string) => {
    const [hi, lo] = [lum(a), lum(b)].sort((x, y) => y - x) as [number, number];
    return (hi + 0.05) / (lo + 0.05);
  };
  const rgb = (hex: string) => `rgb(${[1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)).join(", ")})`;
  /** A variable's value as the sheets set it on the page's root, for the theme in force. */
  const root = (name: string) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

  afterEach(() => delete document.documentElement.dataset.theme);
  beforeAll(async () => {
    // The studio's own style sheets, as above, when this part is run alone.
    if (document.styleSheets.length >= 2) return;
    const fs = (await import(/* @vite-ignore */ `node:${"fs"}`)) as { readFileSync: (file: URL, encoding: "utf8") => string };
    for (const file of ["./styles.css", "./styles-shell.css"]) {
      const el = document.createElement("style");
      el.textContent = fs.readFileSync(new URL(file, import.meta.url), "utf8");
      document.head.appendChild(el);
    }
  });

  for (const theme of ["light", "dark"] as const) {
    it(`is edged in orange on a light warm ground, its formula blue with no box of its own, all read at their ratios, ${theme}`, () => {
      if (theme === "dark") document.documentElement.dataset.theme = "dark";
      const { container } = render(
        <div className="popup-settings">
          <InStepWindow.Provider value={true}>
            <Grow value="Big order from {{ steps.order_summary.customer }}" onChange={() => {}} oneLine />
          </InStepWindow.Provider>
        </div>,
      );
      const chip = getComputedStyle(container.querySelector(".formula-chip")!);
      const plain = getComputedStyle(container.querySelector(".formula-mirror > [data-text]:not(.formula-chip)")!);
      const ground = getComputedStyle(container.querySelector(".formula-mirror")!).backgroundColor;
      const blue = theme === "light" ? "#0b5fbf" : "#7fb2f0";
      expect([chip.color, ground]).toEqual([rgb(blue), rgb(theme === "light" ? "#fff8f1" : "#2a2119")]);
      // The words around it stay ink.
      expect(plain.color).toBe(rgb(root("--ink")));
      // No fill, no edge and no padding of its own: the letters stay exactly where the box puts them.
      expect(["", "rgba(0, 0, 0, 0)", "transparent"]).toContain(chip.backgroundColor);
      expect(chip.boxShadow === "" || /\bnone\b/.test(chip.boxShadow)).toBe(true);
      expect([chip.paddingLeft, chip.marginLeft].map((v) => v || "0px")).toEqual(["0px", "0px"]);
      // Read: the formula at 4.5:1 or more on the box's ground, the words around it too, the box's orange edge 3:1 on
      // the pane around it.
      expect(ratio(chip.color, ground)).toBeGreaterThanOrEqual(4.5);
      expect(ratio(plain.color, ground)).toBeGreaterThanOrEqual(4.5);
      expect(root("--formula-line")).toBe(theme === "light" ? "#d9600f" : "#e07a2e");
      expect(ratio(rgb(root("--formula-line")), rgb(root("--panel")))).toBeGreaterThanOrEqual(3);
      expect(container.querySelector("textarea")!.className).toContain("has-formula");
    });
  }

  it("has the same colours in the dark theme chosen in the studio and in the system's", () => {
    const declared = (selector: string, inDark: boolean) => {
      const found: Record<string, string> = {};
      const look = (rules: CSSRuleList, dark: boolean) => {
        for (const rule of rules) {
          if (rule instanceof CSSMediaRule) look(rule.cssRules, rule.conditionText.includes("prefers-color-scheme: dark"));
          else if (rule instanceof CSSStyleRule && rule.selectorText === selector && dark === inDark) {
            for (const name of ["--formula-line", "--formula-tint", "--formula-ink"]) found[name] = rule.style.getPropertyValue(name).trim() || found[name]!;
          }
        }
      };
      for (const sheet of document.styleSheets) look(sheet.cssRules, false);
      return found;
    };
    expect(declared(':root:not([data-theme="light"])', true)).toEqual(declared(':root[data-theme="dark"]', false));
  });
});
