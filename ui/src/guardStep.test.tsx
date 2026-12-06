// @vitest-environment jsdom
// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { GuardBody, freshGuard, guardSummary } from "./StepsGuard";

afterEach(cleanup);

describe("the guard step", () => {
  it("starts masking personal data, and says what it does on the canvas", () => {
    expect(freshGuard("checked")).toEqual({ name: "checked", guard: { text: "{{ value.message }}", mask: "personal" } });
    expect(guardSummary({ mask: "personal" })).toBe("mask personal data");
    expect(guardSummary({ mask: "all", refuse: { words: ["x"], links: true } })).toBe("mask personal data and keys; refuse on words, links");
    expect(guardSummary({})).toBe("check a text");
  });

  it("writes words, links and topics as lists, and drops what is cleared", () => {
    let body: Record<string, unknown> = { text: "{{ value.message }}", mask: "personal" };
    const view = () => render(<GuardBody fields={body} setBody={(b) => (body = b as Record<string, unknown>)} />);
    view();
    fireEvent.change(screen.getByLabelText("Refuse these words"), { target: { value: "wire transfer, gift cards" } });
    expect(body.refuse).toEqual({ words: ["wire transfer", "gift cards"] });
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Links"), { target: { value: "any" } });
    expect(body.refuse).toEqual({ words: ["wire transfer", "gift cards"], links: true });
    cleanup();
    view();
    fireEvent.click(screen.getByLabelText("Refuse a secret key"));
    expect((body.refuse as Record<string, unknown>).found).toEqual(["secret"]);
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Refuse these words"), { target: { value: "" } });
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Links"), { target: { value: "" } });
    expect(body.refuse).toEqual({ found: ["secret"] });
    cleanup();
    view();
    fireEvent.change(screen.getByLabelText("Mask"), { target: { value: "" } });
    expect(body.mask).toBeUndefined();
  });
});
