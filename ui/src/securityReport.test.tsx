// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The security report's section, against a stand-in API: made on request, the worst first with what to do; the
// installation's admin may ask for every workspace; a refusal is said.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { SecurityReport } from "./SecurityReport";

const REPORT = {
  made: 0, scope: "workspace", high: 1, medium: 0, low: 1,
  findings: [
    { severity: "high", code: "open-webhook", workspace: "w1", target: { kind: "workflow", id: "a", name: "Orders" },
      text: "Orders (on) runs for anyone who knows its webhook's address: no token is asked for.", fix: "Give its trigger a token callers must send." },
    { severity: "low", code: "credential-unused", workspace: "w1", target: { kind: "credential", name: "spare" },
      text: "The credential spare is named by no workflow or pipeline of its workspace.", fix: "Remove it if nothing needs it." },
  ],
};

function stand_in(status = 200, body: unknown = REPORT) {
  const asked: string[] = [];
  vi.stubGlobal("fetch", async (path: string) => {
    asked.push(path);
    return new Response(JSON.stringify(body), { status });
  });
  return asked;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("security report", () => {
  it("is made on request, the worst first, each with what to do", async () => {
    const asked = stand_in();
    render(<SecurityReport workspace="w1" installation={false} />);
    expect(screen.queryByText(/Every workspace/)).toBeNull();
    fireEvent.click(screen.getByText("Make the report"));
    expect(await screen.findByText("1 high · 0 medium · 1 low")).toBeTruthy();
    expect(screen.getByText(/runs for anyone/)).toBeTruthy();
    expect(screen.getByText("Give its trigger a token callers must send.")).toBeTruthy();
    expect(asked).toEqual(["/api/security-report"]);
  });

  it("covers every workspace for the installation's admin", async () => {
    const asked = stand_in();
    render(<SecurityReport workspace="w1" installation={true} />);
    fireEvent.click(screen.getByLabelText(/Every workspace/));
    fireEvent.click(screen.getByText("Make the report"));
    await screen.findByText(/runs for anyone/);
    expect(asked).toEqual(["/api/security-report?scope=installation"]);
  });

  it("says a refusal", async () => {
    stand_in(403, { error: "the installation's report is its admin's" });
    render(<SecurityReport workspace="w1" installation={false} />);
    fireEvent.click(screen.getByText("Make the report"));
    expect(await screen.findByText(/report is its admin's/)).toBeTruthy();
  });
});
