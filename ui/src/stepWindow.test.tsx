// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A step's window, made to do more where the step is: its credential made, connected and checked there; a failed
// step's fixes; its output's fields a click from the formula a later step reads them by; and the step switched off,
// copied, and seen and changed as text.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { StepCredential, freeName, fromCheck } from "./StepCredential";
import { StepFix, askAbout, credentialOf, formulaOf, pathsOf } from "./StepOutputMore";
import { StepText, StepTools, duplicate, notAStep } from "./StepWindowTools";
import { saidBack, signInWindow } from "./signInWindow";
import { whyNotRun } from "./flow/notRun";
import type { CredentialSummary, Step } from "./api";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  localStorage.clear();
});

const GMAIL_KINDS = {
  kinds: [
    { kind: "gmail", label: "Sign in with Google", fields: [{ name: "client_id", optional: false, secret: false }], app: "gmail", service: "Gmail", connect: true },
    { kind: "gmail_sorting", label: "Sign in with Google, to sort mail too", fields: [], app: "gmail", service: "Gmail", connect: true },
  ],
  callback: "http://localhost:5481/oauth/callback",
};

/** A studio that answers as `answers` say, each request kept in `sent`. */
function studio(answers: Record<string, unknown>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
    const answer = route === "GET /api/credential-kinds" ? GMAIL_KINDS : answers[route];
    return new Response(JSON.stringify(answer ?? {}), { status: answer === undefined ? 404 : 200 });
  });
  return sent;
}

const half: CredentialSummary = { name: "gmail", kind: "gmail", fields: ["client_id", "client_secret"], updated: 1 };
const whole: CredentialSummary = { ...half, fields: ["client_id", "client_secret", "access_token", "refresh_token"] };

describe("a step's credential, in its window", () => {
  it("says a sign-in that never finished at once, and offers to connect it rather than check it", async () => {
    studio({});
    render(<StepCredential all={[half]} takes={(k) => k.startsWith("gmail")} value="gmail" onChange={() => {}} />);
    expect(await screen.findByText(/Not connected yet: sign in at Gmail/)).toBeTruthy();
    expect(screen.getByText("Connect gmail")).toBeTruthy();
    expect(screen.queryByText("Check")).toBeNull();
    // A new one can be made here too.
    expect(screen.getByText("New")).toBeTruthy();
  });

  it("checks a connected one as the step would ask it, and says what came back in words", async () => {
    const sent = studio({
      "POST /api/credentials/gmail/test": { works: true, state: "works", words: "It works: Gmail answered.", asked: "Find labels" },
    });
    render(<StepCredential all={[whole]} takes={(k) => k.startsWith("gmail")} value="gmail" onChange={() => {}} />);
    fireEvent.click(await screen.findByText("Check"));
    expect(await screen.findByText("It works: Gmail answered. (asked: Find labels)")).toBeTruthy();
    expect(sent.filter((s) => s.route.startsWith("POST"))).toEqual([{ route: "POST /api/credentials/gmail/test", body: {} }]);
  });

  it("offers to connect again when a check says the sign-in ran out", async () => {
    studio({
      "POST /api/credentials/gmail/test": { works: false, state: "run_out", words: "Its sign-in has run out: connect it again.", asked: null },
    });
    render(<StepCredential all={[whole]} takes={(k) => k.startsWith("gmail")} value="gmail" onChange={() => {}} />);
    fireEvent.click(await screen.findByText("Check"));
    expect(await screen.findByText("Connect gmail again")).toBeTruthy();
  });

  it("opens the service's sign-in in a window of its own at the click, and hears it came back", async () => {
    const sent = studio({ "POST /api/oauth/start": { url: "https://accounts.example/sign-in?state=1" } });
    const opened = { location: { href: "about:blank" }, close: vi.fn() };
    const open = vi.fn(() => opened);
    vi.stubGlobal("open", open);
    const picked: string[] = [];
    render(<StepCredential all={[half]} takes={(k) => k.startsWith("gmail")} value="gmail" onChange={(v) => picked.push(v)} />);
    fireEvent.click(await screen.findByText("Connect gmail"));
    // Opened at once, while the click still counts; sent to the service once its address is known.
    expect(open).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(opened.location.href).toBe("https://accounts.example/sign-in?state=1"));
    expect(sent.find((s) => s.route === "POST /api/oauth/start")?.body).toEqual({ sign_in: "gmail", name: "gmail" });
    expect(screen.getByText(/Signing in, in another window/)).toBeTruthy();
    fireEvent.click(screen.getByText("Stop waiting"));
    expect(await screen.findByText("Stopped waiting for the sign-in.")).toBeTruthy();
  });

  it("says a blocked sign-in window plainly", async () => {
    vi.stubGlobal("open", () => null);
    const w = signInWindow("gmail");
    expect(await w.done).toEqual({ ok: false, text: expect.stringContaining("blocked the sign-in window") });
  });

  it("is told by the Credentials page the service sent the person back to", async () => {
    if (typeof BroadcastChannel === "undefined") return;
    studio({ "GET /api/credentials": { credentials: [] } });
    vi.stubGlobal("open", () => ({ location: { href: "" }, close: () => {} }));
    const close = vi.spyOn(window, "close").mockImplementation(() => {});
    const w = signInWindow("gmail");
    w.go("https://accounts.example/sign-in");
    saidBack({ ok: true, text: "Connected: gmail" }, "gmail");
    expect(await w.done).toEqual({ ok: true, text: "Connected: gmail" });
    await waitFor(() => expect(close).toHaveBeenCalled());
  });

  it("closes nothing on the Credentials page when no step's window waits", () => {
    const close = vi.spyOn(window, "close").mockImplementation(() => {});
    saidBack({ ok: true, text: "Connected: gmail" }, "gmail");
    expect(close).not.toHaveBeenCalled();
  });

  it("reads a check's answer in its tone, and names a new credential no other has", () => {
    expect(fromCheck({ works: true, state: "works", words: "It works.", asked: "Who I am" })).toEqual({ tone: "good", text: "It works. (asked: Who I am)" });
    expect(fromCheck({ works: null, state: "no_check", words: "No check.", asked: null })).toEqual({ tone: "note", text: "No check." });
    expect(fromCheck({ works: false, state: "not_connected", words: "Not connected.", asked: null })).toMatchObject({ tone: "bad", connect: true });
    expect(fromCheck({ works: false, state: "failed", words: "Refused.", asked: "x" })).toMatchObject({ tone: "bad", connect: false });
    expect(freeName("gmail", [{ name: "gmail" }, { name: "gmail_2" }])).toBe("gmail_3");
    expect(freeName("my app", [])).toBe("my_app");
  });
});

