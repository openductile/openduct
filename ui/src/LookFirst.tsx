// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What to look at before a workflow goes live - reminders, never refusals - taking no room of their own: a red count
// on the side's Workflows, on the workflow's tab and in its toolbar, and the list in a small window beside the count
// pressed. The list opens by itself as the workflow is turned on or promoted with things still to look at.

import { useEffect, useLayoutEffect, useRef, useState, type RefObject } from "react";
import type { WorkflowRecord } from "./api";

export type Look = NonNullable<WorkflowRecord["look"]>;

/** How a reminder is named when it is set aside: its kind, and its step's name when it is about one step. */
export function lookKey(w: Look[number]): string {
  return w.step ? `${w.code}:${w.step}` : w.code;
}

/** "1 thing to look at before it goes live", "3 things to look at before it goes live". */
export function lookWords(n: number): string {
  return `${n === 1 ? "1 thing" : `${n} things`} to look at before it goes live`;
}

/** "1 workflow has things to look at before it goes live", "2 workflows have ...": the side's count, said. */
export function lookWorkflowsWords(n: number): string {
  return n === 1 ? "1 workflow has things to look at before it goes live" : `${n} workflows have things to look at before they go live`;
}

/** The red count, read out as `label`. */
export function LookCount(props: { n: number; label: string; className?: string }) {
  return (
    <span className={`look-count${props.className ? ` ${props.className}` : ""}`} role="img" aria-label={props.label} title={props.label}>
      {props.n}
    </span>
  );
}

const WARN = "M12 3.5 2.5 20h19zM12 10v4.5M12 17.2v.3";

/** The toolbar's warning: a red mark and the count; it opens and closes the list. */
export function LookButton(props: { n: number; open: boolean; onPress: (button: HTMLButtonElement) => void; button: RefObject<HTMLButtonElement | null> }) {
  const words = lookWords(props.n);
  return (
    <button
      ref={props.button}
      type="button"
      className="look-open"
      aria-label={words}
      aria-haspopup="dialog"
      aria-expanded={props.open}
      title={words}
      onClick={(e) => props.onPress(e.currentTarget)}
    >
      <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d={WARN} />
      </svg>
      <span className="look-count" aria-hidden="true">
        {props.n}
      </span>
    </button>
  );
}

/** How wide the list's window is, and its room from the window's edges. */
const WIDE = 352;
const EDGE = 8;

/**
 * The list, in a small window under what opened it (`anchor`), as the bar over the canvas listed them. Escape, its
 * close button or a click outside it closes it; the keyboard goes back to what opened it.
 */
export function LookList(props: {
  look: Look;
  anchor: () => HTMLElement | null;
  onClose: () => void;
  /** Ignore one: it is set aside in the workflow (saved with it) and not said again. */
  onIgnore?: (w: Look[number]) => void;
  /** How many are set aside already, and a way to have them said again. */
  setAside?: number;
  onShowAgain?: () => void;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [at, setAt] = useState<{ top: number; left: number } | null>(null);
  const close = () => {
    const back = props.anchor();
    props.onClose();
    if (back?.isConnected) back.focus();
  };
  useLayoutEffect(() => {
    const place = () => {
      const r = props.anchor()?.getBoundingClientRect();
      if (!r) return setAt({ top: 64, left: Math.max(EDGE, innerWidth - WIDE - EDGE) });
      setAt({ top: r.bottom + 6, left: Math.max(EDGE, Math.min(r.left, innerWidth - WIDE - EDGE)) });
    };
    place();
    addEventListener("resize", place);
    return () => removeEventListener("resize", place);
  }, []);
  useEffect(() => {
    box.current?.focus();
    const away = (e: MouseEvent) => {
      const t = e.target as Node;
      if (box.current?.contains(t) || props.anchor()?.contains(t)) return;
      props.onClose();
    };
    addEventListener("mousedown", away);
    return () => removeEventListener("mousedown", away);
  }, []);
  const words = props.look.length ? lookWords(props.look.length) : "Nothing to look at before it goes live";
  return (
    <div
      ref={box}
      className="look-pop"
      role="dialog"
      aria-label={words}
      tabIndex={-1}
      style={at ? { top: at.top, left: at.left } : { visibility: "hidden" }}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          close();
        }
      }}
    >
      <div className="look-pop-head">
        <strong>{words}</strong>
        <button type="button" className="popup-close" aria-label="Close" title="Close (Esc)" onClick={close}>
          <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
            <path d="M6 6l12 12M18 6 6 18" />
          </svg>
        </button>
      </div>
      {props.look.length === 0 ? (
        <p className="look-none">Nothing left to look at.</p>
      ) : (
        <ul>
          {props.look.map((w) => (
            <li key={`${w.code}:${w.step ?? ""}`}>
              <span>{w.text}</span>
              {props.onIgnore && (
                <button type="button" className="link look-ignore" onClick={() => props.onIgnore?.(w)} title="Set it aside: it is not said again for this workflow (kept when you save)">
                  Ignore
                </button>
              )}
            </li>
          ))}
        </ul>
      )}
      {!!props.setAside && props.onShowAgain && (
        <p className="look-aside">
          {props.setAside === 1 ? "1 set aside" : `${props.setAside} set aside`} -{" "}
          <button type="button" className="link" onClick={props.onShowAgain}>
            show again
          </button>
        </p>
      )}
    </div>
  );
}
