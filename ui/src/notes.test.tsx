// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Notes and groups on the canvas: placed beside the diagram level with their steps and never over one, groups
// framing their steps; written, changed and removed in their window, which says what is wrong before anything is
// kept; and drawn on the canvas.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { layout } from "./flow/layout";
import { notesProblem, placeNotes } from "./flow/notes";
import { NoteWindow } from "./flow/CanvasNotes";
import type { Definition } from "./api";

afterEach(cleanup);

const definition: Definition = {
  name: "Orders",
  trigger: "manual",
  steps: [
    { name: "rate", set: { a: 1 } },
    { name: "email_them", set: { b: 1 } },
    { name: "text_them", set: { c: 1 } },
  ],
  notes: [
    { text: "Rates change on Mondays.", step: "rate" },
    { text: "Ask Ana first.", step: "rate", colour: "green" },
    { text: "Runs by hand." },
  ],
  groups: [{ name: "Tell the customer", steps: ["email_them", "text_them"] }],
};

describe("notes and groups on the canvas", () => {
  it("sit beside the diagram, level with their steps, and frame their steps", () => {
    const laid = layout(definition);
    const placed = placeNotes(laid, definition);
    const notes = placed.filter((p) => p.kind === "note");
    expect(notes).toHaveLength(3);
    for (const n of notes) expect(n.x).toBeGreaterThanOrEqual(laid.width);
    const rate = laid.nodes.find((n) => n.step?.name === "rate")!;
    const [first, second] = notes.filter((n) => n.kind === "note" && n.note.step === "rate");
    expect(first!.y).toBe(rate.y);
    expect(second!.y).toBeGreaterThanOrEqual(first!.y + first!.height);
    const frame = placed.find((p) => p.kind === "group")!;
    const email = laid.nodes.find((n) => n.step?.name === "email_them")!;
    const text = laid.nodes.find((n) => n.step?.name === "text_them")!;
    expect(frame.x).toBeLessThan(email.x);
    expect(frame.y).toBeLessThan(email.y);
    expect(frame.y + frame.height).toBeGreaterThan(text.y + text.height);
  });

  it("say what is wrong", () => {
    const names = ["rate", "email_them", "text_them"];
    expect(notesProblem(definition, names)).toBe("");
    expect(notesProblem({ ...definition, notes: [{ text: " " }] }, names)).toMatch(/some text/);
    expect(notesProblem({ ...definition, notes: [{ text: "x", step: "gone" }] }, names)).toMatch(/not a step/);
    expect(notesProblem({ ...definition, groups: [{ name: "a", steps: ["rate"] }, { name: "b", steps: ["rate"] }] }, names)).toMatch(/in two groups/);
    expect(notesProblem({ ...definition, groups: [{ name: "a", steps: [] }] }, names)).toMatch(/at least one step/);
  });

  it("are written, changed and removed in their window", () => {
    const changed = vi.fn();
    render(<NoteWindow opened={{ kind: "note", index: null }} definition={{ ...definition, notes: undefined }} stepNames={["rate", "email_them", "text_them"]} onChange={changed} onClose={() => undefined} />);
    const done = screen.getByRole("button", { name: "Done" }) as HTMLButtonElement;
    expect(done.disabled).toBe(true);
    fireEvent.change(screen.getByLabelText("Note"), { target: { value: "  Prices in euros. " } });
    fireEvent.change(screen.getByLabelText("Beside"), { target: { value: "rate" } });
    fireEvent.click(screen.getByLabelText("blue"));
    fireEvent.click(done);
    expect(changed.mock.calls[0]![0].notes).toEqual([{ text: "Prices in euros.", step: "rate", colour: "blue" }]);
    cleanup();

    const grouped = vi.fn();
    render(<NoteWindow opened={{ kind: "group", index: 0 }} definition={definition} stepNames={["rate", "email_them", "text_them"]} onChange={grouped} onClose={() => undefined} />);
    fireEvent.click(screen.getByLabelText("rate"));
    fireEvent.click(screen.getByRole("button", { name: "Done" }));
    expect(grouped.mock.calls[0]![0].groups).toEqual([{ name: "Tell the customer", steps: ["email_them", "text_them", "rate"] }]);
    cleanup();

    const removed = vi.fn();
    render(<NoteWindow opened={{ kind: "group", index: 0 }} definition={definition} stepNames={["rate", "email_them", "text_them"]} onChange={removed} onClose={() => undefined} />);
    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    expect(removed.mock.calls[0]![0].groups).toBeUndefined();
    expect(removed.mock.calls[0]![0].notes).toHaveLength(3);
  });
});
