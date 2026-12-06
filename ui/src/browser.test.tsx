// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The browser on the page: the step is offered, its form writes actions as the engine reads them (one key each),
// a secret is typed by a credential's field, and the canvas says where it goes and how much it does.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { StepCard, fresh, KINDS } from "./Steps";
import { summaryOf } from "./flow/look";
import { ACTIONS } from "./StepsBrowser";

afterEach(cleanup);

vi.stubGlobal(
  "fetch",
  vi.fn(async () => new Response(JSON.stringify({ set_up: false, address: null, allow_private_network: false }), { status: 200, headers: { "content-type": "application/json" } })),
);

function Card(props: { start: Record<string, unknown>; seen: (s: Record<string, unknown>) => void }) {
  const [step, setStep] = useState(props.start);
  return (
    <StepCard
      step={step}
      taken={new Set()}
      onChange={(s) => {
        setStep(s);
        props.seen(s);
      }}
      onRemove={() => {}}
      onUp={() => {}}
      onDown={() => {}}
    />
  );
}

describe("browser", () => {
  it("offers the step and says what it does", () => {
    expect(KINDS.some((k) => k.kind === "browser")).toBe(true);
    expect(fresh("browser", new Set())).toEqual({ name: "browser_1", browser: { url: "https://", actions: [{ text: "page" }] } });
    expect(ACTIONS.map((a) => a.kind)).toEqual(["open", "click", "type", "select", "press", "scroll", "wait_for", "wait", "read", "text", "fields", "screenshot", "pdf", "download", "back"]);
    expect(summaryOf("browser", { browser: { url: "https://portal.example.com/login", actions: [{ click: "#a" }, { text: "all" }] } })).toBe(
      "portal.example.com/login - 2 actions",
    );
  });

  it("writes each action as one key, and a secret by a credential's field", async () => {
    let last: Record<string, unknown> = {};
    render(<Card start={{ name: "b", browser: { url: "https://portal.example.com", actions: [] } }} seen={(s) => (last = s)} />);
    await screen.findByText(/No browser is set up/);
    fireEvent.click(screen.getByText("Add an action"));
    expect((last.browser as Record<string, unknown>).actions).toEqual([{ click: "" }]);
    fireEvent.change(screen.getByLabelText("Action"), { target: { value: "type" } });
    expect((last.browser as Record<string, unknown>).actions).toEqual([{ type: { into: "", text: "" } }]);
    fireEvent.click(screen.getByLabelText("a stored secret"));
    expect((last.browser as Record<string, unknown>).actions).toEqual([{ type: { into: "", secret: "" } }]);
    fireEvent.click(screen.getByLabelText("Remove the action"));
    expect((last.browser as Record<string, unknown>).actions).toBeUndefined();
  });
});
