// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A text box as tall as what it holds - its lines as they wrap in its width, not only the lines typed - from its
// rows up to `max` pixels, then it scrolls. One that holds a single line (an expression, an address, a subject) stays
// one line high: its text runs to the edge unshortened and the whole of it is its tooltip. Clicked into, it opens over
// what is below it as a taller box with the whole value wrapped, to read and write; clicking away or Escape folds it
// back. Enter adds no line to it. In a step's window, a box holding a formula ({{ ... }}) is edged in
// orange on a light warm ground, and each formula in it shows in blue.

import { createContext, useState, useContext, useLayoutEffect, useRef, type TextareaHTMLAttributes } from "react";

/** Whether the boxes are a step's settings in its window: there they show their formulas as chips. */
export const InStepWindow = createContext(false);

type Props = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, "value" | "onChange"> & {
  value: string;
  onChange: (value: string) => void;
  /** The most it grows to, in pixels, before it scrolls. */
  max?: number;
  /** One line of text, wrapped to be seen whole: Enter adds no line. */
  oneLine?: boolean;
  /** Its formulas show as chips without their braces until it is clicked into (a mapping's text). */
  bracesWhileWriting?: boolean;
  "data-expr"?: string;
  "data-plain"?: string;
};

const FORMULA = /(\{\{[\s\S]*?\}\})/;

/** Whether `text` holds a formula: a {{ with its }}. */
export function holdsFormula(text: string): boolean {
  return FORMULA.test(text);
}

/** What lays text out in a box, copied to the chips' layer so each letter sits where the box puts it. */
const LAID_OUT = [
  "font-family", "font-size", "font-weight", "font-style", "font-variant", "letter-spacing", "word-spacing", "line-height",
  "text-transform", "text-indent", "text-align", "tab-size", "white-space", "overflow-wrap", "word-break",
  "padding-top", "padding-right", "padding-bottom", "padding-left",
  "border-top-width", "border-right-width", "border-bottom-width", "border-left-width", "border-radius", "box-sizing",
];

/**
 * The box's text with each formula in a chip, a last empty line kept as the box keeps it. The letters are drawn from
 * each part's data-text, not written into the page: the label the box is in reads as its own words alone.
 */
function Chips({ text, bare }: { text: string; bare?: boolean }) {
  return (
    <>
      {text
        .split(FORMULA)
        .map((part, i) =>
          i % 2 === 1 ? <span key={i} className="formula-chip" data-text={bare ? part.slice(2, -2).trim() : part} /> : <span key={i} data-text={part} />,
        )}
      <span data-text={"​"} />
    </>
  );
}

export function Grow({ value, onChange, max = 360, oneLine, bracesWhileWriting, className, rows, onKeyDown, onScroll, onFocus, onBlur, title, ...rest }: Props) {
  const box = useRef<HTMLTextAreaElement>(null);
  const layer = useRef<HTMLSpanElement>(null);
  const inWindow = useContext(InStepWindow);
  const chips = inWindow && holdsFormula(value);
  // A one-line box never grows: what does not fit runs past its edge, and the whole of it is its tooltip.
  const [over, setOver] = useState(false);
  const [open, setOpen] = useState(false);
  // Its line's height, kept while it is open so the rows below do not move.
  const [shut, setShut] = useState(0);
  const fit = () => {
    const el = box.current;
    // Nothing measured (a hidden window, or no layout at all): the rows stand.
    if (!el || el.offsetParent === null) return;
    if (oneLine && !open) {
      el.style.height = "";
      el.style.overflowY = "hidden";
      setOver(el.scrollWidth > el.clientWidth + 1);
      return;
    }
    el.style.height = "auto";
    const want = el.scrollHeight + (el.offsetHeight - el.clientHeight);
    if (want <= 0) return;
    el.style.height = `${Math.min(want, max)}px`;
    el.style.overflowY = want > max ? "auto" : "hidden";
  };
  // The chips' layer covers the box exactly, lays its text out as the box does, and scrolls with it.
  const cover = () => {
    const el = box.current;
    const under = layer.current;
    if (!el || !under) return;
    const style = getComputedStyle(el);
    for (const name of LAID_OUT) under.style.setProperty(name, style.getPropertyValue(name));
    Object.assign(under.style, { left: `${el.offsetLeft}px`, top: `${el.offsetTop}px`, width: `${el.offsetWidth}px`, height: `${el.offsetHeight}px` });
    under.scrollTop = el.scrollTop;
    under.scrollLeft = el.scrollLeft;
  };
  useLayoutEffect(fit, [value, max, open]);
  useLayoutEffect(cover);
  // Its width changes how its text wraps: a window opened or resized.
  useLayoutEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    let width = el.clientWidth;
    const seen = new ResizeObserver(() => {
      if (el.clientWidth !== width) {
        width = el.clientWidth;
        fit();
      }
      cover();
    });
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  const text = (
    <textarea
      ref={box}
      className={[className, oneLine ? "grow-line" : "grow", chips ? "has-formula" : ""].filter(Boolean).join(" ")}
      rows={rows ?? (oneLine ? 1 : 3)}
      wrap={oneLine && !open ? "off" : undefined}
      title={oneLine && over && !open ? value : title}
      value={value}
      spellCheck={false}
      onChange={(e) => onChange(oneLine ? e.target.value.replace(/\r?\n/g, " ") : e.target.value)}
      onFocus={(e) => {
        if (oneLine) {
          setShut(e.currentTarget.offsetHeight);
          setOpen(true);
        }
        onFocus?.(e);
      }}
      onBlur={(e) => {
        if (oneLine) {
          setOpen(false);
          e.currentTarget.scrollLeft = 0;
        }
        onBlur?.(e);
      }}
      onKeyDown={(e) => {
        if (oneLine && e.key === "Enter") e.preventDefault();
        // Escape folds an open box back; it does not close the window around it.
        if (oneLine && open && e.key === "Escape") {
          e.stopPropagation();
          e.currentTarget.blur();
        }
        onKeyDown?.(e);
      }}
      onScroll={(e) => {
        if (layer.current) {
          layer.current.scrollTop = e.currentTarget.scrollTop;
          layer.current.scrollLeft = e.currentTarget.scrollLeft;
        }
        onScroll?.(e);
      }}
      {...rest}
    />
  );
  if (!inWindow && !oneLine) return text;
  return (
    <span className={open ? "grow-box open" : "grow-box"} style={open && shut ? { minHeight: shut } : undefined}>
      {text}
      {chips && (
        <span ref={layer} className={bracesWhileWriting && !open ? "formula-mirror bare" : "formula-mirror"} aria-hidden="true">
          <Chips text={value} bare={bracesWhileWriting && !open} />
        </span>
      )}
    </span>
  );
}
