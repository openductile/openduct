// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A data table as an agent's tool in the builder, against a stand-in API: added reading only, its actions, rows,
// columns and most rows written as the engine reads them, and a person asked first only before a change.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard } from "./Steps";

const orders = {
  id: "t1",
  name: "orders",
  columns: [
    { name: "customer_id", type: "text" },
    { name: "order_no", type: "text" },
    { name: "status", type: "text" },
    { name: "note", type: "text" },
  ],
  rows: 4,
  bytes: 300,
  created: 1,
  updated: 1,
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const card = (tools: unknown[], more: Record<string, unknown> = {}) => {
  vi.stubGlobal("fetch", async (path: string) =>
    path === "/api/tables" ? new Response(JSON.stringify({ tables: [orders], limits: {} }), { status: 200 }) : new Response(JSON.stringify({ error: "not here" }), { status: 404 }),
  );
  const changed = vi.fn();
  const step: Step = { name: "desk", agent: { credential: "model", input: "{{ value.text }}", tools, ...more } };
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const agentOf = (changed: ReturnType<typeof vi.fn>) => (changed.mock.calls.at(-1)![0] as Step).agent as Record<string, unknown>;
const toolsOf = (changed: ReturnType<typeof vi.fn>) => agentOf(changed).tools as Record<string, unknown>[];

const tool = (table: Record<string, unknown>) => ({ name: "orders", description: "The asking customer's orders.", table });

describe("a data table as an agent's tool", () => {
  it("is added reading only, with no arguments of its own to write and no retry", () => {
    const added = card([]);
    fireEvent.change(screen.getByLabelText("Add a tool"), { target: { value: "table" } });
    expect(toolsOf(added)[0]).toEqual({ name: "tool_1", description: "", table: { name: "", actions: ["get"] } });
    cleanup();
    card([tool({ name: "orders", actions: ["get"] })]);
    expect(document.querySelector(".tool .kind-chip")?.textContent).toBe("A data table");
    expect(screen.queryByText("Arguments the model fills")?.closest("details")?.hidden).toBe(true);
    expect(within(document.querySelector(".tool") as HTMLElement).queryByText("When it fails")).toBeNull();
    expect(screen.queryByLabelText(/asks a person/)).toBeNull();
  });

  it("writes what the model may do, the rows it reaches, the columns it sees and the most rows", async () => {
    const changed = card([tool({ name: "orders", actions: ["get"] })]);
    fireEvent.click(screen.getByLabelText("add a row"));
    expect(toolsOf(changed)[0]!.table).toEqual({ name: "orders", actions: ["get", "insert"] });
    fireEvent.click(screen.getByLabelText("Only the rows where"));
    expect((toolsOf(changed)[0]!.table as Record<string, unknown>).where).toEqual({ customer_id: "{{ value.customer_id }}" });
    fireEvent.change(screen.getByPlaceholderText("10"), { target: { value: "5" } });
    expect((toolsOf(changed)[0]!.table as Record<string, unknown>).max_rows).toBe(5);
    await waitFor(() => expect(screen.getByLabelText("note")).toBeTruthy());
    fireEvent.click(screen.getByLabelText("note"));
    expect((toolsOf(changed)[0]!.table as Record<string, unknown>).columns).toEqual(["customer_id", "order_no", "status"]);
  });

  it("keeps the table's own columns written in YAML, and shows ids alone with every column unticked", async () => {
    const changed = card([tool({ name: "orders", columns: ["order_no", "created_at"] })]);
    await waitFor(() => expect(screen.getByLabelText("order_no")).toBeTruthy());
    fireEvent.click(screen.getByLabelText("status"));
    expect((toolsOf(changed)[0]!.table as Record<string, unknown>).columns).toEqual(["order_no", "status", "created_at"]);
    cleanup();
    const none = card([tool({ name: "orders", columns: ["order_no"] })]);
    await waitFor(() => expect(screen.getByLabelText("order_no")).toBeTruthy());
    fireEvent.click(screen.getByLabelText("order_no"));
    expect((toolsOf(none)[0]!.table as Record<string, unknown>).columns).toEqual(["id"]);
  });

  it("asks for an upsert's key, and drops it with the upsert", () => {
    const changed = card([tool({ name: "orders", actions: ["get", "upsert"], key: ["order_no"] })]);
    expect((screen.getByPlaceholderText("order_no") as HTMLInputElement).value).toBe("order_no");
    fireEvent.click(screen.getByLabelText("add or change a row by a key"));
    expect(toolsOf(changed)[0]!.table).toEqual({ name: "orders", actions: ["get"] });
  });

  it("asks a person before each change, and not once it only reads", () => {
    const changed = card([tool({ name: "orders", actions: ["get", "update"] })]);
    fireEvent.click(screen.getByLabelText("asks a person before each change"));
    expect(agentOf(changed).approve).toEqual(["orders"]);
    cleanup();
    const reads = card([tool({ name: "orders", actions: ["get", "update"] })], { approve: ["orders"], allow: ["orders_get"] });
    fireEvent.change(screen.getByPlaceholderText("10"), { target: { value: "3" } });
    expect(agentOf(reads).allow).toEqual(["orders_get"]);
    expect(agentOf(reads).approve).toEqual(["orders"]);
    cleanup();
    const left = card([tool({ name: "orders", actions: ["get", "update"] })], { approve: ["orders"], allow: ["orders_get"] });
    fireEvent.click(screen.getByLabelText("change rows"));
    expect(agentOf(left).approve).toBeUndefined();
    expect(agentOf(left).allow).toBeUndefined();
  });

  it("keeps a table step the model fills as it was", () => {
    card([{ name: "find", description: "Finds an order.", parameters: { type: "object", properties: {} }, table: { name: "orders", action: "get" } }]);
    expect(document.querySelector(".tool .kind-chip")?.textContent).toBe("A table step");
    expect(screen.queryByText("What it may do")).toBeNull();
    expect(screen.getByText("Arguments the model fills").closest("details")?.hidden).toBe(false);
  });
});
