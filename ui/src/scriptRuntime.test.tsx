// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A code step on this machine's Python or Node.js, on the page: where it runs (with the interpreter's version, or
// what to install), its packages added and removed at exact versions, and where they stand - installed with what
// the lock holds, or why not, in plain words.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { StepCard } from "./Steps";
import { summaryOf } from "./flow/look";
import { joinPackage, splitPackage } from "./StepsScript";

afterEach(cleanup);

const asked: { url: string; body: unknown }[] = [];
let packagesAnswer: unknown = { state: "not_installed" };
let pythonFound: Record<string, unknown> = { state: "ready", version: "3.11.2", path: "/usr/bin/python3", confined: true };

vi.stubGlobal(
  "fetch",
  vi.fn(async (url: string, init?: RequestInit) => {
    asked.push({ url: String(url), body: init?.body ? JSON.parse(String(init.body)) : undefined });
    const body = String(url).includes("/api/runtimes")
      ? {
          python: pythonFound,
          node: { state: "missing", message: "this machine has no Node.js 18 or newer for steps: install it (node, with npm)" },
        }
      : String(url).includes("/api/packages")
        ? packagesAnswer
        : { credentials: [] };
    return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
  }),
);

function Card(props: { start: Record<string, unknown>; seen: (s: Record<string, unknown>) => void }) {
  const [step, setStep] = useState(props.start);
  return (
    <StepCard
      step={step}
      taken={new Set()}
      onChange={(s) => {
        setStep(s);
        props.seen(s);
      }}
      onRemove={() => {}}
      onUp={() => {}}
      onDown={() => {}}
    />
  );
}

describe("code on this machine's interpreter", () => {
  it("writes and reads packages at exact versions, scoped npm names too", () => {
    expect(splitPackage("python", "requests==2.32.3")).toEqual({ name: "requests", version: "2.32.3" });
    expect(splitPackage("node", "@scope/thing@1.0.0")).toEqual({ name: "@scope/thing", version: "1.0.0" });
    expect(joinPackage("node", "dayjs", "1.11.13")).toBe("dayjs@1.11.13");
    expect(joinPackage("python", "requests", "")).toBe("requests");
    expect(summaryOf("python", { python: { code: "import a\nresult = 1", runtime: "python", packages: ["a==1"] } })).toBe(
      "2 lines of code on Python, 1 package",
    );
    expect(summaryOf("javascript", { javascript: "return 1" })).toBe("1 line of code");
  });

  it("moves a Python step onto this machine's Python, adds a package and shows what the lock holds", async () => {
    packagesAnswer = {
      state: "ready",
      size: 3 * 1024 * 1024,
      locked: [
        { name: "requests", version: "2.32.3", hash: "sha256:aa" },
        { name: "urllib3", version: "2.2.3", hash: "sha256:bb" },
      ],
    };
    let last: Record<string, unknown> = {};
    render(<Card start={{ name: "p", python: "result = 1" }} seen={(s) => (last = s)} />);
    const runsOn = (await screen.findByLabelText(/^Runs on/)) as HTMLSelectElement;
    await screen.findByText(/This machine's Python 3.11.2/);
    fireEvent.change(runsOn, { target: { value: "python" } });
    expect(last.python).toEqual({ code: "result = 1", runtime: "python" });
    fireEvent.click(screen.getByText("Add a package"));
    fireEvent.change(screen.getByLabelText("Package 1"), { target: { value: "requests" } });
    fireEvent.change(screen.getByLabelText("Version 1"), { target: { value: "2.32.3" } });
    expect((last.python as Record<string, unknown>).packages).toEqual(["requests==2.32.3"]);
    await screen.findByText(/Installed on this machine \(3 MB\)/);
    expect(screen.getByText("urllib3")).toBeTruthy();
    expect(asked.some((a) => a.url.includes("/api/packages") && JSON.stringify(a.body) === JSON.stringify({ runtime: "python", packages: ["requests==2.32.3"], install: false }))).toBe(true);
    fireEvent.click(screen.getByLabelText("Remove package 1"));
    expect((last.python as Record<string, unknown>).packages).toBeUndefined();
    fireEvent.change(runsOn, { target: { value: "built-in" } });
    expect(last.python).toBe("result = 1");
  });

  it("says why an install failed, and what to install when the interpreter is missing", async () => {
    packagesAnswer = { state: "failed", message: "requests==9.9: the package index has no such version (it has 2.32.3)" };
    render(<Card start={{ name: "p", python: { code: "x", runtime: "python", packages: ["requests==9.9"] } }} seen={() => {}} />);
    await screen.findByText(/Could not install: requests==9.9: the package index has no such version/);
    cleanup();
    render(<Card start={{ name: "j", javascript: "return 1" }} seen={() => {}} />);
    // Why it cannot be chosen, said as such: not as a step that was not run.
    expect((await screen.findByText(/no Node.js 18 or newer/)).textContent).toMatch(/^This machine's Node.js cannot be chosen: this machine has no/);
    const option = screen.getByRole("option", { name: /This machine's Node.js/ }) as HTMLOptionElement;
    expect(option.disabled).toBe(true);
  });

  it("warns, on a step on this machine's Python, when the admin let steps run unconfined", async () => {
    pythonFound = {
      state: "ready",
      version: "3.11.2",
      confined: false,
      warning: "steps run unconfined (--allow-unconfined-code-steps): a step can read OpenDuct's own data, keys and tokens",
    };
    render(<Card start={{ name: "p", python: { code: "x", runtime: "python" } }} seen={() => {}} />);
    const said = await screen.findByRole("alert");
    expect(said.textContent).toContain("a step can read OpenDuct's own data, keys and tokens");
    cleanup();
    // A built-in step is not concerned.
    render(<Card start={{ name: "b", python: "result = 1" }} seen={() => {}} />);
    await screen.findByText(/This machine's Python 3.11.2/);
    expect(screen.queryByRole("alert")).toBeNull();
    pythonFound = { state: "ready", version: "3.11.2", confined: true };
  });
});
