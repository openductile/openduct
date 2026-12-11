// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Signing in, as the studio's status says: a form where passwords are taken, a plain sentence where they are not.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { App } from "./App";

/** A fetch that answers the status and a signed-out session. */
function signedOut(status: unknown) {
  vi.stubGlobal("fetch", async (path: string) => {
    const body = path === "/api/status" ? status : { error: "sign in first" };
    return new Response(JSON.stringify(body), { status: path === "/api/status" ? 200 : 401 });
  });
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("signing in", () => {
  it("shows the form where passwords are taken", async () => {
    signedOut({ setup: false, version: "0.1.0", password_sign_in: true });
    render(<App />);
    expect(await screen.findByRole("heading", { name: "Sign in" })).toBeTruthy();
    expect(screen.getByLabelText("Password")).toBeTruthy();
  });

  it("shows the form when the studio says nothing of passwords, as before", async () => {
    signedOut({ setup: false, version: "0.1.0" });
    render(<App />);
    expect(await screen.findByLabelText("Password")).toBeTruthy();
  });

  it("asks for no password where none is taken, and offers no first-visit setup", async () => {
    signedOut({ setup: false, version: "0.1.0", password_sign_in: false });
    render(<App />);
    expect(await screen.findByText("Sign in elsewhere")).toBeTruthy();
    expect(screen.getByText(/takes no passwords/)).toBeTruthy();
    expect(screen.queryByLabelText("Password")).toBeNull();
    expect(screen.queryByText("Make the account")).toBeNull();
  });
});
