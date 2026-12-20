// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Signing in, as the studio's status says: a form where passwords are taken, a plain sentence where they are not, and
// a way in through each identity provider the studio offers.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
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

  it("offers each identity provider, and a directory's name and password", async () => {
    const asked: { path: string; body: unknown }[] = [];
    vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
      if (path === "/api/status") {
        const providers = [
          { id: "okta", name: "Okta", kind: "oidc" },
          { id: "corp", name: "Company directory", kind: "ldap" },
        ];
        return new Response(JSON.stringify({ setup: false, version: "0.3.0", password_sign_in: true, providers }));
      }
      if (path === "/sso/corp/ldap") {
        asked.push({ path, body: JSON.parse(String(init?.body)) });
        return new Response(JSON.stringify({ error: "the user name or the password is wrong" }), { status: 401 });
      }
      return new Response(JSON.stringify({ error: "sign in first" }), { status: 401 });
    });
    render(<App />);
    const okta = await screen.findByRole("link", { name: "Sign in with Okta" });
    expect(okta.getAttribute("href")).toBe("/sso/okta/start");
    expect(screen.getByText("or with this studio's own password")).toBeTruthy();
    const directory = screen.getByRole("form", { name: "Company directory" });
    fireEvent.change(directory.querySelector("input[autocomplete=username]")!, { target: { value: "ann" } });
    fireEvent.change(directory.querySelector("input[type=password]")!, { target: { value: "not it" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in with Company directory" }));
    expect(await screen.findByText("the user name or the password is wrong")).toBeTruthy();
    expect(asked).toEqual([{ path: "/sso/corp/ldap", body: { username: "ann", password: "not it" } }]);
  });

  it("asks a directory's account with two-factor sign-in on for the code next", async () => {
    vi.stubGlobal("fetch", async (path: string) => {
      if (path === "/api/status") {
        const providers = [{ id: "corp", name: "Company directory", kind: "ldap" }];
        return new Response(JSON.stringify({ setup: false, version: "0.3.0", password_sign_in: false, providers }));
      }
      if (path === "/sso/corp/ldap") return new Response(JSON.stringify({ two_factor: true, ticket: "tk" }), { status: 202 });
      return new Response(JSON.stringify({ error: "sign in first" }), { status: 401 });
    });
    render(<App />);
    const directory = await screen.findByRole("form", { name: "Company directory" });
    fireEvent.change(directory.querySelector("input[autocomplete=username]")!, { target: { value: "eve" } });
    fireEvent.change(directory.querySelector("input[type=password]")!, { target: { value: "directory secret" } });
    fireEvent.click(screen.getByRole("button", { name: "Sign in with Company directory" }));
    expect(await screen.findByLabelText("Code from your authenticator app")).toBeTruthy();
  });

  it("where no password is taken, offers the providers alone", async () => {
    signedOut({ setup: false, version: "0.3.0", password_sign_in: false, providers: [{ id: "entra", name: "Microsoft", kind: "entra" }] });
    render(<App />);
    expect(await screen.findByRole("link", { name: "Sign in with Microsoft" })).toBeTruthy();
    expect(screen.queryByText("Sign in elsewhere")).toBeNull();
    expect(screen.queryByLabelText("E-mail address")).toBeNull();
  });
});
