// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// CatchErr in the studio: tries later and an alert by age written with the defaults left out; the records it holds,
// each saying where it stands, with how many and since when; one run again, one resolved with a note.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { Aside, CatchErrSettings, summaryLine, triesOf, waited } from "./CatchErr";
import type { Definition } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("CatchErr", () => {
  it("writes tries later and the alert with the defaults left out", () => {
    let setting: Definition["catcherr"] = undefined;
    const shown = () => <CatchErrSettings setting={setting} put={(s) => (setting = s)} />;
    const { rerender } = render(shown());
    fireEvent.click(screen.getByLabelText("Try failed records again later"));
    expect(setting).toEqual({ run_again: true });
    rerender(shown());
    fireEvent.change(screen.getByLabelText("Tries"), { target: { value: "5" } });
    rerender(shown());
    const group = (name: RegExp) => within(screen.getByRole("radiogroup", { name }));
    fireEvent.click(group(/The first after/).getByRole("radio", { name: "15 min" }));
    rerender(shown());
    fireEvent.click(group(/Alert when/).getByRole("radio", { name: "1 hour" }));
    expect(setting).toEqual({ run_again: { times: 5, first: "15m" }, alert: { oldest_over: "1h" } });
    rerender(shown());
    // Back to the defaults: true again; tries off and no alert: the setting goes.
    fireEvent.change(screen.getByLabelText("Tries"), { target: { value: "3" } });
    rerender(shown());
    fireEvent.click(group(/The first after/).getByRole("radio", { name: "5 min" }));
    expect(setting).toEqual({ run_again: true, alert: { oldest_over: "1h" } });
    rerender(shown());
    fireEvent.click(group(/Alert when/).getByRole("radio", { name: "No alert" }));
    rerender(shown());
    fireEvent.click(screen.getByLabelText("Try failed records again later"));
    expect(setting).toBeUndefined();
    expect(triesOf(["5m", "15m"])).toEqual(["5m", "15m"]);
  });

  it("says how long, and how many and since when", () => {
    expect([waited(45_000), waited(12 * 60_000), waited(130 * 60_000), waited(28 * 3_600_000)]).toEqual(["45s", "12m", "2h 10m", "1d 4h"]);
    const now = Date.UTC(2026, 11, 14, 12);
    expect(summaryLine({ held: 2, review: 1, oldest_since: now - 130 * 60_000 }, now)).toBe("2 to be tried again, 1 for a person, the oldest 2h 10m");
    expect(summaryLine({ held: 0, review: 0, oldest_since: null }, now)).toBe("");
  });

  it("shows where each record stands and takes one at a time", async () => {
    const now = Date.now();
    const asked: { method: string; path: string; body: unknown }[] = [];
    const records = [
      { id: 4, run: "1-4", error: "add: answered 503", event: { order: "A-1" }, error_kind: "answered", state: "held", tries: 1, next_try: now + 10 * 60_000, since: now - 30 * 60_000, at: now },
      { id: 9, run: "2-9", error: "add: answered 401", event: { order: "A-2" }, error_kind: "answered", state: "review", tries: 0, why: "its credential is not connected, or the service refused it", since: now - 5 * 60_000, at: now },
    ];
    vi.stubGlobal("fetch", async (path: string, init?: RequestInit) => {
      asked.push({ method: init?.method ?? "GET", path, body: init?.body ? JSON.parse(String(init.body)) : null });
      const body = path.endsWith("/failed") ? { failed: records, summary: { held: 1, review: 1, oldest_since: now - 30 * 60_000 } } : { queued: 1, resolved: 9 };
      return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
    });
    render(<Aside id="w-1" />);
    await waitFor(() => expect(screen.getByText(/1 to be tried again, 1 for a person, the oldest 30m/)).toBeTruthy());
    expect(screen.getByText(/To be tried again in (9|10)m - tried again 1 time/)).toBeTruthy();
    expect(screen.getByText(/For a person: its credential is not connected/)).toBeTruthy();
    fireEvent.click(screen.getAllByText("Run this one again")[0] as HTMLElement);
    await waitFor(() => expect(asked.some((a) => a.method === "POST" && a.path.endsWith("/failed/4/run"))).toBe(true));
    fireEvent.click(screen.getAllByText("Mark resolved")[1] as HTMLElement);
    const said = screen.getByLabelText("What was done");
    fireEvent.change(said, { target: { value: "key renewed, posted by hand" } });
    fireEvent.click(within(said.parentElement as HTMLElement).getByRole("button", { name: "Mark resolved" }));
    await waitFor(() => expect(asked.find((a) => a.path.endsWith("/failed/9/resolve"))?.body).toEqual({ note: "key renewed, posted by hand" }));
  });
});