describe("a failed step, in its window", () => {
  const find: Step = { name: "find", gmail: { action: "find_labels", credential: "gmail" } };

  it("offers to connect the credential an error says is not signed in, and to ask the assistant", async () => {
    studio({});
    const asked: string[] = [];
    render(<StepFix step={find} error="gmail: it is not connected yet: connect it under Credentials" credentials={[half]} onAsk={(t) => asked.push(t)} />);
    expect(await screen.findByText(/Connect gmail/)).toBeTruthy();
    fireEvent.click(screen.getByText(/Ask the assistant to fix it/));
    expect(asked[0]).toContain("The step find (gmail) fails with: gmail: it is not connected yet");
  });

  it("says a credential that is not there, and offers no assistant where there is none", () => {
    studio({});
    render(<StepFix step={find} error="there is no credential called gmail" credentials={[]} />);
    expect(screen.getByText(/There is no credential called gmail/)).toBeTruthy();
    expect(screen.queryByText(/Ask the assistant/)).toBeNull();
  });

  it("never hands the assistant an email address from an error", () => {
    expect(askAbout(find, "could not send to ana.b+x@shop.example.co.uk: refused")).toContain("could not send to (an email address): refused");
    expect(credentialOf(find)).toBe("gmail");
    expect(credentialOf({ name: "x", set: { a: 1 } })).toBe("");
  });
});

describe("a step's output, in its window", () => {
  it("lists each field as the path a formula reads it by, a list by its first item", () => {
    const paths = pathsOf({ id: "1", labels: [{ name: "INBOX" }], "odd key": 2, none: [] }).map((p) => p.path);
    expect(paths).toEqual(["id", "labels", "labels[0].name", '["odd key"]', "none"]);
    expect(pathsOf([{ id: 7 }]).map((p) => p.path)).toEqual(["[0].id"]);
    expect(pathsOf({ labels: [1, 2, 3] })[0]).toEqual({ path: "labels", shown: "3 items" });
    // A quote in a name is written twice, as a formula's text has it; a backslash stays as it is.
    expect(pathsOf({ 'say "hi" \\d': 1 }).map((p) => p.path)).toEqual(['["say ""hi"" \\d"]']);
  });

  it("writes the formula a later step reads a field by", () => {
    expect(formulaOf("find", "labels[0].name")).toBe("{{ steps.find.labels[0].name }}");
    expect(formulaOf("find", "[0].id")).toBe("{{ steps.find[0].id }}");
    expect(formulaOf("find", "")).toBe("{{ steps.find }}");
  });
});

