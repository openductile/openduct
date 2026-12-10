// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Why a step did not run, in its window's Output: the true reason, from what the run's record says - a branch the
// test did not take (and the value that decided it), a loop with no items, the step that failed or stopped the run,
// what the run waits for, that it was on hold - or, where the record says none of these, only that it did not run.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Run, Step, StepRun } from "./api";
import { pathOf, whyNotRun } from "./flow/notRun";
import { StepOutput } from "./flow/Output";
import type { StepPath } from "./flow/paths";

afterEach(cleanup);

const rec = (name: string, kind: string, result: unknown, error: string | null = null): StepRun => ({ name, kind, attempts: 1, ms: 1, result, error });
const run = (steps: StepRun[], more: Partial<Run> = {}): Run => ({ status: "done", error: null, ms: 3, steps, ...more }) as Run;

// The owner's case: a setting turns the Twilio side off.
const twilio: Step[] = [
  { name: "settings", set: { own_twilio: "{{ false }}", sheet: '{{ "Weekly" }}' } },
  {
    name: "twilio_side",
    if: { when: "{{ steps.settings.own_twilio }}", then: [{ name: "tw_texts", http: { url: "https://api.twilio.com" } }], else: [{ name: "by_mail", set: { a: "1" } }] },
  },
  { name: "log_it", set: { done: "{{ true }}" } },
] as Step[];
const twilioRan = run([rec("settings", "set", { own_twilio: false, sheet: "Weekly" }), rec("twilio_side", "if", { branch: "else" }), rec("by_mail", "set", { a: "1" }), rec("log_it", "set", { done: true })]);
const at = (steps: Step[], name: string) => pathOf(steps, name)!;

