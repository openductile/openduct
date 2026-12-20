// @vitest-environment jsdom
// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The intake step's form: its fields written as the step reads them (a choice list only for text, "needed" unless
// unticked), and a conversation played through the settings as they are - a button of the last reply tapped plays
// it again with the tap.

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { IntakeBody, freshIntake, intakeSummary, messagesOf } from "./StepsIntake";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

type Fields = Record<string, unknown>;

/** The `i`th of the controls labelled `label`. */
function nth(label: string, i: number): HTMLElement {
  const found = screen.getAllByLabelText(label)[i];
  if (!found) throw new Error(`no ${label} ${i}`);
  return found;
}

describe("the intake step", () => {
  it("starts with one field asked of the sender, and says what it asks for on the canvas", () => {
    expect(freshIntake("report")).toEqual({
      name: "report",
      intake: { key: "{{ value.from }}", message: "{{ value.text }}", fields: [{ name: "request", ask: "How can we help?" }] },
    });
    expect(intakeSummary({ fields: [{ name: "unit" }, { name: "urgency" }] })).toBe("ask for unit, urgency");
    expect(intakeSummary({ fields: [{ name: "a" }, { name: "b" }, { name: "c" }, { name: "d" }, { name: "e" }] })).toBe("ask for a, b, c and 2 more");
    expect(intakeSummary({})).toBe("fill in fields by conversation");
  });

  it("reads the preview's lines as messages and taps", () => {
    expect(messagesOf("Hi\n\n tap: Soon \nflat 12")).toEqual([{ message: "Hi" }, { choice: "Soon" }, { message: "flat 12" }]);
  });

  it("writes each field's question, choices and whether it is needed, dropping what is cleared", () => {
    let body: Fields = { key: "{{ value.from }}", message: "{{ value.text }}", fields: [{ name: "unit", ask: "Which unit?" }] };
    const view = () => render(<IntakeBody fields={body} setBody={(b) => (body = b as Fields)} />);
    view();
    fireEvent.click(screen.getByText("+ Field"));
    expect(body.fields).toEqual([{ name: "unit", ask: "Which unit?" }, { name: "field_2", ask: "" }]);
    cleanup();
    view();
    fireEvent.change(nth("Field name", 1), { target: { value: "urgency level" } });
    cleanup();
    view();
    fireEvent.change(nth("Question", 1), { target: { value: "How urgent?" } });
    cleanup();
    view();
    fireEvent.change(nth("Choices", 1), { target: { value: "Emergency, Soon , , Can wait" } });
    expect((body.fields as Fields[])[1]).toEqual({ name: "urgency_level", ask: "How urgent?", choices: ["Emergency", "Soon", "Can wait"] });
    cleanup();
    view();
    fireEvent.click(nth("needed", 1));
    expect((body.fields as Fields[])[1]?.required).toBe(false);
    cleanup();
    view();
    // A date has no choices.
    fireEvent.change(nth("Field type", 1), { target: { value: "date" } });
    expect((body.fields as Fields[])[1]).toEqual({ name: "urgency_level", ask: "How urgent?", type: "date", required: false });
    cleanup();
    view();
    expect(screen.getAllByLabelText("Choices")).toHaveLength(1);
    fireEvent.click(nth("Remove the field", 1));
    expect(body.fields).toEqual([{ name: "unit", ask: "Which unit?" }]);
    cleanup();
    view();
    fireEvent.click(screen.getByLabelText("Show a summary to confirm before it is done"));
    expect(body.confirm).toBe(false);
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Kept in the data table"), { target: { value: "maintenance" } });
    expect(body.store).toEqual({ table: "maintenance" });
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Said when done"), { target: { value: "Thanks!" } });
    expect(body.texts).toEqual({ done: "Thanks!" });
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Said when done"), { target: { value: "" } });
    expect(body.texts).toBeUndefined();
  });

  it("plays a conversation, and a tapped button plays it again with the tap", async () => {
    const asked: Fields[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      if (path !== "/api/intake/play") return new Response("{}", { status: 200 });
      const sent = JSON.parse(String(init.body)) as Fields;
      asked.push(sent);
      const n = (sent.messages as unknown[]).length;
      const turns = [
        { stage: "asking", reply: "Which unit?", buttons: [], record: { unit: null, urgency: null } },
        { stage: "asking", reply: "How urgent?", buttons: [{ id: "Soon", title: "Soon" }], record: { unit: "12B", urgency: null } },
        { stage: "confirm", reply: "Please check", buttons: [], record: { unit: "12B", urgency: "Soon" } },
      ].slice(0, n);
      return new Response(JSON.stringify({ turns }), { status: 200 });
    });
    const body: Fields = { key: "{{ value.from }}", message: "{{ value.text }}", fields: [{ name: "unit", ask: "Which unit?" }] };
    render(<IntakeBody fields={body} setBody={() => {}} />);
    fireEvent.click(screen.getByText("Try a conversation"));
    fireEvent.change(screen.getByLabelText(/What the person sends/), { target: { value: "Hi\n12B" } });
    fireEvent.click(screen.getByText("Play"));
    expect(await screen.findByText("How urgent?")).toBeTruthy();
    expect(asked[0]).toEqual({ intake: body, messages: [{ message: "Hi" }, { message: "12B" }], model: false, format: 2 });
    fireEvent.click(screen.getByRole("button", { name: "Soon" }));
    expect(await screen.findByText("Please check")).toBeTruthy();
    expect(asked[1]?.messages).toEqual([{ message: "Hi" }, { message: "12B" }, { choice: "Soon" }]);
    expect(screen.getByText("The record: unit: 12B; urgency: Soon")).toBeTruthy();
    // No credential: no model to read with.
    expect(screen.queryByLabelText("Read with the model")).toBeNull();
  });
});
