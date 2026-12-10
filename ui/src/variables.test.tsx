// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The workspace's variables, against a stand-in API: an editor adds, changes and removes them and saves them all at
// once; a name a formula cannot read, or one twice, is said before anything is sent; a viewer only reads them; and a
// step's input shows them, saying when it names one the workspace does not have.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { VariablesSettings, variablesProblem } from "./Variables";
import { InputPane } from "./flow/Input";
import type { Definition, Step } from "./api";

type Answer = { status?: number; body: unknown };

function stand_in(routes: Record<string, Answer | ((body: unknown) => Answer)>) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    const body = init.body ? JSON.parse(String(init.body)) : undefined;
    sent.push({ route, body });
    const found = routes[route];
    const answer = typeof found === "function" ? found(body) : (found ?? { status: 404, body: { error: "no such request" } });
    return new Response(JSON.stringify(answer.body), { status: answer.status ?? 200 });
  });
  return sent;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("the workspace's variables", () => {
  it("are added, changed and removed by an editor, and saved all at once", async () => {
    const sent = stand_in({
      "GET /api/variables": { body: { values: { region: "eu-west", support_email: "help@shop.example" }, change: true } },
      "PUT /api/variables": (body) => ({ body: { ...(body as object), change: true } }),
    });
    render(<VariablesSettings workspace="w1" />);
    const list = await screen.findByRole("table", { name: "Variables" });
    expect((within(list).getAllByLabelText("Name")[0] as HTMLInputElement).value).toBe("region");
    const save = screen.getByRole("button", { name: "Save" }) as HTMLButtonElement;
    expect(save.disabled).toBe(true);

    fireEvent.change(screen.getByLabelText("region value"), { target: { value: "ap-south" } });
    fireEvent.click(screen.getByRole("button", { name: "Remove support_email" }));
    fireEvent.click(screen.getByRole("button", { name: "+ Add a variable" }));
    const names = within(list).getAllByLabelText("Name");
    fireEvent.change(names[1]!, { target: { value: "free over" } });
    // A name a formula cannot read is said, and nothing is sent.
    expect(screen.getByText(/free over: a name of letters, digits and _/)).toBeTruthy();
    expect(save.disabled).toBe(true);
    fireEvent.change(names[1]!, { target: { value: "region" } });
    expect(screen.getByText("region is there twice")).toBeTruthy();
    fireEvent.change(names[1]!, { target: { value: "free_over" } });
    fireEvent.change(screen.getByLabelText("free_over value"), { target: { value: "50" } });
    fireEvent.click(save);
    await waitFor(() => expect(sent.some((s) => s.route === "PUT /api/variables")).toBe(true));
    expect(sent.find((s) => s.route === "PUT /api/variables")?.body).toEqual({ values: { region: "ap-south", free_over: "50" } });
    expect(await screen.findByText("Saved: the next run reads them.")).toBeTruthy();
  });

  it("says what the studio refused, and a viewer only reads them", async () => {
    stand_in({
      "GET /api/variables": { body: { values: {}, change: true } },
      "PUT /api/variables": { status: 422, body: { error: "a: a value of at most 4 KiB" } },
    });
    render(<VariablesSettings workspace="w1" />);
    fireEvent.click(await screen.findByRole("button", { name: "+ Add a variable" }));
    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "a" } });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect(await screen.findByText(/at most 4 KiB/)).toBeTruthy();
    cleanup();

    stand_in({ "GET /api/variables": { body: { values: { region: "eu-west" }, change: false } } });
    render(<VariablesSettings workspace="w1" />);
    expect(await screen.findByText("{{ vars.region }}")).toBeTruthy();
    expect(screen.getByText("eu-west")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Save" })).toBeNull();
    expect(screen.queryByLabelText("Name")).toBeNull();
  });

  it("are checked before they are sent: blank lines left out", () => {
    expect(variablesProblem([{ name: "", value: "" }, { name: "_team", value: "ops" }])).toBe("");
    expect(variablesProblem([{ name: "", value: "x" }])).toMatch(/A variable: a name/);
    expect(variablesProblem([{ name: "2fast", value: "" }])).toMatch(/2fast: a name/);
    expect(variablesProblem([{ name: "x".repeat(65), value: "" }])).toMatch(/a name of letters/);
  });

  it("are in a step's input, and one it names that is not there is said", async () => {
    stand_in({ "GET /api/variables": { body: { values: { region: "eu-west" }, change: true } } });
    const step = { name: "reply", set: { at: "{{ vars.region }}", to: "{{ vars.support_email }}" } } as unknown as Step;
    const definition = { name: "Reply", trigger: "manual", steps: [step] } as unknown as Definition;
    render(
      <InputPane definition={definition} at={{ list: [], index: 0 }} step={step} input={{}} run={null} box={{ current: null }} />,
    );
    const input = screen.getByRole("region", { name: "Input" });
    expect(await within(input).findByText("region")).toBeTruthy();
    const missing = await within(input).findByRole("list", { name: "Not in the input" });
    expect(missing.textContent).toContain("vars.support_email is not one of the workspace's variables: it is blank");
    expect(missing.textContent).not.toContain("vars.region");
  });
});
