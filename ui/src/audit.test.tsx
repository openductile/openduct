// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The audit log's page, against a stand-in API: entries shown newest first with who, what and how each was
// answered; words narrow them; an older page is read from where the last ended; the installation's entries are its
// admin's to choose; and the file it saves.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Audit, asCsv, whatOf, whoOf, type AuditEntry } from "./Audit";

const entry = (over: Partial<AuditEntry>): AuditEntry => ({
  id: "e1",
  at: Date.UTC(2026, 10, 30, 9, 0, 0),
  action: "workflow.saved",
  target: { kind: "workflow", id: "w1", name: "Orders" },
  by: { kind: "person", email: "ada@example.com", name: "Ada" },
  address: "203.0.113.7",
  answered: 200,
  done: true,
  place: 12,
  ...over,
});

function stand_in(answer: (path: string) => unknown) {
  const asked: string[] = [];
  vi.stubGlobal("fetch", async (path: string) => {
    asked.push(path);
    return new Response(JSON.stringify(answer(path)), { status: 200 });
  });
  return asked;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("the audit log", () => {
  it("shows each change with who made it, what it was made to and how it was answered", async () => {
    stand_in(() => ({
      entries: [
        entry({ id: "e2", action: "member.added", target: { kind: "member", id: null }, by: { kind: "person", email: "grace@example.com" }, answered: 403, done: false }),
        entry({ id: "e1", action: "workflow.turned-off", by: { kind: "token", name: "CI deploy", made_by: "ada@example.com" } }),
      ],
      before: 3,
      kept_days: 400,
    }));
    render(<Audit installationAdmin={false} />);
    expect(await screen.findByText("member.added")).toBeTruthy();
    expect(screen.getByText("grace@example.com")).toBeTruthy();
    expect(screen.getByText("refused (403)")).toBeTruthy();
    expect(screen.getByText('token "CI deploy" of ada@example.com')).toBeTruthy();
    expect(screen.getByText("workflow Orders")).toBeTruthy();
    expect(screen.getByText(/Kept 400 days/)).toBeTruthy();
    // Only the installation's admin is offered its entries.
    expect(screen.queryByLabelText("Whose entries")).toBeNull();
    // Fewer than a page: nothing older to read.
    expect(screen.queryByText("Older")).toBeNull();
  });

  it("narrows by words, reads an older page from where the last ended, and offers the installation's to its admin", async () => {
    const full = Array.from({ length: 100 }, (_, i) => entry({ id: `e${i}`, place: 200 - i }));
    const asked = stand_in((path) => (path.includes("before=101") ? { entries: [entry({ id: "old", action: "credential.added" })], before: 5, kept_days: 400 } : { entries: full, before: 101, kept_days: 400 }));
    render(<Audit installationAdmin />);
    expect((await screen.findAllByText("workflow.saved")).length).toBe(100);
    fireEvent.click(screen.getByText("Older"));
    expect(await screen.findByText("credential.added")).toBeTruthy();
    expect(asked.at(-1)).toContain("before=101");
    fireEvent.click(screen.getByText("Newer"));
    await waitFor(() => expect(screen.queryByText("credential.added")).toBeNull());
    fireEvent.change(screen.getByLabelText("Search the audit log"), { target: { value: "turned on" } });
    await waitFor(() => expect(asked.at(-1)).toContain("q=turned+on"));
    fireEvent.change(screen.getByLabelText("Whose entries"), { target: { value: "installation" } });
    await waitFor(() => expect(asked.at(-1)).toContain("scope=installation"));
  });

  it("says so when there is none", async () => {
    stand_in(() => ({ entries: [], before: null, kept_days: 400 }));
    render(<Audit installationAdmin={false} />);
    expect(await screen.findByText("No change has been made yet.")).toBeTruthy();
    expect((screen.getByText("Save as CSV") as HTMLButtonElement).disabled).toBe(true);
  });

  it("names who and what in a few words, and saves a file a spreadsheet reads", () => {
    expect(whoOf(entry({}))).toBe("ada@example.com");
    expect(whoOf(entry({ by: { kind: "nobody" } }))).toBe("nobody signed in");
    expect(whatOf(entry({ target: { kind: "credential", id: null, name: "shop" } }))).toBe("credential shop");
    expect(whatOf(entry({ target: { kind: "account", id: null } }))).toBe("account");
    const csv = asCsv([entry({ target: { kind: "workflow", id: "w1", name: 'Orders, "new"' } })]);
    expect(csv.split("\n")[0]).toBe("when,who,what,to,result,answered,address");
    expect(csv.split("\n")[1]).toBe('2026-11-30T09:00:00.000Z,ada@example.com,workflow.saved,"workflow Orders, ""new""",done,200,203.0.113.7');
  });
});
