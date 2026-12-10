// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The openduct step's form: what a person's choices write into the step, as the engine reads it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { OwnApiBody, freshOwnApi } from "./StepsOwnApi";
import { summaryOf } from "./flow/look";

type Fields = Record<string, unknown>;

function show(start: Fields) {
  const seen: { body: Fields } = { body: start };
  function Harness() {
    const [body, setBody] = useState<Fields>(start);
    const keep = (next: Fields) => {
      seen.body = next;
      setBody(next);
    };
    return (
      <OwnApiBody
        fields={body}
        set={(n, v) => {
          const next = { ...seen.body, [n]: v };
          if (v === undefined) delete next[n];
          keep(next);
        }}
        setBody={(v) => keep(v as Fields)}
      />
    );
  }
  render(<Harness />);
  return seen;
}

afterEach(cleanup);

describe("openduct", () => {
  it("lists failed runs to start with, and each action keeps only its own settings", () => {
    const start = freshOwnApi("watch").openduct as Fields;
    expect(start).toEqual({ credential: "", action: "list_runs", status: "failed" });
    const seen = show({ ...start, credential: "studio" });
    fireEvent.change(screen.getByPlaceholderText("{{ Today() }}"), { target: { value: "{{ Today() }}" } });
    expect(seen.body).toEqual({ credential: "studio", action: "list_runs", status: "failed", since: "{{ Today() }}" });
    fireEvent.change(screen.getByLabelText("Action", { exact: false, selector: "select" }), { target: { value: "turn_off" } });
    expect(seen.body).toEqual({ credential: "studio", action: "turn_off" });
    fireEvent.change(screen.getByPlaceholderText("{{ item.id }}"), { target: { value: "{{ item.id }}" } });
    expect(seen.body).toEqual({ credential: "studio", action: "turn_off", workflow: "{{ item.id }}" });
    expect(summaryOf("openduct", { openduct: seen.body })).toBe("Make a workflow a draft: {{ item.id }}");
  });

  it("a run's input is JSON when it reads as JSON, a formula otherwise", () => {
    const seen = show({ credential: "studio", action: "run", workflow: "w1" });
    const input = screen.getByPlaceholderText('{"order": "{{ value.id }}"}');
    fireEvent.change(input, { target: { value: '{"order": "{{ value.id }}"}' } });
    expect(seen.body.input).toEqual({ order: "{{ value.id }}" });
    fireEvent.change(input, { target: { value: "{{ value.order }}" } });
    expect(seen.body.input).toBe("{{ value.order }}");
    expect(summaryOf("openduct", { openduct: seen.body })).toBe("Start a run: w1");
  });

  it("lists the credentials with nothing but the token's credential", () => {
    const seen = show({ credential: "studio", action: "list_runs", status: "failed", workflow: "w1", limit: 20 });
    fireEvent.change(screen.getByLabelText("Action", { exact: false, selector: "select" }), { target: { value: "list_credentials" } });
    expect(seen.body).toEqual({ credential: "studio", action: "list_credentials" });
    expect(screen.queryByPlaceholderText("{{ item.id }}")).toBeNull();
    expect(summaryOf("openduct", { openduct: seen.body })).toBe("List the credentials");
  });
});
