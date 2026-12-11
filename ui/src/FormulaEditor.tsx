// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A long formula, written in a box across the step's pane: numbered lines, laid out one part a line as it is opened -
// the arguments of a call too long for a line each on its own, an If in the otherwise of an If under it - and its
// functions, text and brackets in colour (a bracket and its pair in the same colour). Only spaces and line breaks are
// laid out; what is typed is saved as written. Escape or a click elsewhere closes it; a field clicked in INPUT goes in.

import { useEffect, useRef, useState, type ReactNode } from "react";

type Part =
  | { t: "text"; s: string }
  | { t: "str"; s: string }
  | { t: "group"; open: string; close: string; items: Part[][] };

const CLOSER: Record<string, string> = { "(": ")", "[": "]", "{": "}" };

/** A formula's parts: text, quoted text, and bracketed groups of comma-separated items; null when it cannot be read so. */
function parse(src: string): Part[] | null {
  let i = 0;
  const items = (closer: string | null): Part[][] | null => {
    const out: Part[][] = [[]];
    let text = "";
    const flush = () => {
      if (text) out[out.length - 1]!.push({ t: "text", s: text });
      text = "";
    };
    while (i < src.length) {
      const c = src[i]!;
      if (c === '"') {
        flush();
        let j = i + 1;
        while (j < src.length && !(src[j] === '"' && src[j + 1] !== '"'))
          j += src[j] === '"' ? 2 : 1;
        if (j >= src.length) return null;
        out[out.length - 1]!.push({ t: "str", s: src.slice(i, j + 1) });
        i = j + 1;
      } else if (c in CLOSER) {
        flush();
        i++;
        const inner = items(CLOSER[c]!);
        if (!inner) return null;
        out[out.length - 1]!.push({
          t: "group",
          open: c,
          close: CLOSER[c]!,
          items: inner,
        });
      } else if (c === ")" || c === "]" || c === "}") {
        if (c !== closer) return null;
        flush();
        i++;
        return out;
      } else if (c === "," && closer !== null) {
        flush();
        out.push([]);
        i++;
      } else {
        text += c;
        i++;
      }
    }
    flush();
    return closer === null ? out : null;
  };
  const top = items(null);
  return top && top.length === 1 ? top[0]! : null;
}

const squash = (s: string) => s.replace(/\s+/g, " ");

function flatItem(parts: Part[]): string {
  return parts
    .map((p) =>
      p.t === "group" ? flatGroup(p) : p.t === "str" ? p.s : squash(p.s),
    )
    .join("")
    .trim();
}

function flatGroup(g: Extract<Part, { t: "group" }>): string {
  return g.open + g.items.map(flatItem).join(", ") + g.close;
}

/** How wide a line may be before a call's arguments go one a line. */
const WIDTH = 72;

function renderItem(parts: Part[], col: number): string {
  const flat = flatItem(parts);
  if (col + flat.length <= WIDTH || !parts.some((p) => p.t === "group"))
    return flat;
  let out = "";
  let c = col;
  parts.forEach((p, k) => {
    let s: string;
    if (p.t === "group") {
      const name = /([A-Za-z_][\w.]*)$/.exec(out)?.[1];
      s = renderGroup(p, c, name === "If" ? c - 2 : null);
    } else {
      s = p.t === "str" ? p.s : squash(p.s);
      if (out === "") s = s.trimStart();
      if (k === parts.length - 1) s = s.trimEnd();
    }
    out += s;
    const nl = s.lastIndexOf("\n");
    c = nl >= 0 ? s.length - nl - 1 : c + s.length;
  });
  return out;
}

/** A group at `col`; `ifAt` is where its If starts, for an If in its otherwise to go under it. */
function renderGroup(
  g: Extract<Part, { t: "group" }>,
  col: number,
  ifAt: number | null,
): string {
  const flat = flatGroup(g);
  if (col + flat.length <= WIDTH) return flat;
  if (g.items.length < 2)
    return g.open + renderItem(g.items[0]!, col + 1) + g.close;
  const at = col + 2;
  let out = `${g.open} `;
  g.items.forEach((item, k) => {
    const under =
      k === g.items.length - 1 &&
      ifAt !== null &&
      /^If\s*\(/.test(flatItem(item))
        ? ifAt
        : at;
    if (k > 0) out += `,\n${" ".repeat(under)}`;
    out += renderItem(item, under);
  });
  return out + (/[)\]}]$/.test(out) ? g.close : ` ${g.close}`);
}

