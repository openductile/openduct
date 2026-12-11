// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// @vitest-environment jsdom

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { JsonEditor, whereBad } from "./JsonEditor";

function Held(props: { start: string }) {
  const [text, setText] = useState(props.start);
  return <JsonEditor label="Sample input" value={text} onChange={setText} />;
}

afterEach(cleanup);

describe("JsonEditor", () => {
  it("says where text stops reading as JSON, by line and column", () => {
    expect(whereBad('{\n  "a": 1\n}')).toBeNull();
    const bad = whereBad('{\n  "a": 1\n  "b": 2\n}');
    expect(bad?.line).toBe(3);
    expect(bad?.why).not.toMatch(/position/);
    expect(whereBad("")?.why).toMatch(/Empty/);
  });

  it("numbers its lines, marks the bad one and gives the reason", () => {
    render(<Held start={'{\n  "a": 1,\n}'} />);
    const box = screen.getByLabelText("Sample input");
    expect(box.getAttribute("aria-invalid")).toBe("true");
    expect(document.querySelectorAll(".je-num")).toHaveLength(3);
    expect(document.querySelector(".je-here .je-num")?.textContent).toBe("3");
    expect(screen.getByText(/^Line 3, column/)).toBeTruthy();
  });

  it("colours keys, text and formulas apart", () => {
    render(<Held start={'{"name": "Order {{ value.id }}", "n": 2, "ok": true}'} />);
    expect(document.querySelector(".je-key")?.textContent).toBe('"name"');
    expect(document.querySelector(".je-formula")?.textContent).toBe("{{ value.id }}");
    expect(document.querySelector(".je-number")?.textContent).toBe("2");
    expect(document.querySelector(".je-word")?.textContent).toBe("true");
  });

  it("lays out JSON with Format, offered only when it reads and is not laid out yet", () => {
    render(<Held start={'{"a":1}'} />);
    fireEvent.click(screen.getByRole("button", { name: "Format" }));
    expect((screen.getByLabelText("Sample input") as HTMLTextAreaElement).value).toBe('{\n  "a": 1\n}');
    expect(screen.queryByRole("button", { name: "Format" })).toBeNull();
  });

  it("keeps the indent on Enter and opens a level after a bracket", () => {
    render(<Held start={"{}"} />);
    const box = screen.getByLabelText("Sample input") as HTMLTextAreaElement;
    box.setSelectionRange(1, 1);
    fireEvent.keyDown(box, { key: "Enter" });
    expect(box.value).toBe("{\n  \n}");
    expect(box.selectionStart).toBe(4);
  });
});
