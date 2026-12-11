// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A JSON editor: line numbers, keys, text, numbers and formulas ({{ ... }}) each in their own colour, Tab indents
// (Shift+Tab takes it back), Enter keeps the line's indent and opens a level after { or [, a closing bracket typed on
// an empty line steps back a level. Where it does not read as JSON, the line is marked and the reason given with its
// line and column; Format lays it out. Long lines wrap, each number standing at the top of its line.
//
// It is a textarea over a coloured copy of its text: the copy lays out exactly as the textarea does, so the colours
// sit under the letters typed, and the textarea is what is focused, read and written, as any text box is.

import { useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";

const TOKEN = /("(?:\\.|[^"\\])*"?)(\s*:)?|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)|\b(true|false|null)\b|([{}[\],:])/g;
const FORMULA = /(\{\{[\s\S]*?\}\})/;

/** A string's text, its formulas in their own colour. */
function stringParts(text: string, kind: string, key: string): ReactNode[] {
  return text.split(FORMULA).map((part, i) =>
    part === "" ? null : (
      <span key={`${key}-${i}`} className={i % 2 === 1 ? "je-formula" : kind}>
        {part}
      </span>
    ),
  );
}

/** One line, coloured. JSON strings do not run over lines, so each line is read alone. */
function colour(line: string, row: number): ReactNode[] {
  const out: ReactNode[] = [];
  let last = 0;
  for (const m of line.matchAll(TOKEN)) {
    const at = m.index ?? 0;
    if (at > last) out.push(line.slice(last, at));
    const key = `${row}-${at}`;
    if (m[1] !== undefined) {
      out.push(...stringParts(m[1], m[2] !== undefined ? "je-key" : "je-string", key));
      if (m[2] !== undefined) out.push(<span key={`${key}-c`} className="je-punct">{m[2]}</span>);
    } else if (m[3] !== undefined) out.push(<span key={key} className="je-number">{m[3]}</span>);
    else if (m[4] !== undefined) out.push(<span key={key} className="je-word">{m[4]}</span>);
    else out.push(<span key={key} className="je-punct">{m[5]}</span>);
    last = at + m[0].length;
  }
  if (last < line.length) out.push(line.slice(last));
  return out;
}

/** Where JSON.parse stopped, as a line and column counted from 1, and its reason without the engine's wording. */
export function whereBad(text: string): { line: number; column: number; why: string } | null {
  try {
    JSON.parse(text);
    return null;
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    const lc = /line (\d+) column (\d+)/.exec(message);
    const pos = /position (\d+)/.exec(message);
    let line = text.split("\n").length;
    let column = 1;
    if (lc) {
      line = Number(lc[1]);
      column = Number(lc[2]);
    } else if (pos) {
      const before = text.slice(0, Number(pos[1]));
      line = before.split("\n").length;
      column = before.length - before.lastIndexOf("\n");
    }
    const why =
      text.trim() === ""
        ? "Empty: write a value, {} for none"
        : message
            .replace(/^JSON\.parse: /, "")
            .replace(/ in JSON at position \d+.*$/, "")
            .replace(/ at line \d+ column \d+ of the JSON data$/, "")
            .replace(/^Unexpected end of JSON input$/, "It stops before it is finished")
            .replace(/^Unexpected token '?(.)'?,.*$/, "Unexpected $1");
    return { line, column, why };
  }
}

/** Writes `text` over the selection as typing would, so Undo takes it back. */
function write(box: HTMLTextAreaElement, text: string, from = box.selectionStart, to = box.selectionEnd) {
  box.setSelectionRange(from, to);
  if (typeof document.execCommand === "function" && document.execCommand("insertText", false, text)) return;
  const next = box.value.slice(0, from) + text + box.value.slice(to);
  Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")?.set?.call(box, next);
  box.dispatchEvent(new Event("input", { bubbles: true }));
  box.setSelectionRange(from + text.length, from + text.length);
}

const INDENT = "  ";