describe("a step that did not run says why", () => {
  it("not tested yet", () => {
    expect(whyNotRun(twilio, at(twilio, "tw_texts"), null).text).toMatch(/^Not tried yet - press Preview/);
  });

  it("in a branch the test did not take, with the setting that decided it", () => {
    expect(whyNotRun(twilio, at(twilio, "tw_texts"), twilioRan)).toEqual({
      text: "Not run: it is in the then side of twilio_side, and this test went else, as own_twilio is false.",
    });
    // A preview says so.
    expect(whyNotRun(twilio, at(twilio, "tw_texts"), twilioRan, "preview").text).toContain("this preview went else");
  });

  it("in a branch the test did not take, the side alone when the condition reads more than one value or the event", () => {
    const two = structuredClone(twilio);
    (two[1]!.if as { when: string }).when = "{{ steps.settings.own_twilio and steps.settings.sheet <> \"\" }}";
    expect(whyNotRun(two, at(two, "tw_texts"), twilioRan).text).toBe("Not run: it is in the then side of twilio_side, and this test went else.");
    (two[1]!.if as { when: string }).when = "{{ value.vip }}";
    expect(whyNotRun(two, at(two, "tw_texts"), twilioRan).text).toBe("Not run: it is in the then side of twilio_side, and this test went else.");
    // A value that is not one plain value is not shown.
    const listed = run([rec("settings", "set", { own_twilio: [1, 2] }), rec("twilio_side", "if", { branch: "else" })]);
    expect(whyNotRun(twilio, at(twilio, "tw_texts"), listed).text).toBe("Not run: it is in the then side of twilio_side, and this test went else.");
  });

  it("in a bare condition too, with the number that decided it", () => {
    const steps = [
      { name: "order", set: { total: "value.qty * value.price" } },
      { name: "big", if: { when: "steps.order.total > 100", then: [{ name: "tell", set: { a: "1" } }], else: [] } },
    ] as Step[];
    const ran = run([rec("order", "set", { total: 40 }), rec("big", "if", { branch: "else" })]);
    expect(whyNotRun(steps, at(steps, "tell"), ran).text).toBe("Not run: it is in the then side of big, and this test went else, as total is 40.");
  });

  it("in a switch's case the test did not take", () => {
    const steps = [
      { name: "route", switch: { cases: [{ label: "big", when: "{{ value.total > 100 }}", steps: [{ name: "vip", set: { a: "1" } }] }, { when: "{{ true }}", steps: [] }], default: [{ name: "plain", set: { b: "1" } }] } },
    ] as Step[];
    expect(whyNotRun(steps, at(steps, "vip"), run([rec("route", "switch", { case: "default" }), rec("plain", "set", { b: "1" })])).text).toBe(
      "Not run: it is in the big side of route, and this test went default.",
    );
    expect(whyNotRun(steps, at(steps, "plain"), run([rec("route", "switch", { case: "case 2" })])).text).toBe("Not run: it is in the default side of route, and this test went case 2.");
  });

  it("inside a branch inside one the test did not take: the outer one is why", () => {
    const steps = [
      { name: "outer", if: { when: "{{ false }}", then: [{ name: "inner", if: { when: "{{ true }}", then: [{ name: "deep", set: { a: "1" } }], else: [] } }], else: [] } },
    ] as Step[];
    expect(whyNotRun(steps, at(steps, "deep"), run([rec("outer", "if", { branch: "else" })])).text).toBe("Not run: it is in the then side of outer, and this test went else.");
  });

  it("in a loop that had no items; in a loop's branch no item went", () => {
    const steps = [
      { name: "each_line", for_each: { items: "{{ value.lines }}", steps: [{ name: "has_qty", if: { when: "{{ item.qty > 0 }}", then: [{ name: "count_it", set: { a: "1" } }], else: [] } }] } },
    ] as Step[];
    expect(whyNotRun(steps, at(steps, "count_it"), run([rec("each_line", "for_each", [])])).text).toBe("Not run: it is in the loop each_line, which had no items in this test.");
    const twice = run([rec("has_qty", "if", { branch: "else" }), rec("has_qty", "if", { branch: "else" }), rec("each_line", "for_each", [{}, {}])]);
    // Its condition reads the item: the side alone.
    expect(whyNotRun(steps, at(steps, "count_it"), twice).text).toBe("Not run: it is in the then side of has_qty, and this test went else.");
  });

  const flow = [
    { name: "order", set: { total: "{{ 1 }}" } },
    { name: "tell", http: { url: "https://x" } },
    { name: "only", where: "{{ steps.order.total > 5 }}" },
    { name: "ask", approval: { title: "OK?" } },
    { name: "end", stop: {} },
    { name: "keep", set: { a: "1" } },
  ] as Step[];

  it("after the step that failed and ended the run, which it can open", () => {
    const failed = run([rec("order", "set", { total: 1 }), rec("tell", "http", { error: "refused" }, "refused")], { status: "failed", error: "refused" });
    expect(whyNotRun(flow, at(flow, "keep"), failed)).toEqual({ text: "Not run: tell failed, and that ended the run.", open: { name: "tell", at: { list: [], index: 1 } } });
    // The run names the step it failed at, even one that has no record (its condition could not be worked out).
    const named = run([rec("order", "set", { total: 1 })], { status: "failed", error: "no such field", at: "only" as unknown as number });
    expect(whyNotRun(flow, at(flow, "keep"), named).text).toBe("Not run: only failed, and that ended the run.");
    expect(whyNotRun(flow, at(flow, "only"), named).text).toBe("Not run: it failed before it gave anything back: no such field");
  });

  it("after a filter that stopped the run, a Stop step that ended it, or where it waits", () => {
    const stopped = run([rec("order", "set", { total: 1 }), rec("tell", "http", {}), rec("only", "where", false)], { status: "skipped" });
    expect(whyNotRun(flow, at(flow, "keep"), stopped)).toEqual({ text: "Not run: only stopped the run - its condition was not true.", open: { name: "only", at: { list: [], index: 2 } } });
    const ended = run([rec("order", "set", {}), rec("tell", "http", {}), rec("only", "where", true), rec("ask", "approval", {}), rec("end", "stop", null)]);
    expect(whyNotRun(flow, at(flow, "keep"), ended).text).toBe("Not run: end, a Stop step, ended the run before it.");
    const waiting = run([rec("order", "set", {}), rec("tell", "http", {}), rec("only", "where", true)], { status: "waiting", waiting: { step: "ask", kind: "approval", until: 0, since: 0 } });
    expect(whyNotRun(flow, at(flow, "keep"), waiting).text).toBe("Not run yet: the run is waiting at ask for an approval.");
    expect(whyNotRun(flow, at(flow, "keep"), run([], { status: "held", note: "runs were on hold" })).text).toBe("Not run: the run was on hold - runs were on hold");
  });

  it("only that it did not run, where the record says nothing more (a run cancelled or a step added since)", () => {
    const done = run([rec("order", "set", {}), rec("tell", "http", {})]);
    expect(whyNotRun(flow, at(flow, "keep"), done)).toEqual({ text: "This step did not run in the last test." });
    expect(whyNotRun(flow, undefined, done)).toEqual({ text: "This step did not run in the last test." });
  });

  it("in the window's Output, with a button to the step it names", () => {
    const open = vi.fn<(at: StepPath) => void>();
    const failed = run([rec("order", "set", { total: 1 }), rec("tell", "http", { error: "refused" }, "refused")], { status: "failed", error: "refused" });
    render(<StepOutput run={failed} name="keep" steps={flow} at={at(flow, "keep")} onOpen={open} />);
    expect(screen.getByText("Not run: tell failed, and that ended the run.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Open tell" }));
    expect(open).toHaveBeenCalledWith({ list: [], index: 1 });
    cleanup();
    // A branch not taken names no step to open; a step not tested yet says so.
    render(<StepOutput run={twilioRan} name="tw_texts" steps={twilio} at={at(twilio, "tw_texts")} onOpen={open} />);
    expect(screen.getByText(/as own_twilio is false/)).toBeTruthy();
    expect(screen.queryByRole("button")).toBeNull();
    cleanup();
    render(<StepOutput run={null} name="tw_texts" steps={twilio} at={at(twilio, "tw_texts")} />);
    expect(screen.getByText(/^Not tried yet - press Preview/)).toBeTruthy();
  });
});
