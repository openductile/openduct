// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A mapping's values seen as a formula (ƒ) or as text (Aa): a formula without its braces, text as words with its
// fields as chips, the mark that switches the view without changing the value, what is saved for what is typed - a
// Set step's values all formulas, a token's claims text as written - and a field clicked in INPUT put in bare where
// the box is the inside of braces.
// @vitest-environment jsdom

import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { asFormula, asText, formulaInside, joinedParts, seenAs, shown, withoutRow, written } from "./MappingValue";
import { Pairs } from "./Steps";
import { withPath } from "./flow/Input";

afterEach(cleanup);

describe("a value that is one formula alone", () => {
  it("is what is inside its braces, without the one space each brace is written with", () => {
    expect(formulaInside("{{ steps.details.body.id }}")).toBe("steps.details.body.id");
    expect(formulaInside("{{a}}")).toBe("a");
    expect(formulaInside("{{ a  }}")).toBe("a ");
    expect(formulaInside("{{ }}")).toBe("");
  });

  it("is not text, nor text with a formula in it - anything around the braces makes text, as the engine reads it", () => {
    for (const v of ["Ready", "Open {{ value.name }}", " {{ value.name }}", "{{ value.name }} ", "{{ value.a }}{{ value.b }}", ""]) {
      expect(formulaInside(v)).toBeNull();
    }
  });
});

describe("a formula's joined parts", () => {
  it("are split at a & outside quotes and brackets", () => {
    expect(joinedParts('"Open " & steps.details.body.name')).toEqual(['"Open "', "steps.details.body.name"]);
    expect(joinedParts('Concatenate(value.a & value.b, "x")')).toEqual(['Concatenate(value.a & value.b, "x")']);
    expect(joinedParts('"a & b" & value.c')).toEqual(['"a & b"', "value.c"]);
    expect(joinedParts('"say ""hi""" & value.c')).toEqual(['"say ""hi"""', "value.c"]);
  });
});

describe("a formula as text, and text as a formula", () => {
  it("shows quoted words as words and every other part as a chip in braces", () => {
    expect(asText('"Open " & steps.details.body.name')).toBe("Open {{ steps.details.body.name }}");
    expect(asText("steps.details.body.id")).toBe("{{ steps.details.body.id }}");
    expect(asText('"Google Drive"')).toBe("Google Drive");
    expect(asText('"Say ""hi"" " & (value.a + 1) & "!"')).toBe('Say "hi" {{ value.a + 1 }}!');
    expect(asText('""')).toBe("");
    expect(asText("")).toBe("");
  });

  it("cannot show a formula with braces of its own as text: they would be read as a chip's", () => {
    expect(asText('"a }}"')).toBeNull();
    expect(asText('"{{ x"')).toBeNull();
  });

  it("quotes text's words, a quote in them doubled, and joins them to each chip by &", () => {
    expect(asFormula("Open {{ steps.details.body.name }}")).toBe('"Open " & steps.details.body.name');
    expect(asFormula("Google Drive")).toBe('"Google Drive"');
    expect(asFormula('Say "hi" {{ value.a + 1 }}!')).toBe('"Say ""hi"" " & (value.a + 1) & "!"');
    expect(asFormula("{{ value.a }}{{ value.b }}")).toBe("value.a & value.b");
    expect(asFormula("{{ Upper(value.a) }}-x")).toBe('Upper(value.a) & "-x"');
    expect(asFormula("")).toBe('""');
  });

  it("goes back and forth without changing a formula written the way text is", () => {
    for (const f of ['"Open " & steps.details.body.name', '"Say ""hi"" " & (value.a + 1) & "!"', '"Google Drive"', 'Upper(value.a) & "-x"']) {
      expect(asFormula(asText(f)!)).toBe(f);
    }
  });
});

