// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's window: its Input and Output panes can be hidden, to give its settings the room, by a small round handle at
// the foot of the border each shares with them - and shown again from the same place. The choice is kept in this
// browser, for every step's window.

import { useState } from "react";

export type Panes = { input: boolean; output: boolean };

const KEPT = "openduct.stepWindow.panes";

function kept(): Panes {
  try {
    const was = JSON.parse(localStorage.getItem(KEPT) ?? "{}") as Partial<Panes>;
    return { input: was.input !== false, output: was.output !== false };
  } catch {
    return { input: true, output: true };
  }
}

/** Which panes are shown, and a way to change it that is remembered. */
export function usePanes(): [Panes, (next: Panes) => void] {
  const [panes, setPanes] = useState<Panes>(kept);
  const show = (next: Panes) => {
    setPanes(next);
    try {
      localStorage.setItem(KEPT, JSON.stringify({ input: next.input, output: next.output }));
    } catch {
      // a browser that keeps nothing: shown or hidden for this visit only
    }
  };
  return [panes, show];
}

/** The handle on the settings pane's left (Input) or right (Output) border: its arrow points the way the pane goes. */
export function PaneHandle(props: { side: "input" | "output"; shown: boolean; onToggle: () => void }) {
  const name = props.side === "input" ? "Input" : "Output";
  const words = `${props.shown ? "Hide" : "Show"} ${name}`;
  // Input lies to the left: hiding it points left, showing it right. Output the other way round.
  const left = props.side === "input" ? props.shown : !props.shown;
  return (
    <button type="button" className={`pane-handle pane-handle-${props.side}`} onClick={props.onToggle} aria-label={words} aria-pressed={!props.shown} title={words}>
      <svg viewBox="0 0 24 24" width="12" height="12" fill="none" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d={left ? "M15 6l-6 6 6 6" : "M9 6l6 6-6 6"} />
      </svg>
    </button>
  );
}
