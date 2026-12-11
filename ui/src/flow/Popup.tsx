// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A window over the page: Escape, the close button or a click outside it closes it. One that can be enlarged can also
// be moved by its title bar and made larger or smaller from its bottom-right corner.

import { useEffect, useRef, useState, type CSSProperties, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";

export function Popup(props: {
  label: string;
  title: ReactNode;
  wide?: boolean;
  /** A class of its own, for a window laid out its own way. */
  className?: string;
  /** What the close button is called, for those who cannot see its symbol: Close by default. */
  closeLabel?: string;
  onClose: () => void;
  /** What sits at its foot: the window's own buttons. */
  footer?: ReactNode;
  /** It can be enlarged to the whole page, and back. */
  expandable?: boolean;
  /** Its own style: such as the widths its panes were dragged to. */
  style?: CSSProperties;
  children: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [big, setBig] = useState(false);
  // Moved by its title bar (how far from where it opened) and sized from its corner; both forgotten when it closes.
  const [at, setAt] = useState({ x: 0, y: 0 });
  const [size, setSize] = useState<{ w: number; h: number } | null>(null);
  const press = useRef<{ x: number; y: number; from: { x: number; y: number }; w: number; h: number; kind: "move" | "size" } | null>(null);
  const start = (kind: "move" | "size") => (e: ReactPointerEvent<HTMLElement>) => {
    if (!props.expandable || e.button !== 0) return;
    if (kind === "move" && (e.target as HTMLElement).closest("button, a, input, select, textarea")) return;
    // Enlarged, it has nowhere to go: a drag on its title bar first brings it back to its own size, then moves it.
    if (big) {
      if (kind !== "move") return;
      setBig(false);
    }
    const r = box.current?.getBoundingClientRect();
    press.current = { x: e.clientX, y: e.clientY, from: at, w: r?.width ?? 0, h: r?.height ?? 0, kind };
    e.currentTarget.setPointerCapture?.(e.pointerId);
    e.preventDefault();
  };
  const follow = (e: ReactPointerEvent<HTMLElement>) => {
    const p = press.current;
    if (!p) return;
    const dx = e.clientX - p.x, dy = e.clientY - p.y;
    if (p.kind === "move") setAt({ x: p.from.x + dx, y: p.from.y + dy });
    else setSize({ w: Math.max(480, Math.round(p.w + dx)), h: Math.max(320, Math.round(p.h + dy)) });
  };
  const end = () => (press.current = null);
  const placed: CSSProperties = big
    ? {}
    : { transform: at.x || at.y ? `translate(${at.x}px, ${at.y}px)` : undefined, ...(size ? { width: size.w, height: size.h, maxWidth: "none", maxHeight: "none" } : {}) };
  useEffect(() => box.current?.focus(), []);
  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <div
        ref={box}
        tabIndex={-1}
        className={`modal popup${props.wide ? " wide" : ""}${big ? " big" : ""}${props.className ? ` ${props.className}` : ""}`}
        role="dialog"
        aria-modal="true"
        aria-label={props.label}
        style={{ ...props.style, ...placed }}
        onKeyDown={(e) => {
          if (e.key !== "Escape") return;
          // A window over another (a credential's over a step's): Escape closes this one only.
          e.stopPropagation();
          props.onClose();
        }}
      >
        <header
          className={props.expandable ? "popup-moves" : undefined}
          onPointerDown={start("move")}
          onPointerMove={follow}
          onPointerUp={end}
          onPointerCancel={end}
          title={props.expandable ? "Drag to move the window" : undefined}
        >
          {props.title}
          {props.expandable && (
            <button
              className="popup-size"
              onClick={() => setBig(!big)}
              aria-pressed={big}
              aria-label={big ? "Make the window smaller" : "Make the window as large as the page"}
              title={big ? "Smaller" : "Larger"}
            >
              <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d={big ? "M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5" : "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"} />
              </svg>
            </button>
          )}
          <button className="popup-close" onClick={props.onClose} aria-label={props.closeLabel ?? "Close"} title={`${props.closeLabel ?? "Close"} (Esc)`}>
            <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" aria-hidden="true">
              <path d="M6 6l12 12M18 6 6 18" />
            </svg>
          </button>
        </header>
        <div className="popup-body">{props.children}</div>
        {props.footer && <footer className="popup-foot">{props.footer}</footer>}
        {props.expandable && !big && (
          <div
            className="popup-grip"
            role="separator"
            aria-label="Drag to make the window larger or smaller"
            title="Drag to make the window larger or smaller"
            onPointerDown={start("size")}
            onPointerMove={follow}
            onPointerUp={end}
            onPointerCancel={end}
          />
        )}
      </div>
    </div>
  );
}
