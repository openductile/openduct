// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Computer use on the page: the step is offered, its form offers the desktops the admin named, and a session that
// runs can be stopped.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { fresh, KINDS, TAKES } from "./Steps";
import { summaryOf } from "./flow/look";
import { ComputerSessions } from "./StepsComputer";

afterEach(cleanup);

const asked: string[] = [];
vi.stubGlobal(
  "fetch",
  vi.fn(async (url: string, init?: RequestInit) => {
    asked.push(`${init?.method ?? "GET"} ${String(url)}`);
    const body = { desktops: ["office"], sessions: [{ id: "4", workflow: "books", step: "desk", desktop: "office", actions: 3, stopping: false }] };
    return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
  }),
);

describe("computer use", () => {
  it("offers the step, its credentials and what it says", () => {
    expect(KINDS.some((k) => k.kind === "computer")).toBe(true);
    expect(TAKES.computer).toEqual(["vnc"]);
    expect(fresh("computer", new Set())).toEqual({ name: "computer_1", computer: { credential: "", desktop: "", input: "{{ value.task }}" } });
    expect(summaryOf("computer", { computer: { desktop: "office", input: "Export the report" } })).toBe("on office: Export the report");
  });

  it("shows a session that runs, and stops it", async () => {
    render(<ComputerSessions />);
    fireEvent.click(await screen.findByText("Stop"));
    expect(screen.getByText(/3 actions so far/)).toBeTruthy();
    expect(asked.some((a) => a.startsWith("POST") && a.endsWith("/api/computer/sessions/4/stop"))).toBe(true);
  });
});
