// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Passwords people type for an account - the first account's, at sign-in, a new one in Settings, a first one for
// someone added - against a stand-in API: hidden as they are typed, shown and hidden again by the button beside them,
// whose name says which it will do, still password fields to a browser's password manager, and sent as typed whether
// shown or not. A credential's secret stays hidden, with nothing that shows it.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { App } from "./App";
import { Members } from "./Members";
import { Password } from "./Settings";

type Answer = { status?: number; body: unknown };

function stand_in(routes: Record<string, Answer>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
    const answer = routes[route] ?? { status: 404, body: { error: "no such request" } };
    return new Response(JSON.stringify(answer.body), { status: answer.status ?? 200 });
  });
  return sent;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** `field`, hidden, and its button, which names `what`: shown by one click, hidden again by the next. */
function showsAndHides(field: HTMLInputElement, what: string) {
  expect(field.type).toBe("password");
  const show = screen.getByRole("button", { name: `Show ${what}` });
  expect((show as HTMLButtonElement).type).toBe("button");
  expect(show.getAttribute("aria-controls")).toBe(field.id);
  // Reached from the keyboard, as any button is.
  show.focus();
  expect(document.activeElement).toBe(show);
  fireEvent.click(show);
  expect(field.type).toBe("text");
  expect(field.getAttribute("spellcheck")).toBe("false");
  const hide = screen.getByRole("button", { name: `Hide ${what}` });
  expect(hide).toBe(show);
  expect(screen.queryByRole("button", { name: `Show ${what}` })).toBeNull();
  fireEvent.click(hide);
  expect(field.type).toBe("password");
  expect(screen.getByRole("button", { name: `Show ${what}` })).toBe(show);
}

describe("the first account", () => {
  it("hides the password as it is typed, shows it on asking, and makes the account with it either way", async () => {
    const sent = stand_in({
      "GET /api/status": { body: { setup: true, version: "0.2.0" } },
      "POST /api/setup": { status: 400, body: { error: "stop here" } },
    });
    render(<App />);
    fireEvent.change(await screen.findByLabelText("Your name"), { target: { value: "Ada" } });
    fireEvent.change(screen.getByLabelText("E-mail address"), { target: { value: "ada@example.com" } });
    const field = screen.getByLabelText(/^Password/) as HTMLInputElement;
    expect(field.autocomplete).toBe("new-password");
    expect(field.minLength).toBe(10);
    expect(field.required).toBe(true);
    expect(screen.getByText("at least 10 characters")).toBeTruthy();
    fireEvent.change(field, { target: { value: "correct horse battery" } });
    showsAndHides(field, "password");
    // Showing it sends nothing; shown, the account is made with what was typed.
    expect(sent.some((s) => s.route === "POST /api/setup")).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Show password" }));
    fireEvent.click(screen.getByText("Make the account"));
    await waitFor(() => expect(sent.find((s) => s.route === "POST /api/setup")?.body).toEqual({ name: "Ada", email: "ada@example.com", password: "correct horse battery" }));
    expect(await screen.findByText("stop here")).toBeTruthy();
  });
});

describe("signing in", () => {
  it("hides the password, says it is the present one, and shows it on asking", async () => {
    const sent = stand_in({
      "GET /api/status": { body: { setup: false, version: "0.2.0" } },
      "GET /api/session": { status: 401, body: { error: "not signed in" } },
      "POST /api/sign-in": { status: 401, body: { error: "wrong e-mail address or password" } },
    });
    render(<App />);
    fireEvent.change(await screen.findByLabelText("E-mail address"), { target: { value: "ada@example.com" } });
    const field = screen.getByLabelText("Password") as HTMLInputElement;
    expect(field.autocomplete).toBe("current-password");
    fireEvent.change(field, { target: { value: "correct horse battery" } });
    showsAndHides(field, "password");
    fireEvent.click(screen.getByRole("button", { name: "Sign in" }));
    expect(await screen.findByText("wrong e-mail address or password")).toBeTruthy();
    expect(sent.find((s) => s.route === "POST /api/sign-in")?.body).toEqual({ email: "ada@example.com", password: "correct horse battery" });
  });
});

describe("a new password", () => {
  it("hides both, each with its own button, and changes it with what was typed", async () => {
    const sent = stand_in({ "POST /api/password": { body: {} } });
    render(<Password />);
    const present = screen.getByLabelText("Present password") as HTMLInputElement;
    const next = screen.getByLabelText("New password") as HTMLInputElement;
    expect([present.autocomplete, next.autocomplete]).toEqual(["current-password", "new-password"]);
    fireEvent.change(present, { target: { value: "old horse battery" } });
    fireEvent.change(next, { target: { value: "new horse battery" } });
    showsAndHides(present, "present password");
    showsAndHides(next, "new password");
    // One shown leaves the other hidden.
    fireEvent.click(screen.getByRole("button", { name: "Show new password" }));
    expect([present.type, next.type]).toEqual(["password", "text"]);
    fireEvent.click(screen.getByRole("button", { name: /Change/ }));
    expect(await screen.findByText("Password changed.")).toBeTruthy();
    expect(sent.find((s) => s.route === "POST /api/password")?.body).toEqual({ password: "old horse battery", new_password: "new horse battery" });
  });
});

describe("someone added", () => {
  it("is given a first password that is hidden, and shown on asking", async () => {
    const sent = stand_in({
      "GET /api/workspaces/w1/members": { body: { members: [] } },
      "POST /api/workspaces/w1/members": { status: 201, body: {} },
    });
    render(<Members workspace="w1" me="u1" />);
    fireEvent.change(screen.getByLabelText("E-mail address"), { target: { value: "bo@example.com" } });
    const field = screen.getByLabelText("First password") as HTMLInputElement;
    expect(field.autocomplete).toBe("new-password");
    fireEvent.change(field, { target: { value: "first horse battery" } });
    showsAndHides(field, "first password");
    fireEvent.click(screen.getByRole("button", { name: /Add/ }));
    await waitFor(() => expect(sent.find((s) => s.route === "POST /api/workspaces/w1/members")?.body).toEqual({ email: "bo@example.com", name: "", password: "first horse battery", role: "editor" }));
  });
});
