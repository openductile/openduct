// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A topic's and another workflow's failures' trigger: whether its runs may wait for an answer, written as the engine
// reads it (`may_wait: true`), with what that does to the order of messages said.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Definition, WorkflowRecord } from "./api";
import { TriggerSettings } from "./Trigger";

afterEach(cleanup);

const record: WorkflowRecord = { id: "w1", name: "Refunds", active: false, version: 1, definition: { name: "Refunds" }, created: 0, updated: 0 };
const MAY = "Its runs may wait for an answer";

describe("a trigger whose runs may wait", () => {
  it("is set on a topic, and taken off again", () => {
    const changed: Definition[] = [];
    render(<TriggerSettings definition={{ name: "Refunds", trigger: { topic: { name: "refunds" } } }} record={record} onChange={(d) => changed.push(d)} />);
    expect(screen.getByText(/Messages run in order only up to a wait/)).toBeTruthy();
    fireEvent.click(screen.getByRole("checkbox", { name: MAY }));
    expect(changed.at(-1)?.trigger).toEqual({ topic: { name: "refunds", may_wait: true } });
    cleanup();
    const next: Definition[] = [];
    render(<TriggerSettings definition={{ name: "Refunds", trigger: { topic: { name: "refunds", may_wait: true } } }} record={record} onChange={(d) => next.push(d)} />);
    expect((screen.getByRole("checkbox", { name: MAY }) as HTMLInputElement).checked).toBe(true);
    fireEvent.click(screen.getByRole("checkbox", { name: MAY }));
    expect(next.at(-1)?.trigger).toEqual({ topic: { name: "refunds" } });
  });

  it("is offered for one workflow's failures, kept when the workflow is chosen, and not for those sent here", () => {
    const changed: Definition[] = [];
    render(<TriggerSettings definition={{ name: "Refunds", trigger: { failed: { workflow: "orders" } } }} record={record} onChange={(d) => changed.push(d)} />);
    fireEvent.click(screen.getByRole("checkbox", { name: MAY }));
    expect(changed.at(-1)?.trigger).toEqual({ failed: { workflow: "orders", may_wait: true } });
    cleanup();
    render(<TriggerSettings definition={{ name: "Refunds", trigger: { failed: {} } }} record={record} onChange={() => undefined} />);
    expect(screen.queryByRole("checkbox", { name: MAY })).toBeNull();
  });
});
