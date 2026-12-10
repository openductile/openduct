// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A mapping's value, seen as a formula (ƒ) or as text (Aa), and a mark before it to switch between the two: a view,
// not a change - the value means the same either way. As a formula it shows without its braces; as text its words
// are as written and each field or formula in it is a chip (its braces show while the box is being written in).
// What is typed is read as the view says: a formula, or words. The workflow keeps the braces: a Set step's values are
// all formulas (`{{ "Open " & value.name }}` for text with a field in it), and in a list of text, such as a token's
// claims, text is kept as written (`Open {{ value.name }}`) and a formula alone in its braces.

import { useState } from "react";
import { FormulaEditor, isLong, oneLine } from "./FormulaEditor";
import { Grow } from "./Grow";

export type Kind = "formula" | "text";

/**
 * What is inside a value that is one formula alone, `{{ inside }}`, without the one space each brace is written with;
 * null for anything else (text, or text with formulas in it: anything around the braces makes text, as the engine
 * reads it).
 */
export function formulaInside(value: string): string | null {
  let inside = /^\{\{([\s\S]*)\}\}$/.exec(value)?.[1];
  if (inside === undefined || inside.includes("{{") || inside.includes("}}"))
    return null;
  if (inside.startsWith(" ")) inside = inside.slice(1);
  if (inside.endsWith(" ")) inside = inside.slice(0, -1);
  return inside;
}

/** A formula's parts joined at its top level by `&`, as written (quoted text with its quotes). */
export function joinedParts(formula: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let quoted = false;
  let from = 0;
  for (let i = 0; i < formula.length; i++) {
    const c = formula[i];
    if (quoted) {
      if (c === '"') {
        if (formula[i + 1] === '"') i++;
        else quoted = false;
      }
    } else if (c === '"') quoted = true;
    else if (c === "(" || c === "[" || c === "{") depth++;
    else if (c === ")" || c === "]" || c === "}") depth--;
    else if (
      c === "&" &&
      depth === 0 &&
      formula[i + 1] !== "&" &&
      formula[i - 1] !== "&"
    ) {
      parts.push(formula.slice(from, i));
      from = i + 1;
    }
  }
  parts.push(formula.slice(from));
  return parts.map((p) => p.trim());
}

const QUOTED = /^"((?:[^"]|"")*)"$/;

/** The words of quoted text (`"say ""hi"""` -> `say "hi"`); null when it is not quoted text alone. */
function words(part: string): string | null {
  const m = QUOTED.exec(part);
  return m ? m[1]!.replace(/""/g, '"') : null;
}

/** Whether a formula part is written so that nothing beside it can split it: no space or `&` outside quotes and brackets. */
function whole(part: string): boolean {
  let depth = 0;
  let quoted = false;
  for (let i = 0; i < part.length; i++) {
    const c = part[i]!;
    if (quoted) {
      if (c === '"') {
        if (part[i + 1] === '"') i++;
        else quoted = false;
      }
    } else if (c === '"') quoted = true;
    else if ("([{".includes(c)) depth++;
    else if (")]}".includes(c)) depth--;
    else if (depth === 0 && (/\s/.test(c) || c === "&")) return false;
  }
  return true;
}

/** A part in brackets of its own, `(a + b)`, without them. */
function unwrapped(part: string): string {
  return part.startsWith("(") &&
    part.endsWith(")") &&
    balanced(part.slice(1, -1))
    ? part.slice(1, -1).trim()
    : part;
}

/** Whether every bracket in `text` closes one opened before it, and all are closed. */
function balanced(text: string): boolean {
  let depth = 0;
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (quoted) {
      if (c === '"') {
        if (text[i + 1] === '"') i++;
        else quoted = false;
      }
    } else if (c === '"') quoted = true;
    else if ("([{".includes(c)) depth++;
    else if (")]}".includes(c) && --depth < 0) return false;
  }
  return depth === 0 && !quoted;
}

/**
 * A formula as text: the words of its quoted parts, and each other part as a chip in braces. Null when it cannot be
 * shown so - braces of its own in it would be read as a chip's.
 */
export function asText(formula: string): string | null {
  if (formula.trim() === "") return "";
  if (formula.includes("{{") || formula.includes("}}")) return null;
  return joinedParts(formula)
    .map((part) => words(part) ?? `{{ ${unwrapped(part)} }}`)
    .join("");
}

/** Text as a formula: its words quoted, a quote in them doubled, joined to each chip's formula by `&`. */
export function asFormula(text: string): string {
  const parts = text.split(/(\{\{[\s\S]*?\}\})/).filter((p) => p !== "");
  if (parts.length === 0) return '""';
  return parts
    .map((part) => {
      const f = formulaInside(part)?.trim();
      if (f === undefined) return `"${part.replace(/"/g, '""')}"`;
      return whole(f) ? f : `(${f})`;
    })
    .join(" & ");
}