describe("a step's own tools", () => {
  it("switches a step off and on again, the step kept", () => {
    const changes: Step[] = [];
    const step: Step = { name: "send", email: { to: "x" } };
    const { rerender } = render(<StepTools step={step} onChange={(s) => changes.push(s)} onDuplicate={() => {}} asText={false} onText={() => {}} />);
    fireEvent.click(screen.getByRole("switch"));
    expect(changes[0]).toEqual({ name: "send", email: { to: "x" }, off: true });
    rerender(<StepTools step={changes[0]!} onChange={(s) => changes.push(s)} onDuplicate={() => {}} asText={false} onText={() => {}} />);
    expect(screen.getByRole("switch").getAttribute("aria-checked")).toBe("false");
    fireEvent.click(screen.getByRole("switch"));
    expect(changes[1]).toEqual({ name: "send", email: { to: "x" } });
  });

  it("copies a step and every step inside it under new names, what they read of each other following", () => {
    const step: Step = {
      name: "check",
      if: {
        when: "{{ steps.find.count > 0 }}",
        then: [
          { name: "label", gmail: { id: "{{ steps.find.id }}" } },
          { name: "tell", slack: { text: "{{ steps.label.id }} from {{ steps.check.branch }}" } },
        ],
      },
    };
    const copy = duplicate(step, new Set(["find", "check", "label", "tell", "check_copy"]));
    expect(copy).toEqual({
      name: "check_copy_2",
      if: {
        when: "{{ steps.find.count > 0 }}",
        then: [
          { name: "label_copy", gmail: { id: "{{ steps.find.id }}" } },
          { name: "tell_copy", slack: { text: "{{ steps.label_copy.id }} from {{ steps.check_copy_2.branch }}" } },
        ],
      },
    });
    // The original is left as it was.
    expect((step.if as { then: Step[] }).then[0]!.name).toBe("label");
  });

  it("says why text cannot take a step's place", () => {
    const taken = new Set(["send", "find"]);
    expect(notAStep([1], "send", taken)).toMatch(/not a list/);
    expect(notAStep({ email: {} }, "send", taken)).toMatch(/needs a name/);
    expect(notAStep({ name: "2nd" }, "send", taken)).toMatch(/cannot be a step's name/);
    expect(notAStep({ name: "find" }, "send", taken)).toBe("Another step is already called find.");
    expect(notAStep({ name: "send", email: {} }, "send", taken)).toBeNull();
  });

  it("shows the step as YAML and puts it back once it reads as a step", async () => {
    const sent = studio({
      "POST /api/yaml/written": { text: "name: send\nemail:\n  to: x\n" },
      "POST /api/yaml/read": { value: { name: "send", email: { to: "y" } } },
    });
    const changed: Step[] = [];
    let done = false;
    render(<StepText step={{ name: "send", email: { to: "x" } }} taken={new Set(["send"])} onChange={(s) => changed.push(s)} onDone={() => (done = true)} />);
    const box = (await screen.findByDisplayValue(/to: x/)) as HTMLTextAreaElement;
    fireEvent.change(box, { target: { value: "name: send\nemail:\n  to: y\n" } });
    fireEvent.click(screen.getByText("Apply"));
    await waitFor(() => expect(changed).toEqual([{ name: "send", email: { to: "y" } }]));
    expect(done).toBe(true);
    expect(sent.find((s) => s.route === "POST /api/yaml/read")?.body).toEqual({ text: "name: send\nemail:\n  to: y\n" });
  });

  it("keeps the text, and says why, when the studio cannot read it", async () => {
    vi.stubGlobal("fetch", async (path: string) =>
      path === "/api/yaml/written"
        ? new Response(JSON.stringify({ text: "name: send\n" }), { status: 200 })
        : new Response(JSON.stringify({ error: "not YAML: a tab at line 2" }), { status: 422 }),
    );
    const changed: Step[] = [];
    render(<StepText step={{ name: "send" }} taken={new Set()} onChange={(s) => changed.push(s)} onDone={() => {}} />);
    await screen.findByDisplayValue(/name: send/);
    fireEvent.click(screen.getByText("Apply"));
    expect(await screen.findByText(/a tab at line 2/)).toBeTruthy();
    expect(changed).toEqual([]);
  });
});

describe("a step switched off", () => {
  const steps: Step[] = [
    { name: "first", set: { a: 1 } },
    { name: "off_one", set: { a: 2 }, off: true },
    { name: "branch", off: true, if: { when: "{{ true }}", then: [{ name: "inside", set: {} }] } },
  ];

  it("says it does not run, before anything is tested", () => {
    expect(whyNotRun(steps, { list: [], index: 1 }, null).text).toMatch(/^Switched off: it does not run/);
  });

  it("says a step inside one switched off is not run, and opens the one that is", () => {
    const why = whyNotRun(steps, { list: [2, "then"], index: 0 }, null);
    expect(why.text).toBe("Not run: it is in branch, which is switched off.");
    expect(why.open).toEqual({ name: "branch", at: { list: [], index: 2 } });
  });
});
