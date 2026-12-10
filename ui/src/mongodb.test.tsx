// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The MongoDB step in the builder: each action writes only its own settings, documents are JSON with values in {{ }},
// and every document of a collection is changed only when said.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard, fresh } from "./Steps";
import { summaryOf } from "./flow/look";

function card(step: Step) {
  const changed: Step[] = [];
  const noop = () => undefined;
  render(<StepCard step={step} taken={new Set()} onChange={(s) => changed.push(s)} onRemove={noop} onUp={noop} onDown={noop} />);
  return changed;
}

const body = (s: Step | undefined) => (s?.mongodb ?? {}) as Record<string, unknown>;

afterEach(cleanup);

describe("the MongoDB step", () => {
  it("starts as a find of the open orders, retried as a step that reaches a server", () => {
    expect(fresh("mongodb", new Set())).toEqual({
      name: "mongodb_1",
      mongodb: { credential: "", collection: "shop.orders", action: "find", filter: { status: "open" } },
      retry: { attempts: 3, wait: "5s" },
    });
    expect(summaryOf("mongodb", { name: "q", mongodb: { action: "update", collection: "shop.orders" } })).toBe("update shop.orders");
  });

  it("keeps only the settings the action takes, and starts the ones it needs", () => {
    const changed = card({ name: "q", mongodb: { credential: "m", collection: "shop.orders", action: "find", filter: { a: 1 }, sort: { a: -1 }, limit: 5 } });
    fireEvent.change(screen.getByLabelText("What it does"), { target: { value: "update" } });
    expect(body(changed.at(-1))).toEqual({ credential: "m", collection: "shop.orders", action: "update", filter: { a: 1 }, update: { $set: { status: "paid" } } });
    cleanup();
    const again = card({ name: "q", mongodb: { credential: "m", collection: "shop.orders", action: "find" } });
    fireEvent.change(screen.getByLabelText("What it does"), { target: { value: "aggregate" } });
    expect(body(again.at(-1)).pipeline).toEqual([{ $match: { status: "open" } }, { $count: "open" }]);
  });

  it("writes JSON once it is JSON, and says so until then; a formula gives the whole filter", () => {
    const changed = card({ name: "q", mongodb: { credential: "m", collection: "a.b", action: "find" } });
    const filter = screen.getByLabelText(/Which documents/);
    fireEvent.change(filter, { target: { value: '{"total": {"$gt": ' } });
    expect(screen.getByText(/Not JSON yet/)).toBeTruthy();
    expect(changed).toEqual([]);
    fireEvent.change(filter, { target: { value: '{"total": {"$gt": "{{ value.min }}"}}' } });
    expect(body(changed.at(-1)).filter).toEqual({ total: { $gt: "{{ value.min }}" } });
    expect(screen.queryByText(/Not JSON yet/)).toBeNull();
    fireEvent.change(filter, { target: { value: "{{ value.match }}" } });
    expect(body(changed.at(-1)).filter).toBe("{{ value.match }}");
  });

  it("inserts one document or several", () => {
    const changed = card({ name: "q", mongodb: { credential: "m", collection: "a.b", action: "insert", document: { n: 1 } } });
    fireEvent.click(screen.getByText("Insert several documents"));
    expect(body(changed.at(-1))).toEqual({ credential: "m", collection: "a.b", action: "insert", documents: [{ n: 1 }] });
  });

  it("changes every document of a collection only when said", () => {
    const changed = card({ name: "q", mongodb: { credential: "m", collection: "a.b", action: "delete", filter: {} } });
    expect(screen.queryByText(/every document of the collection/)).toBeNull();
    fireEvent.click(screen.getByLabelText(/Every document that matches/));
    expect(body(changed.at(-1)).many).toBe(true);
    cleanup();
    const both = card({ name: "q", mongodb: { credential: "m", collection: "a.b", action: "delete", filter: {}, many: true, all: true } });
    fireEvent.click(screen.getByLabelText(/Every document that matches/));
    expect(body(both.at(-1))).toEqual({ credential: "m", collection: "a.b", action: "delete", filter: {} });
  });
});
