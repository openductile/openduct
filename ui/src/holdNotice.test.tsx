// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The installation's hold on every page, against a stand-in API: shown in plain words while runs are held, gone
// when they are released, and nothing at all when the studio cannot say.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import { HoldNotice, statusWords } from "./HoldNotice";

function stand_in(answer: () => { status: number; body: unknown }) {
  const asked: string[] = [];
  vi.stubGlobal("fetch", async (path: string) => {
    asked.push(path);
    const { status, body } = answer();
    return new Response(JSON.stringify(body), { status });
  });
  return asked;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const WORDS =
  "Runs are on hold (Upgrade in progress). Webhooks, forms and chat messages are still taken and kept: they run, in the order they came, when the hold ends. Scheduled times are skipped and polls wait until then. Runs already going finish.";

describe("the hold", () => {
  it("says in plain words that runs are held, why, and since when", async () => {
    const asked = stand_in(() => ({
      status: 200,
      body: { held: true, since: "2026-12-05T09:00:00Z", reason: "Upgrade in progress", words: WORDS },
    }));
    render(<HoldNotice />);
    const notice = await screen.findByRole("status");
    expect(notice.textContent).toContain("Runs are on hold (Upgrade in progress).");
    expect(notice.textContent).toContain("kept");
    expect(notice.textContent).toContain("On hold since");
    expect(asked).toEqual(["/api/installation/hold"]);
  });

  it("shows nothing while runs are not held, or when the studio cannot say", async () => {
    const asked = stand_in(() => ({ status: 200, body: { held: false, since: null, reason: null, words: null } }));
    render(<HoldNotice />);
    await waitFor(() => expect(asked.length).toBe(1));
    expect(screen.queryByRole("status")).toBeNull();
    cleanup();
    vi.unstubAllGlobals();
    const refused = stand_in(() => ({ status: 401, body: { error: "sign in first" } }));
    render(<HoldNotice />);
    await waitFor(() => expect(refused.length).toBe(1));
    expect(screen.queryByRole("status")).toBeNull();
  });

  it("names a scheduled time not run while runs were held", () => {
    expect(statusWords("held")).toBe("not run: on hold");
    expect(statusWords("done")).toBe("done");
  });
});