export function JsonEditor(props: {
  label: string;
  value: string;
  onChange: (text: string) => void;
  /** Shown under it when set; otherwise where it does not read as JSON. */
  note?: ReactNode;
}) {
  const id = useId();
  const box = useRef<HTMLTextAreaElement>(null);
  const [escaped, setEscaped] = useState(false);
  const lines = useMemo(() => props.value.split("\n"), [props.value]);
  const bad = useMemo(() => whereBad(props.value), [props.value]);
  let pretty = "";
  if (!bad) pretty = JSON.stringify(JSON.parse(props.value), null, 2);

  const keyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    const el = e.currentTarget;
    const { selectionStart: from, selectionEnd: to, value } = el;
    const lineStart = value.lastIndexOf("\n", from - 1) + 1;
    const indent = /^[ \t]*/.exec(value.slice(lineStart))?.[0] ?? "";
    // Escape, then Tab, leaves the editor, as Tab alone would anywhere else.
    if (e.key === "Escape") {
      setEscaped(true);
      return;
    }
    if (e.key === "Tab" && !escaped && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      const blockEnd = value.indexOf("\n", to - (to > from && value[to - 1] === "\n" ? 1 : 0));
      const end = blockEnd === -1 ? value.length : blockEnd;
      if (from === to && !e.shiftKey) return write(el, INDENT);
      const block = value.slice(lineStart, end);
      const moved = block
        .split("\n")
        .map((l) => (e.shiftKey ? l.replace(/^ {1,2}/, "") : INDENT + l))
        .join("\n");
      write(el, moved, lineStart, end);
      el.setSelectionRange(lineStart, lineStart + moved.length);
      return;
    }
    setEscaped(false);
    if (e.key === "Enter" && !e.shiftKey && !e.altKey && !e.ctrlKey && !e.metaKey) {
      e.preventDefault();
      const before = value.slice(0, from).trimEnd().slice(-1);
      const after = value.slice(to).trimStart()[0];
      const opens = before === "{" || before === "[";
      const closes = (before === "{" && after === "}") || (before === "[" && after === "]");
      if (opens && closes) {
        write(el, `\n${indent}${INDENT}\n${indent}`);
        const at = from + 1 + indent.length + INDENT.length;
        el.setSelectionRange(at, at);
      } else write(el, `\n${indent}${opens ? INDENT : ""}`);
      return;
    }
    if ((e.key === "}" || e.key === "]") && from === to && value.slice(lineStart, from).trim() === "" && indent.length >= 2) {
      e.preventDefault();
      write(el, indent.slice(0, -2) + e.key, lineStart, from);
    }
  };

  return (
    <div className="json-editor">
      <div className="je-head">
        <label htmlFor={id}>{props.label}</label>
        {!bad && pretty !== props.value && (
          <button type="button" className="link je-format" onClick={() => props.onChange(pretty)}>
            Format
          </button>
        )}
      </div>
      <div className={bad ? "je-box je-bad" : "je-box"} onClick={(e) => e.target === e.currentTarget && box.current?.focus()}>
        <div className="je-body">
          <div className="je-layer" aria-hidden="true">
            {lines.map((line, i) => (
              <div key={i} className={bad && bad.line === i + 1 ? "je-line je-here" : "je-line"}>
                <span className="je-num">{i + 1}</span>
                <span className="je-text">{line === "" ? "\u200b" : colour(line, i)}</span>
              </div>
            ))}
          </div>
          <textarea
            ref={box}
            id={id}
            className="je-input"
            value={props.value}
            spellCheck={false}
            autoCapitalize="off"
            autoComplete="off"
            aria-invalid={bad ? true : undefined}
            onChange={(e) => props.onChange(e.target.value)}
            onKeyDown={keyDown}
          />
        </div>
      </div>
      {props.note ??
        (bad && (
          <span className="error je-why">
            Line {bad.line}, column {bad.column}: {bad.why}
          </span>
        ))}
    </div>
  );
}
