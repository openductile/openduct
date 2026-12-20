// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Two-factor sign-in's pages, against a stand-in API: turning it on shows the key and then the recovery codes once;
// a directory's account confirms with its user name and password there; the sign-in's code step sends the ticket with
// a code or a recovery code; a workspace admin's switch.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { CodeStep, RequireTwoFactor, TwoFactorSettings } from "./TwoFactor";

type Asked = { path: string; body: Record<string, unknown> };

function stand_in(answer: (path: string) => { status?: number; body: unknown }) {
  const asked: Asked[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit) => {
    asked.push({ path, body: init?.body ? JSON.parse(String(init.body)) : {} });
    const { status, body } = answer(path);
    return new Response(JSON.stringify(body), { status: status ?? 200 });
  });
  return asked;
}

const session = { account: { id: "u1", email: "ada@example.com", name: "Ada", admin: true, two_factor: true }, workspaces: [], csrf: "t" };

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("two-factor sign-in", () => {
  it("is turned on with the password, the key and a first code, and shows the recovery codes once", async () => {
    const asked = stand_in((path) =>
      path.endsWith("/start")
        ? { body: { key: "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP", uri: "otpauth://totp/OpenDuct%3Aada%40example.com?secret=JBSW" } }
        : { body: { ...session, recovery_codes: ["AAAA-BBBB-CCCC-DDDD", "EEEE-FFFF-GGGG-HHHH"] } },
    );
    render(<TwoFactorSettings account={{ id: "u1", email: "ada@example.com", name: "Ada", admin: true, two_factor: false }} />);
    expect(screen.getByText("Off")).toBeTruthy();
    fireEvent.click(screen.getByText("Turn on"));
    fireEvent.change(screen.getByLabelText("Your password"), { target: { value: "correct horse battery" } });
    fireEvent.click(screen.getByText("Next"));
    expect(await screen.findByLabelText("Authenticator key")).toBeTruthy();
    expect(screen.getByLabelText("Authenticator key").textContent).toBe("JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP");
    fireEvent.change(screen.getByLabelText("Code from the app"), { target: { value: "12a3456" } });
    expect((screen.getByLabelText("Code from the app") as HTMLInputElement).value).toBe("123456");
    fireEvent.click(screen.getByText("Turn on"));
    expect(await screen.findByText("AAAA-BBBB-CCCC-DDDD")).toBeTruthy();
    expect(asked.map((a) => a.path)).toEqual(["/api/two-factor/start", "/api/two-factor/confirm"]);
    expect(asked[0]?.body).toEqual({ password: "correct horse battery" });
    expect(asked[1]?.body).toEqual({ code: "123456" });
    fireEvent.click(screen.getByText("I have kept them"));
    expect(screen.queryByText("AAAA-BBBB-CCCC-DDDD")).toBeNull();
    expect(screen.getByText("On, 2 recovery codes left")).toBeTruthy();
  });

  it("is turned on by a directory's account with its user name and password there", async () => {
    const asked = stand_in(() => ({ body: { key: "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP", uri: "otpauth://totp/OpenDuct" } }));
    render(
      <TwoFactorSettings account={{ id: "u3", email: "eve@example.com", name: "Eve", admin: false, password: false, directory: true, two_factor: false, signed_in_with: "ldap" }} />,
    );
    fireEvent.click(screen.getByText("Turn on"));
    fireEvent.change(screen.getByLabelText("Your directory user name"), { target: { value: " eve " } });
    fireEvent.change(screen.getByLabelText("Your directory password"), { target: { value: "directory secret" } });
    fireEvent.click(screen.getByText("Next"));
    expect(await screen.findByLabelText("Authenticator key")).toBeTruthy();
    expect(asked[0]?.body).toEqual({ password: "directory secret", username: "eve" });
  });

  it("is not offered to an account that signs in through an identity provider", () => {
    render(<TwoFactorSettings account={{ id: "u2", email: "ann@example.com", name: "Ann", admin: false, password: false, signed_in_with: "sso" }} />);
    expect(screen.getByText(/identity provider/)).toBeTruthy();
    expect(screen.queryByText("Turn on")).toBeNull();
  });

  it("asks at sign-in for a code, or a recovery code, with the ticket", async () => {
    const asked = stand_in(() => ({ body: session }));
    const done = vi.fn();
    render(<CodeStep ticket="tk" onDone={done} onBack={() => undefined} />);
    fireEvent.change(screen.getByLabelText("Code from your authenticator app"), { target: { value: "654321" } });
    fireEvent.click(screen.getByText("Sign in"));
    await waitFor(() => expect(done).toHaveBeenCalled());
    fireEvent.click(screen.getByText("Use a recovery code"));
    fireEvent.change(screen.getByLabelText("Recovery code"), { target: { value: "aaaa-bbbb-cccc-dddd" } });
    fireEvent.click(screen.getByText("Sign in"));
    await waitFor(() => expect(done).toHaveBeenCalledTimes(2));
    expect(asked.map((a) => a.body)).toEqual([
      { ticket: "tk", code: "654321" },
      { ticket: "tk", recovery_code: "aaaa-bbbb-cccc-dddd" },
    ]);
  });

  it("shows why a code was refused", async () => {
    stand_in(() => ({ status: 401, body: { error: "the code is wrong or was used already" } }));
    render(<CodeStep ticket="tk" onDone={() => undefined} onBack={() => undefined} />);
    fireEvent.change(screen.getByLabelText("Code from your authenticator app"), { target: { value: "000000" } });
    fireEvent.click(screen.getByText("Sign in"));
    expect(await screen.findByText("the code is wrong or was used already")).toBeTruthy();
  });

  it("lets a workspace's admin ask everyone for a code, and says why when it is refused", async () => {
    const asked = stand_in(() => ({ status: 409, body: { error: "turn two-factor sign-in on for your own account and sign in with it first" } }));
    render(<RequireTwoFactor workspace="w1" required={false} admin={true} />);
    fireEvent.click(screen.getByLabelText("Ask everyone for a code"));
    expect(await screen.findByText(/for your own account/)).toBeTruthy();
    expect(asked[0]).toEqual({ path: "/api/workspaces/w1/two-factor", body: { required: true } });
    cleanup();
    render(<RequireTwoFactor workspace="w1" required={true} admin={false} />);
    expect(screen.getByText("Asked of everyone")).toBeTruthy();
  });
});