/** Its characters other than spaces and line breaks outside quotes: what laying it out must not change. */
function bare(src: string): string {
  return src.replace(/"(?:[^"]|"")*"|\s+/g, (m) =>
    m.startsWith('"') ? m : "",
  );
}

/** A formula laid out one part a line where a line would be too long; as it is when it cannot be read. */
export function laidOut(formula: string): string {
  const parts = parse(formula);
  if (!parts) return formula;
  const out = renderItem(parts, 0);
  return bare(out) === bare(formula) ? out : formula;
}

/** A formula on one line, for a row at rest. */
export function oneLine(formula: string): string {
  return formula.replace(/\s*\n\s*/g, " ").trim();
}

/** Whether a formula is long enough to be written in the wide box. */
export function isLong(formula: string): boolean {
  return formula.includes("\n") || formula.length > 48;
}

/** Its pieces, each with how it is coloured: functions, quoted text, and brackets by how deep they are. */
export function painted(
  text: string,
): { kind: "fn" | "str" | "b0" | "b1" | "plain"; s: string }[] {
  const out: { kind: "fn" | "str" | "b0" | "b1" | "plain"; s: string }[] = [];
  const push = (kind: (typeof out)[number]["kind"], s: string) => {
    const last = out[out.length - 1];
    if (kind === "plain" && last?.kind === "plain") last.s += s;
    else out.push({ kind, s });
  };
  let depth = 0;
  let i = 0;
  while (i < text.length) {
    const c = text[i]!;
    if (c === '"') {
      let j = i + 1;
      while (j < text.length && !(text[j] === '"' && text[j + 1] !== '"'))
        j += text[j] === '"' ? 2 : 1;
      push("str", text.slice(i, j + 1));
      i = j + 1;
    } else if (/[A-Za-z_]/.test(c)) {
      const word = /^[A-Za-z_]\w*/.exec(text.slice(i))![0];
      push(/^\s*\(/.test(text.slice(i + word.length)) ? "fn" : "plain", word);
      i += word.length;
    } else if ("([{".includes(c)) {
      push(depth % 2 === 0 ? "b0" : "b1", c);
      depth++;
      i++;
    } else if (")]}".includes(c)) {
      depth = Math.max(0, depth - 1);
      push(depth % 2 === 0 ? "b0" : "b1", c);
      i++;
    } else {
      push("plain", c);
      i++;
    }
  }
  return out;
}

/** The wide box: numbered lines over the formula in colour, laid out as it opens. */
export function FormulaEditor(props: {
  value: string;
  onChange: (value: string) => void;
  onClose: () => void;
  label: string;
}) {
  const [draft, setDraft] = useState(() => laidOut(props.value));
  const box = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  const paint = useRef<HTMLPreElement>(null);
  const gutter = useRef<HTMLPreElement>(null);
  const { onClose } = props;
  useEffect(() => {
    area.current?.focus();
    const down = (e: MouseEvent) => {
      const at = e.target as Element | null;
      if (!at || box.current?.contains(at) || at.closest?.(".popup-input"))
        return;
      onClose();
    };
    document.addEventListener("mousedown", down, true);
    return () => document.removeEventListener("mousedown", down, true);
  }, [onClose]);
  const lines = draft.split("\n").length;
  const colours: ReactNode[] = painted(draft).map((p, k) =>
    p.kind === "plain" ? (
      p.s
    ) : (
      <span key={k} className={`fe-${p.kind}`}>
        {p.s}
      </span>
    ),
  );
  return (
    <div className="formula-editor" ref={box}>
      <pre className="fe-gutter" ref={gutter} aria-hidden="true">
        {Array.from({ length: lines }, (_, k) => k + 1).join("\n")}
      </pre>
      <div className="fe-code">
        <pre ref={paint} aria-hidden="true">
          {colours}
          {"\n"}
        </pre>
        <textarea
          ref={area}
          aria-label={props.label}
          data-inside=""
          wrap="off"
          spellCheck={false}
          rows={Math.min(Math.max(lines, 2), 16)}
          value={draft}
          onChange={(e) => {
            setDraft(e.target.value);
            props.onChange(e.target.value);
          }}
          onKeyDown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              onClose();
            }
          }}
          onScroll={(e) => {
            const { scrollTop, scrollLeft } = e.currentTarget;
            if (paint.current)
              Object.assign(paint.current, { scrollTop, scrollLeft });
            if (gutter.current) gutter.current.scrollTop = scrollTop;
          }}
        />
      </div>
    </div>
  );
}