describe("how a value is first seen", () => {
  it("in a Set step: as text when it has quoted words at its top, else as a formula", () => {
    expect(seenAs("{{ steps.details.body.id }}", "formulas")).toBe("formula");
    expect(seenAs('{{ "Google Drive" }}', "formulas")).toBe("text");
    expect(seenAs('{{ "Open " & steps.details.body.name }}', "formulas")).toBe("text");
    expect(seenAs('{{ If(value.trashed, "In the bin", "Active") }}', "formulas")).toBe("formula");
    expect(seenAs('{{ "" }}', "formulas")).toBe("text");
    expect(seenAs("", "formulas")).toBe("formula");
  });

  it("in a list of text: text as text, a formula alone as a formula", () => {
    expect(seenAs("Ready", "text")).toBe("text");
    expect(seenAs("Open {{ value.name }}", "text")).toBe("text");
    expect(seenAs("{{ value.id }}", "text")).toBe("formula");
    expect(seenAs("", "text")).toBe("formula");
  });
});

describe("what is saved for what is typed", () => {
  it("as a formula: it in braces, nothing for nothing, and as typed when it has braces of its own", () => {
    for (const saved of ["formulas", "text"] as const) {
      expect(written("value.total * 2", "formula", saved)).toBe("{{ value.total * 2 }}");
      expect(written("", "formula", saved)).toBe("");
      expect(written("{{ value.id }}", "formula", saved)).toBe("{{ value.id }}");
    }
  });

  it("as text in a Set step: the formula that makes it, so the step reads it as text", () => {
    expect(written("Google Drive", "text", "formulas")).toBe('{{ "Google Drive" }}');
    expect(written("Open {{ steps.details.body.name }}", "text", "formulas")).toBe('{{ "Open " & steps.details.body.name }}');
    expect(written("", "text", "formulas")).toBe('{{ "" }}');
  });

  it("as text in a list of text: as typed", () => {
    expect(written("Open {{ value.name }}", "text", "text")).toBe("Open {{ value.name }}");
    expect(written("", "text", "text")).toBe("");
  });

  it("shows again as typed, a space at either end too", () => {
    for (const t of ["value.total", "value.total ", " value.total"]) expect(shown(written(t, "formula", "formulas"), "formula", "formulas")).toBe(t);
    for (const t of ['Say "hi" ', "Open {{ value.name }}", "Total: {{ value.a + 1 }} kg"]) {
      expect(shown(written(t, "text", "formulas"), "text", "formulas")).toBe(t);
    }
  });

  it("keeps a chip still being typed as typed, until its braces close", () => {
    expect(written("Open {{ value.na", "text", "formulas")).toBe("Open {{ value.na");
    expect(shown("Open {{ value.na", "text", "formulas")).toBe("Open {{ value.na");
  });
});

describe("rows switched to a view", () => {
  it("move up one when a row before them is taken out", () => {
    expect(withoutRow({ 0: "text", 2: "formula", 3: "text" }, 2)).toEqual({ 0: "text", 2: "text" });
    expect(withoutRow({ 1: "text" }, 0)).toEqual({ 0: "text" });
  });
});

describe("a field clicked in INPUT", () => {
  it("goes in bare where the box is the inside of braces, wherever the cursor is", () => {
    expect(withPath("", 0, 0, "value.id", false, true).next).toBe("value.id");
    expect(withPath("Upper()", 6, 6, "value.id", false, true)).toEqual({ next: "Upper(value.id)", at: 14 });
  });

  it("goes in its braces into a text box, as a chip", () => {
    expect(withPath("", 0, 0, "value.id", false).next).toBe("{{ value.id }}");
    expect(withPath("Open ", 5, 5, "value.name", false).next).toBe("Open {{ value.name }}");
  });
});

/** A list of names and values as the step's window edits it, and what it would save. */
function Mapping(props: { start: Record<string, string>; saved: Record<string, string>[]; claims?: boolean }) {
  const [value, setValue] = useState(props.start);
  const onChange = (v: Record<string, string>) => {
    props.saved.push(v);
    setValue(v);
  };
  return props.claims ? (
    <Pairs value={value} onChange={onChange} keyLabel="Claim" valueLabel="Value" marked />
  ) : (
    <Pairs value={value} onChange={onChange} keyLabel="Field" valueLabel="Value" expressions />
  );
}

const boxes = () => screen.getAllByLabelText("Value") as HTMLTextAreaElement[];
const box = (i: number) => boxes()[i]!;
const mark = (i: number) => document.querySelectorAll("button.kind-mark")[i]!;
const marks = () => [...document.querySelectorAll("button.kind-mark")].map((b) => b.textContent);

