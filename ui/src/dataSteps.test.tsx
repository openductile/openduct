// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The data steps' forms: what a person's choices write into the step, as the engine reads it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { MoreBody, onText, onValue } from "./StepsMore";
import { DataBody } from "./StepsData";
import { summaryOf } from "./flow/look";

type Fields = Record<string, unknown>;

/** The form of a step of `kind`, its latest body kept in `seen`. */
function show(kind: string, start: Fields, Form: typeof MoreBody = MoreBody) {
  const seen: { body: Fields } = { body: start };
  function Harness() {
    const [body, setBody] = useState<Fields>(start);
    const keep = (next: Fields) => {
      seen.body = next;
      setBody(next);
    };
    return (
      <Form
        kind={kind}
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

function select(label: string): HTMLSelectElement {
  return screen.getByLabelText(label, { exact: false, selector: "select" }) as HTMLSelectElement;
}

afterEach(cleanup);

describe("merge", () => {
  it("matches two lists on fields, as a join of the kind chosen", () => {
    const seen = show("merge", { of: ["{{ steps.orders.rows }}", "{{ steps.customers.rows }}", "{{ value.more }}"] });
    fireEvent.change(select("How"), { target: { value: "match" } });
    expect(seen.body).toMatchObject({ mode: "match", on: "id" });
    expect((seen.body.of as string[]).length).toBe(2);
    fireEvent.change(screen.getByPlaceholderText("id, or customer_id = id"), { target: { value: "customer_id = id, region" } });
    expect(seen.body.on).toEqual({ customer_id: "id", region: "region" });
    fireEvent.change(select("Keep"), { target: { value: "anti" } });
    fireEvent.change(select("Several match"), { target: { value: "first" } });
    expect(seen.body).toMatchObject({ join: "anti", matches: "first" });
    expect(summaryOf("merge", { merge: seen.body })).toBe("matched on customer_id, …, anti");
    // Another mode takes the match's own settings away, so none is left for the engine to refuse.
    fireEvent.change(select("How"), { target: { value: "position" } });
    expect(seen.body.on).toBeUndefined();
    expect(seen.body.join).toBeUndefined();
    fireEvent.change(select("Lists of different lengths"), { target: { value: "keep" } });
    expect(seen.body).toMatchObject({ mode: "position", unpaired: "keep" });
  });

  it("chooses the input that has something, or the one named", () => {
    const seen = show("merge", { of: ["{{ steps.yes }}", "{{ steps.no }}"] });
    fireEvent.change(select("How"), { target: { value: "choose" } });
    expect(summaryOf("merge", { merge: seen.body })).toBe("the first of 2 with something");
    fireEvent.change(select("Take"), { target: { value: "2" } });
    expect(seen.body).toMatchObject({ mode: "choose", take: 2 });
    expect(summaryOf("merge", { merge: { of: ["a", "b"], mode: "combinations" } })).toBe("every combination of 2");
  });

  it("reads and writes the fields a match is on", () => {
    expect(onValue("id")).toBe("id");
    expect(onValue("id, email")).toEqual(["id", "email"]);
    expect(onValue("customer_id = id")).toEqual({ customer_id: "id" });
    expect(onValue(" ")).toBeUndefined();
    expect(onText({ customer_id: "id", region: "region" })).toBe("customer_id = id, region");
    expect(onText(["id", "email"])).toBe("id, email");
  });
});

describe("jwt", () => {
  it("signs, checks or reads, each with only its own settings", () => {
    const seen = show("jwt", { action: "sign", credential: "partner-key", claims: { sub: "{{ value.id }}" }, expires_in: "1h" }, DataBody);
    expect(summaryOf("jwt", { jwt: seen.body })).toBe("sign a HS256 token for 1h");
    fireEvent.change(select("Algorithm"), { target: { value: "ES256" } });
    fireEvent.change(screen.getByLabelText("Key id (kid)"), { target: { value: "key-2026" } });
    expect(seen.body).toMatchObject({ algorithm: "ES256", header: { kid: "key-2026" } });
    fireEvent.change(select("Action"), { target: { value: "verify" } });
    // A check takes no claims, header or lifetime: the engine would refuse them.
    expect(seen.body).toEqual({ action: "verify", credential: "partner-key", algorithm: "ES256" });
    fireEvent.change(screen.getByLabelText("Audience (aud)"), { target: { value: "partner.example" } });
    expect(seen.body.audience).toBe("partner.example");
    expect(summaryOf("jwt", { jwt: seen.body })).toBe("check a ES256 token");
    fireEvent.change(select("Action"), { target: { value: "decode" } });
    expect(seen.body).toEqual({ action: "decode" });
    expect(screen.queryByText("Credential")).toBeNull();
    // Back to the default algorithm: the setting is left out.
    fireEvent.change(select("Action"), { target: { value: "sign" } });
    fireEvent.change(select("Algorithm"), { target: { value: "HS256" } });
    expect(seen.body.algorithm).toBeUndefined();
  });
});

describe("markdown", () => {
  it("writes Markdown as HTML, or HTML as Markdown, and keeps HTML only when asked", () => {
    const seen = show("markdown", { to: "html", text: "{{ steps.draft.answer }}" }, DataBody);
    expect(summaryOf("markdown", { markdown: seen.body })).toBe("{{ steps.draft.answer }} as HTML");
    fireEvent.change(select("HTML inside it"), { target: { value: "keep" } });
    expect(seen.body.raw_html).toBe("keep");
    fireEvent.change(select("Write"), { target: { value: "markdown" } });
    // HTML to Markdown has no raw_html: the engine would refuse it.
    expect(seen.body).toEqual({ to: "markdown", text: "{{ steps.draft.answer }}" });
    expect(screen.queryByLabelText("HTML inside it", { exact: false })).toBeNull();
  });
});

describe("compare", () => {
  it("names the fields to match on, to compare and to leave out", () => {
    const seen = show("compare", { a: "{{ steps.crm.rows }}", b: "{{ steps.sheet.rows }}", on: "id" }, DataBody);
    fireEvent.change(screen.getByLabelText("Matched on"), { target: { value: "email = Email" } });
    fireEvent.change(screen.getByLabelText("Never compare"), { target: { value: "updated_at, synced" } });
    fireEvent.click(screen.getByLabelText("Compare as text", { exact: false }));
    expect(seen.body).toMatchObject({ on: { email: "Email" }, ignore: ["updated_at", "synced"], loosely: true });
    fireEvent.change(screen.getByLabelText("Never compare"), { target: { value: "" } });
    expect(seen.body.ignore).toBeUndefined();
    expect(summaryOf("compare", { compare: seen.body })).toBe("{{ steps.crm.ro… and {{ steps.sheet.… on email = Email");
  });
});

describe("compare against last time", () => {
  it("swaps the second list for what is kept, and writes rules the engine reads", () => {
    const seen = show("compare", { a: "{{ steps.read.items }}", b: "{{ value.after }}", on: "site" }, DataBody);
    fireEvent.change(screen.getByLabelText("Compare with"), { target: { value: "last_time" } });
    expect(seen.body).toEqual({ a: "{{ steps.read.items }}", on: "site", against: "last_time" });
    expect(screen.queryByLabelText("List B", { exact: false })).toBeNull();
    fireEvent.change(screen.getByLabelText("Keep the list"), { target: { value: "table" } });
    fireEvent.change(screen.getByLabelText("Table"), { target: { value: "brand_snapshots" } });
    fireEvent.change(screen.getByLabelText("Versions kept"), { target: { value: "30" } });
    fireEvent.change(screen.getByLabelText("Gone after"), { target: { value: "3" } });
    fireEvent.click(screen.getByLabelText("Tell the first run", { exact: false }));
    expect(seen.body).toMatchObject({ keep: { table: "brand_snapshots", history: 30 }, gone_after: 3, report_first: true });
    fireEvent.click(screen.getByText("Add a rule"));
    expect(seen.body.rules).toEqual({ field_1: "set" });
    fireEvent.change(screen.getByLabelText("Field 1"), { target: { value: "price" } });
    fireEvent.change(screen.getByLabelText("Compared as"), { target: { value: "number" } });
    fireEvent.change(screen.getByLabelText("Alike within 1"), { target: { value: "1%" } });
    expect(seen.body.rules).toEqual({ price: { as: "number", within: "1%" } });
    fireEvent.change(screen.getByLabelText("Compared as"), { target: { value: "text" } });
    fireEvent.click(screen.getByLabelText("Capitals don't count"));
    expect(seen.body.rules).toEqual({ price: { as: "text", case: false } });
    expect(summaryOf("compare", { compare: seen.body })).toBe("{{ steps.read.items }} since last time, by site");
    // Back to two lists: what only goes with last time is left out.
    fireEvent.change(screen.getByLabelText("Compare with"), { target: { value: "list" } });
    expect(seen.body).toEqual({ a: "{{ steps.read.items }}", on: "site", rules: { price: { as: "text", case: false } }, b: "{{ value.after }}" });
    fireEvent.click(screen.getByLabelText("Remove rule 1"));
    expect(seen.body.rules).toBeUndefined();
  });
});

describe("only_new", () => {
  it("passes new keys, or higher ones, and can forget instead", () => {
    const seen = show("only_new", { items: "{{ steps.orders.rows }}", key: "{{ item.id }}" }, DataBody);
    expect(summaryOf("only_new", { only_new: seen.body })).toBe("{{ steps.orders.rows … by {{ item.id }}");
    fireEvent.change(screen.getByLabelText("Remember"), { target: { value: "5000" } });
    expect(seen.body.remember).toBe(5000);
    fireEvent.change(screen.getByLabelText("Forget after"), { target: { value: "30d" } });
    expect(seen.body.forget_after).toBe("30d");
    // Higher numbers remember only the highest, never forgotten: no remember or forget_after for the engine to refuse.
    fireEvent.change(select("Pass"), { target: { value: "higher" } });
    expect(seen.body).toEqual({ items: "{{ steps.orders.rows }}", key: "{{ item.id }}", keep: "higher" });
    expect(screen.queryByLabelText("Remember")).toBeNull();
    expect(screen.queryByLabelText("Forget after")).toBeNull();
    fireEvent.change(screen.getByLabelText("History"), { target: { value: "orders" } });
    fireEvent.click(screen.getByText("Forget the history instead"));
    expect(seen.body).toEqual({ clear: true, history: "orders" });
    expect(summaryOf("only_new", { only_new: seen.body })).toBe("forget orders");
    fireEvent.click(screen.getByText("Pass new items instead"));
    expect(seen.body).toMatchObject({ history: "orders", key: "{{ item.id }}" });
  });
});
