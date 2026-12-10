// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's own buttons in its window: the arrows go to the step before and after it, in the order the canvas shows
// them - into a branch or a loop and out again, as one reads it - and Move puts it a place earlier or later in its
// own list (the workflow's, a branch's or a loop's), saying where it cannot.

import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { Step } from "../api";
import { readingOrder } from "./layout";
import { listAt, sameStep, stepAt, type StepPath } from "./paths";

/** The steps before and after this one on the canvas, by name (null where there is none), and going to them. */
export type StepNavigation = { previous: string | null; next: string | null; onPrevious: () => void; onNext: () => void };
/** The steps either side of it in its own list, by name (null at an end of it), and that list in words. */
export type StepPlace = { earlier: string | null; later: string | null; list: string };

const nameOf = (steps: Step[], at: StepPath | undefined): string | null => (at ? (stepAt(steps, at)?.name ?? "a step") : null);

/** Where the arrows of the step at `at` go: the steps either side of it in the canvas's order. */
export function navigation(steps: Step[], at: StepPath, go: (at: StepPath) => void): StepNavigation {
  const order = readingOrder(steps);
  const here = order.findIndex((p) => sameStep(p, at));
  const previous = here > 0 ? order[here - 1] : undefined;
  const next = here >= 0 ? order[here + 1] : undefined;
  return {
    previous: nameOf(steps, previous),
    next: nameOf(steps, next),
    onPrevious: () => previous && go(previous),
    onNext: () => next && go(next),
  };
}

/** Where the step at `at` stands in its own list, for moving it. */
export function placeOf(steps: Step[], at: StepPath): StepPlace {
  const list = listAt(steps, at.list);
  const last = at.list[at.list.length - 1];
  return {
    earlier: at.index > 0 ? (list[at.index - 1]?.name ?? "a step") : null,
    later: at.index < list.length - 1 ? (list[at.index + 1]?.name ?? "a step") : null,
    list: last === undefined ? "the workflow" : last === "steps" ? "its loop" : "its branch",
  };
}

function Arrow(props: { label: string; to: string | null; none: string; glyph: string; onGo: () => void }) {
  const off = props.to === null;
  // Not disabled but marked so: it stays in the keyboard's order, and its tooltip says why it does nothing.
  return (
    <button
      type="button"
      className="icon-button step-go"
      aria-label={props.label}
      aria-disabled={off ? "true" : undefined}
      title={off ? props.none : `${props.label}: ${props.to}`}
      onClick={() => !off && props.onGo()}
    >
      {props.glyph}
    </button>
  );
}

/** Up to the step before, down to the step after: the canvas's order, top to bottom. */
export function StepNav({ nav }: { nav: StepNavigation }) {
  return (
    <>
      <Arrow label="Previous step" to={nav.previous} none="This is the first step" glyph="↑" onGo={nav.onPrevious} />
      <Arrow label="Next step" to={nav.next} none="This is the last step" glyph="↓" onGo={nav.onNext} />
    </>
  );
}

/** Move, and its two choices: a place earlier, a place later. */
export function MoveMenu(props: { place?: StepPlace; onEarlier: () => void; onLater: () => void }) {
  const [at, setAt] = useState<{ top: number; right: number } | null>(null);
  const button = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const open = at !== null;
  useEffect(() => {
    if (!open) return;
    menu.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus({ preventScroll: true });
    const away = (e: Event) => !(e.target instanceof Node && menu.current?.parentElement?.contains(e.target)) && setAt(null);
    addEventListener("mousedown", away);
    // It stands where its button was: the window scrolled, it closes.
    addEventListener("scroll", away, true);
    return () => {
      removeEventListener("mousedown", away);
      removeEventListener("scroll", away, true);
    };
  }, [open]);
  const toggle = () => {
    const r = button.current?.getBoundingClientRect();
    setAt(open || !r ? null : { top: r.bottom + 4, right: Math.max(8, innerWidth - r.right) });
  };
  const close = () => {
    setAt(null);
    button.current?.focus();
  };
  const keys = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      // Only the menu closes, not the step's window.
      e.stopPropagation();
      close();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const items = [...(menu.current?.querySelectorAll<HTMLButtonElement>("button:not(:disabled)") ?? [])];
      const now = items.indexOf(document.activeElement as HTMLButtonElement);
      items[(now + (e.key === "ArrowDown" ? 1 : items.length - 1)) % items.length]?.focus({ preventScroll: true });
    }
  };
  const place = props.place;
  const choice = (label: string, beside: string | null | undefined, word: string, edge: string, act: () => void) => (
    <button
      type="button"
      role="menuitem"
      disabled={beside === null}
      onClick={() => {
        close();
        act();
      }}
    >
      <span>{label}</span>
      {place && <small>{beside === null ? `It is ${edge} in ${place.list}` : `${word} ${beside}`}</small>}
    </button>
  );
  return (
    <span className="move-menu" onKeyDown={keys}>
      <button
        ref={button}
        type="button"
        className="quiet step-move"
        aria-haspopup="menu"
        aria-expanded={open}
        title="Move it a place earlier or later"
        onClick={toggle}
      >
        Move
      </button>
      {at && (
        <div ref={menu} className="move-items" role="menu" aria-label="Move the step" style={{ top: at.top, right: at.right }}>
          {choice("Move earlier", place?.earlier, "Before", "first", props.onEarlier)}
          {choice("Move later", place?.later, "After", "last", props.onLater)}
        </div>
      )}
    </span>
  );
}
