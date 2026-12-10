// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A long formula in a mapping: one line at rest, the wide box under its row when clicked - laid out one part a line,
// only spaces and line breaks changed, coloured - what is typed saved in braces as written, and Escape or a click
// elsewhere closing it while a field picked in INPUT keeps it open.
// @vitest-environment jsdom

import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { isLong, laidOut, oneLine, painted } from "./FormulaEditor";
import { Pairs } from "./Steps";

afterEach(cleanup);

const CATEGORY =
  'If(Or(Find("refund", Lower(value.request)) > 0, Find("invoice", Lower(value.request)) > 0), "Billing", ' +
  'If(Or(Find("password", Lower(value.request)) > 0, Find("sign in", Lower(value.request)) > 0), "Account", "General"))';

const LAID_OUT = [
  'If( Or( Find("refund", Lower(value.request)) > 0,',
  '        Find("invoice", Lower(value.request)) > 0 ),',
  '    "Billing",',
  'If( Or( Find("password", Lower(value.request)) > 0,',
  '        Find("sign in", Lower(value.request)) > 0 ),',
  '    "Account",',
  '    "General" ))',
].join("\n");

describe("a formula laid out", () => {
  it("puts a long call's arguments one a line, and an If in an If's otherwise under it", () => {
    expect(laidOut(CATEGORY)).toBe(LAID_OUT);
  });

  it("comes to the same however it was laid out before", () => {
    expect(laidOut(CATEGORY.replace(/, /g, ",\n      "))).toBe(LAID_OUT);
    expect(laidOut(LAID_OUT)).toBe(LAID_OUT);
  });

  it("leaves a formula that fits on a line as one line", () => {
    expect(laidOut("Round(Value(steps.details.body.size) / 1024, 1)")).toBe(
      "Round(Value(steps.details.body.size) / 1024, 1)",
    );
    expect(laidOut("  value.total  ")).toBe("value.total");
  });

  it("changes nothing inside quotes: commas, brackets and spaces in text stay", () => {
    const f =
      'If(Find("a, (b)  c", Lower(value.request)) > 0, "yes, really (it is)", Concatenate("no", ", ", value.reason, "!"))';
    const out = laidOut(f);
    expect(out).toContain('"a, (b)  c"');
    expect(out).toContain('"yes, really (it is)"');
    expect(out.replace(/\s+/g, "")).toBe(f.replace(/\s+/g, ""));
  });

  it("is left as written when it cannot be read: a bracket not closed, or text not ended", () => {
    for (const f of [
      'If(Or(Find("refund", Lower(value.request)) > 0, Find("invoice", Lower(value.request)) > 0), "Billing"',
      'Find("refund, value.request) > 0 and a long tail to pass the width of a line',
    ]) {
      expect(laidOut(f)).toBe(f);
    }
  });
});

describe("a formula in colour", () => {
  it("marks functions, quoted text, and each bracket with its pair alike", () => {
    expect(painted('If(Or(a), "x")')).toEqual([
      { kind: "fn", s: "If" },
      { kind: "b0", s: "(" },
      { kind: "fn", s: "Or" },
      { kind: "b1", s: "(" },
      { kind: "plain", s: "a" },
      { kind: "b1", s: ")" },
      { kind: "plain", s: ", " },
      { kind: "str", s: '"x"' },
      { kind: "b0", s: ")" },
    ]);
  });

  it("does not take a path for a function", () => {
    expect(painted("value.request").every((p) => p.kind === "plain")).toBe(
      true,
    );
  });
});

describe("a formula at rest", () => {
  it("is long when it has lines or would not fit its box, and shows as one line", () => {
    expect(isLong(CATEGORY)).toBe(true);
    expect(isLong(LAID_OUT)).toBe(true);
    expect(isLong("steps.details.body.id")).toBe(false);
    expect(oneLine(LAID_OUT)).toBe(LAID_OUT.replace(/\s*\n\s*/g, " "));
  });
});

/** A Set step's fields as the step's window edits them, and what it would save. */
function Mapping(props: {
  start: Record<string, string>;
  saved: Record<string, string>[];
}) {
  const [value, setValue] = useState(props.start);
  return (
    <>
      <div className="popup-input">
        <button type="button">value.request</button>
      </div>
      <Pairs
        value={value}
        onChange={(v) => {
          props.saved.push(v);
          setValue(v);
        }}
        keyLabel="Field"
        valueLabel="Value"
        expressions
      />
      <p>elsewhere</p>
    </>
  );
}

const line = () =>
  document.querySelector("button.formula-line") as HTMLButtonElement;
const editor = () =>
  document.querySelector(
    ".formula-editor textarea",
  ) as HTMLTextAreaElement | null;

describe("a long formula in a Set step's window", () => {
  it("is one line at rest, and opens laid out in the wide box with its lines numbered", () => {
    render(
      <Mapping
        start={{ category: `{{ ${CATEGORY} }}`, id: "{{ value.id }}" }}
        saved={[]}
      />,
    );
    expect(line().textContent).toBe(CATEGORY);
    expect(editor()).toBeNull();
    expect(screen.getAllByLabelText("Value")).toHaveLength(1);
    fireEvent.click(line());
    expect(editor()!.value).toBe(LAID_OUT);
    expect(document.querySelector(".fe-gutter")!.textContent).toBe(
      "1\n2\n3\n4\n5\n6\n7",
    );
    expect(editor()!.dataset.inside).toBe("");
  });

  it("saves what is typed in braces, as written", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping start={{ category: `{{ ${CATEGORY} }}` }} saved={saved} />);
    fireEvent.click(line());
    const next = LAID_OUT.replace('"General"', '"Other"');
    fireEvent.change(editor()!, { target: { value: next } });
    expect(saved.at(-1)).toEqual({ category: `{{ ${next} }}` });
    expect(editor()!.value).toBe(next);
  });

  it("closes on Escape and on a click elsewhere, but not on a field picked in INPUT", () => {
    render(<Mapping start={{ category: `{{ ${CATEGORY} }}` }} saved={[]} />);
    fireEvent.click(line());
    fireEvent.keyDown(editor()!, { key: "Escape" });
    expect(editor()).toBeNull();
    fireEvent.click(line());
    fireEvent.mouseDown(screen.getByText("value.request"));
    expect(editor()).not.toBeNull();
    fireEvent.mouseDown(screen.getByText("elsewhere"));
    expect(editor()).toBeNull();
  });
});