/** Whether a list's values are all formulas (a Set step's), or text with formulas in braces (a token's claims). */
export type Saved = "formulas" | "text";

/** The formula a saved value means. A Set step's value without braces is a formula as it is. */
export function meaning(value: string, saved: Saved): string {
  const inside = formulaInside(value);
  if (inside !== null) return inside;
  if (saved === "formulas") return value;
  return value === "" ? "" : asFormula(value);
}

/** How a value is first seen: as text when it has quoted words in it, else as a formula. */
export function seenAs(value: string, saved: Saved): Kind {
  const formula = meaning(value, saved);
  if (formula.trim() === "")
    return saved === "text" && value !== "" ? "text" : "formula";
  return joinedParts(formula).some((p) => words(p) !== null) &&
    asText(formula) !== null
    ? "text"
    : "formula";
}

/** What is saved for what is typed, seen one way or the other. */
export function written(typed: string, kind: Kind, saved: Saved): string {
  if (kind === "formula") {
    if (typed.includes("{{") || typed.includes("}}")) return typed;
    return typed.trim() === "" ? "" : `{{ ${typed} }}`;
  }
  if (saved === "text") return typed;
  // A chip still being typed (`Open {{ value.na`): kept as typed until its braces close, so the box does not jump.
  const outside = typed.replace(/\{\{[\s\S]*?\}\}/g, "");
  if (outside.includes("{{") || outside.includes("}}")) return typed;
  return `{{ ${asFormula(typed)} }}`;
}

/** What the box shows of a value, seen one way or the other. */
export function shown(value: string, kind: Kind, saved: Saved): string {
  const formula = meaning(value, saved);
  if (kind === "formula") return formula;
  if (saved === "text" && formulaInside(value) === null) return value;
  return asText(formula) ?? formula;
}

/** The kinds rows were switched to, once row `i` is taken out: those after it move up one. */
export function withoutRow(
  kinds: Record<number, Kind>,
  i: number,
): Record<number, Kind> {
  const out: Record<number, Kind> = {};
  for (const [at, kind] of Object.entries(kinds)) {
    const j = Number(at);
    if (j !== i) out[j > i ? j - 1 : j] = kind;
  }
  return out;
}

/** One mapping's value: its mark, and its box. */
export function MappingValue(props: {
  value: string;
  onChange: (value: string) => void;
  saved: Saved;
  /** The way the row was switched to, if it was. */
  kind?: Kind;
  /** The way the row is seen, said on a switch and on every change, so the view stays while it is written in. */
  onKind: (kind: Kind) => void;
  label: string;
}) {
  const kind = props.kind ?? seenAs(props.value, props.saved);
  const formula = kind === "formula";
  const canText = asText(meaning(props.value, props.saved)) !== null;
  const text = shown(props.value, kind, props.saved);
  // A long formula is one line here, and written in the wide box under the row.
  const [wide, setWide] = useState(false);
  const write = (next: string) => {
    props.onKind(kind);
    props.onChange(written(next, kind, props.saved));
  };
  // The wide box goes beside the value, in the row itself, which gives it a line of its own across the row.
  return (
    <>
      <div className={`mapping-value ${kind}`}>
        <button
          type="button"
          className={`kind-mark ${kind}`}
          disabled={formula && !canText}
          title={
            formula
              ? canText
                ? "A formula. Click to see it as text, its fields in it."
                : "A formula. It has braces of its own, so it can only be seen as a formula."
              : "Text, its fields in it. Click to see it as a formula."
          }
          aria-label={
            formula ? "Formula: see it as text" : "Text: see it as a formula"
          }
          onClick={() => props.onKind(formula ? "text" : "formula")}
        >
          {formula ? "ƒ" : "Aa"}
        </button>
        {formula && (wide || isLong(text)) ? (
          <button
            type="button"
            className={wide ? "formula-line open" : "formula-line"}
            title={oneLine(text)}
            onClick={() => setWide(true)}
          >
            {oneLine(text)}
          </button>
        ) : (
          <Grow
            aria-label={props.label}
            className="code"
            oneLine
            bracesWhileWriting={!formula}
            data-inside={formula ? "" : undefined}
            placeholder={formula ? "Formula, as value.total" : "Text"}
            value={text}
            onChange={write}
          />
        )}
      </div>
      {wide && (
        <FormulaEditor
          label={props.label}
          value={text}
          onChange={write}
          onClose={() => setWide(false)}
        />
      )}
    </>
  );
}
