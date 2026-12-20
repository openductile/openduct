// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Testing safely on the page, against a stand-in API: a test workspace's list and test customers saved, the sends
// held and the daily check shown, Try the guard run and kept, and a credential's production-account mark.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { ProductionMark, TestingSafely } from "./TestingSafely";

type Answer = { status?: number; body: unknown };

function stand_in(routes: Record<string, Answer | ((body: unknown) => Answer)>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    const body = init.body ? JSON.parse(String(init.body)) : undefined;
    sent.push({ route, body });
    const found = routes[route];
    const answer = typeof found === "function" ? found(body) : (found ?? { status: 404, body: { error: "no such request" } });
    return new Response(JSON.stringify(answer.body), { status: answer.status ?? 200 });
  });
  return sent;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const settings = {
  environment: "test",
  holds: true,
  allow: { phones: ["+15550111"], emails: [], domains: ["team.example"], chats: [] },
  mark: true,
  allow_raw: [],
  identities: [{ name: "ZZ Test", phones: ["+15550142"], emails: ["zz.test@shop.example"], ids: [] }],
  checks: [],
  updated: 1,
  by: "ada@example.com",
};
const held = { hours: 24, held: 2, workflows: [{ id: "w1", name: "Confirm booking", held: 2, last_at: 1, steps: [{ step: "text", why: "not on the test list", held: 2 }] }] };
const seen = { days: 1, drift: 1, workflows: [{ id: "w2", name: "New contact text", runs: 1, sends: 1, tagged_test: false, drift: true }] };

describe("Testing safely", () => {
  it("shows the list, the sends held and the daily check, and saves the list and the test customers", async () => {
    const sent = stand_in({
      "GET /api/testing/settings": { body: settings },
      "GET /api/testing/held?hours=24": { body: held },
      "GET /api/testing/seen?days=1": { body: seen },
      "PUT /api/testing/settings": (body) => ({ body: { ...settings, ...(body as object) } }),
      "GET /api/workflows": { body: { workflows: [{ id: "w1", name: "Confirm booking", active: false, trigger: "manual" }] } },
    });
    render(<TestingSafely workspace="w" admin canEdit />);
    expect(await screen.findByText(/This is a test workspace: its runs reach only the people below/)).toBeTruthy();
    expect((screen.getByLabelText("Phone numbers") as HTMLTextAreaElement).value).toBe("+15550111");
    expect((screen.getByLabelText("Test customers") as HTMLTextAreaElement).value).toBe("ZZ Test; +15550142; zz.test@shop.example");
    expect(await screen.findByText(/2 sends held: Confirm booking \(2\)/)).toBeTruthy();
    expect(screen.getByText(/New contact text: 1 run for a test customer, 1 send to one - not tagged test/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Phone numbers"), { target: { value: "+15550111\n+44 20 7946 0123" } });
    fireEvent.change(screen.getByLabelText("Let these hosts through"), { target: { value: "api.twilio.com" } });
    fireEvent.change(screen.getByLabelText("Test customers"), { target: { value: "ZZ Test; +1 555 0142; zz.test@shop.example; crm-0042" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await screen.findByText("Saved: the guard uses it from the next send");
    expect(sent.find((s) => s.route === "PUT /api/testing/settings")?.body).toEqual({
      allow: { phones: ["+15550111", "+44 20 7946 0123"], emails: [], domains: ["team.example"], chats: [] },
      allow_raw: ["api.twilio.com"],
      identities: [{ name: "ZZ Test", phones: ["+1 555 0142"], emails: ["zz.test@shop.example"], ids: ["crm-0042"] }],
    });
  });

  it("tries the guard and keeps the check, and says when a send went", async () => {
    const sent = stand_in({
      "GET /api/testing/settings": { body: settings },
      "GET /api/testing/held?hours=24": { body: { hours: 24, held: 0, workflows: [] } },
      "GET /api/testing/seen?days=1": { body: { days: 1, drift: 0, workflows: [] } },
      "GET /api/workflows": { body: { workflows: [{ id: "w1", name: "Confirm booking", active: false, trigger: "manual" }] } },
      "POST /api/testing/try": (body) => ({
        body: (body as { keep?: boolean }).keep
          ? { passed: true, checks: [{ passed: true, said: "every send held (1)", held: [{ step: "text", why: "not on the test list" }], went: [], workflow: { id: "w1", name: "Confirm booking" }, label: "new customer" }] }
          : { passed: false, checks: [{ passed: false, said: "not held: text", held: [], went: ["text"], workflow: { id: "w1", name: "Confirm booking" }, label: "" }] },
      }),
    });
    render(<TestingSafely workspace="w" admin={false} canEdit />);
    await screen.findByText("Try the guard", { selector: "h3" });
    expect((screen.getByLabelText("Phone numbers") as HTMLTextAreaElement).disabled).toBe(true);
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    await waitFor(() => expect((screen.getByLabelText("Workflow to try") as HTMLSelectElement).value).toBe("w1"));
    fireEvent.click(screen.getByRole("button", { name: "Try the guard" }));
    expect(await screen.findByText("Confirm booking: not held: text")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("The record it runs on"), { target: { value: '{"phone": "+1 555 0123"}' } });
    fireEvent.change(screen.getByLabelText("What the check is of"), { target: { value: "new customer" } });
    fireEvent.click(screen.getByRole("button", { name: "Try and keep" }));
    expect(await screen.findByText("Confirm booking (new customer): every send held (1)")).toBeTruthy();
    expect(sent.filter((s) => s.route === "POST /api/testing/try").map((s) => s.body)).toEqual([
      { workflow: "w1", input: {}, label: "", keep: false },
      { workflow: "w1", input: { phone: "+1 555 0123" }, label: "new customer", keep: true },
    ]);
  });

  it("says a production workspace's sends go as always, and offers no guard check", async () => {
    stand_in({
      "GET /api/testing/settings": { body: { ...settings, environment: "production", holds: false } },
      "GET /api/testing/held?hours=24": { body: { hours: 24, held: 0, workflows: [] } },
      "GET /api/testing/seen?days=1": { body: { days: 1, drift: 0, workflows: [] } },
    });
    render(<TestingSafely workspace="w" admin canEdit />);
    expect(await screen.findByText(/This workspace's sends go as they always do/)).toBeTruthy();
    expect(screen.queryByText("Try the guard", { selector: "h3" })).toBeNull();
  });
});

describe("A production account", () => {
  it("is shown with a badge, marked or recognised, and an admin marks it", async () => {
    const sent = stand_in({ "POST /api/credentials/billing/production": { body: { name: "billing", production: true } } });
    const changed = vi.fn();
    const { rerender } = render(
      <ProductionMark credential={{ name: "billing", kind: "stripe", fields: ["secret_key"], updated: 1, recognised: { live: true, words: "a live Stripe key" } }} canEdit onChanged={changed} setTrouble={() => {}} />,
    );
    expect(screen.getByText("Production account").getAttribute("title")).toBe("Recognised: a live Stripe key");
    fireEvent.click(screen.getByRole("button", { name: "Mark production account" }));
    await waitFor(() => expect(changed).toHaveBeenCalled());
    expect(sent[0]?.body).toEqual({ production: true });
    rerender(<ProductionMark credential={{ name: "sandbox", kind: "stripe", fields: [], updated: 1, recognised: { live: false, words: "a Stripe test key" } }} canEdit={false} onChanged={changed} setTrouble={() => {}} />);
    expect(screen.getByText("Test account")).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
  });
});
