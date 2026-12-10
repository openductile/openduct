// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What runs cost, against a stand-in API: a run shown with its tokens and - where there are prices - the sum; a
// workflow's cost by day; and the price list, which the installation's admin sets.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import type { Run } from "./api";
import { CostStat, PricesSettings } from "./Cost";
import { RunView } from "./Editor";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const SAYS = "about 1.7 cents (prices set 2026-12-06)";

describe("what a run cost", () => {
  it("is said beside its tokens when its models have a price, and tokens only when they have none", () => {
    const run = (cost?: Run["cost"]) => ({ status: "done", error: null, ms: 3, steps: [], cost }) as Run;
    render(<RunView run={run({ tokens_in: 1200, tokens_out: 96, amount: 0.017, currency: "USD", prices_set: "2026-12-06", says: SAYS, each: { says: "about 0.85 cents each", unit: "tickets answered" } })} />);
    expect(screen.getByText("1,296 AI tokens (1,200 in, 96 out)")).toBeTruthy();
    expect(screen.getByText(`- ${SAYS}`)).toBeTruthy();
    expect(screen.getByText("- about 0.85 cents each (tickets answered)")).toBeTruthy();
    cleanup();
    // Tokens of a model the list has no price for: no sum is made up.
    render(<RunView run={run({ tokens_in: 9, tokens_out: 4, unpriced_tokens: 13 })} />);
    expect(screen.getByText("13 AI tokens (9 in, 4 out)")).toBeTruthy();
    expect(screen.queryByText(/about/)).toBeNull();
    cleanup();
    // A run with no cost given (no prices set, or no model asked) says nothing of one.
    render(<RunView run={run()} />);
    expect(screen.queryByText(/AI tokens/)).toBeNull();
  });

  it("is added up for a workflow, in all and by day", () => {
    render(
      <CostStat
        cost={{ runs: 3, priced: true, tokens_in: 35000, tokens_out: 3500, amount: 0.042, currency: "USD", prices_set: "2026-12-06", says: "about 4.2 cents (prices set 2026-12-06)", each: { says: "about 0.38 cents each", unit: "tickets answered" },
          by_day: [{ day: "2026-12-06", runs: 2, tokens_in: 30000, tokens_out: 3000, says: "about 3.6 cents (prices set 2026-12-06)" }] }}
      />,
    );
    expect(screen.getByText("about 4.2 cents")).toBeTruthy();
    expect(screen.getByText("for 3 runs that asked a model (prices set 2026-12-06), about 0.38 cents each")).toBeTruthy();
    expect(screen.getByText("2026-12-06: 33,000 tokens, about 3.6 cents")).toBeTruthy();
    cleanup();
    const { container } = render(<CostStat cost={{ runs: 3, priced: false, tokens_in: 9, tokens_out: 4, by_day: [] }} />);
    expect(container.textContent).toBe("");
  });
});

describe("the installation's prices", () => {
  it("start empty, and are set by its admin: a model, and a million tokens in and out", async () => {
    const sent: unknown[] = [];
    vi.stubGlobal("fetch", async (_path: string, init: RequestInit = {}) => {
      if ((init.method ?? "GET") === "GET") return new Response(JSON.stringify({ currency: "", prices: [] }), { status: 200 });
      const body = JSON.parse(String(init.body)) as { currency: string; prices: { model: string; input: number; output: number }[] };
      sent.push(body);
      if (body.prices.some((p) => Number.isNaN(p.input) || p.input < 0))
        return new Response(JSON.stringify({ error: "prices[0].input: the price of a million tokens, a number from 0 to 1000000" }), { status: 422 });
      return new Response(JSON.stringify({ currency: body.currency, prices: body.prices.map((p) => ({ ...p, set: "2026-12-06" })) }), { status: 200 });
    });
    render(<PricesSettings />);
    await waitFor(() => expect(screen.getByRole("button", { name: "Add a model" })).toBeTruthy());
    expect(screen.queryByLabelText("Model")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Add a model" }));
    fireEvent.change(screen.getByLabelText("Model"), { target: { value: "small-1" } });
    fireEvent.change(screen.getByLabelText("Price in"), { target: { value: "-1" } });
    fireEvent.change(screen.getByLabelText("Price out"), { target: { value: "0.6" } });
    fireEvent.click(screen.getByRole("button", { name: "Save the prices" }));
    expect(await screen.findByText(/prices\[0\].input: the price of a million tokens/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Price in"), { target: { value: "0.15" } });
    fireEvent.click(screen.getByRole("button", { name: "Save the prices" }));
    expect(await screen.findByText("2026-12-06")).toBeTruthy();
    // A cache price left empty is not sent: those tokens are priced as tokens in.
    expect(JSON.parse(JSON.stringify(sent[1]))).toEqual({ currency: "USD", prices: [{ model: "small-1", input: 0.15, output: 0.6 }] });
    fireEvent.change(screen.getByLabelText("Price read from a cache"), { target: { value: "0.015" } });
    fireEvent.click(screen.getByRole("button", { name: "Save the prices" }));
    await waitFor(() => expect(sent.length).toBe(3));
    expect(JSON.parse(JSON.stringify(sent[2]))).toEqual({ currency: "USD", prices: [{ model: "small-1", input: 0.15, output: 0.6, cache_read: 0.015 }] });
    expect(screen.getByText(/Every run is shown with its cost from now on/)).toBeTruthy();
  });
});