describe("a Set step's fields in its window", () => {
  it("marks each value ƒ or Aa, a formula without its braces and text as its words", () => {
    render(
      <Mapping
        start={{ id: "{{ steps.details.body.id }}", source: '{{ "Google Drive" }}', link: '{{ "Open " & steps.details.body.name }}', note: "" }}
        saved={[]}
      />,
    );
    expect(marks()).toEqual(["ƒ", "Aa", "Aa", "ƒ"]);
    expect(boxes().map((b) => b.value)).toEqual(["steps.details.body.id", "Google Drive", "Open {{ steps.details.body.name }}", ""]);
  });

  it("saves every value as a formula in braces, text typed as text too", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping start={{ total: "", source: "" }} saved={saved} />);
    fireEvent.click(mark(1));
    expect(saved).toEqual([]);
    fireEvent.change(box(0), { target: { value: "value.total * 2" } });
    fireEvent.change(box(1), { target: { value: "Google Drive" } });
    expect(saved.at(-1)).toEqual({ total: "{{ value.total * 2 }}", source: '{{ "Google Drive" }}' });
    expect(marks()).toEqual(["ƒ", "Aa"]);
  });

  it("switches the view when the mark is clicked, the value unchanged", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping start={{ link: '{{ "Open " & value.name }}' }} saved={saved} />);
    expect(box(0).value).toBe("Open {{ value.name }}");
    fireEvent.click(mark(0));
    expect(marks()).toEqual(["ƒ"]);
    expect(box(0).value).toBe('"Open " & value.name');
    fireEvent.click(mark(0));
    expect(box(0).value).toBe("Open {{ value.name }}");
    expect(saved).toEqual([]);
  });

  it("keeps a text row text when it is emptied", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping start={{ source: '{{ "Google Drive" }}' }} saved={saved} />);
    fireEvent.change(box(0), { target: { value: "" } });
    expect(saved.at(-1)).toEqual({ source: '{{ "" }}' });
    expect(marks()).toEqual(["Aa"]);
  });

  it("keeps a chip being typed in text as typed, and saves it once closed", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping start={{ link: '{{ "" }}' }} saved={saved} />);
    fireEvent.change(box(0), { target: { value: "Open {{ value.na" } });
    expect(box(0).value).toBe("Open {{ value.na");
    fireEvent.change(box(0), { target: { value: "Open {{ value.name }}" } });
    expect(saved.at(-1)).toEqual({ link: '{{ "Open " & value.name }}' });
    expect(box(0).value).toBe("Open {{ value.name }}");
    expect(marks()).toEqual(["Aa"]);
  });

  it("marks a formula's box as the inside of braces, so a field clicked in INPUT goes in bare; a text box is not", () => {
    render(<Mapping start={{ id: "{{ value.id }}", source: '{{ "Google Drive" }}' }} saved={[]} />);
    expect(box(0).dataset.inside).toBe("");
    expect(box(1).dataset.inside).toBeUndefined();
  });

  it("takes a row out with the views of the rows after it moved up", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping start={{ a: "{{ value.a }}", b: "", c: "" }} saved={saved} />);
    fireEvent.click(mark(2));
    expect(marks()).toEqual(["ƒ", "ƒ", "Aa"]);
    fireEvent.click(screen.getAllByLabelText("Remove")[1]!);
    expect(saved.at(-1)).toEqual({ a: "{{ value.a }}", c: "" });
    expect(marks()).toEqual(["ƒ", "Aa"]);
  });
});

describe("a token's claims in the step's window", () => {
  it("keep text as written and a formula alone in its braces", () => {
    const saved: Record<string, string>[] = [];
    render(<Mapping claims start={{ sub: "{{ value.id }}", aud: "billing", note: "Order {{ value.id }}" }} saved={saved} />);
    expect(marks()).toEqual(["ƒ", "Aa", "Aa"]);
    expect(boxes().map((b) => b.value)).toEqual(["value.id", "billing", "Order {{ value.id }}"]);
    fireEvent.change(box(1), { target: { value: "billing-api" } });
    expect(saved.at(-1)).toEqual({ sub: "{{ value.id }}", aud: "billing-api", note: "Order {{ value.id }}" });
    fireEvent.change(box(0), { target: { value: "value.user_id" } });
    expect(saved.at(-1)?.sub).toBe("{{ value.user_id }}");
  });
});
