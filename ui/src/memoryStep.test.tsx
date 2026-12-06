// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The memory step's form: one of read, add or clear, the agent and the key kept.
// @vitest-environment jsdom

import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MemoryBody, freshMemory, memoryAction, memorySummary } from "./StepsMemory";

afterEach(cleanup);

describe("the memory step", () => {
  it("starts reading the named agent's conversation, and says what it does", () => {
    expect(freshMemory("memory_1")).toEqual({ name: "memory_1", memory: { agent: "", read: true } });
    expect(memoryAction({ agent: "helper", clear: 2 })).toBe("clear");
    expect(memorySummary({ agent: "helper", read: true })).toBe("read all of helper's memory");
    expect(memorySummary({ agent: "helper", read: 5 })).toBe("read the last 5 turns of helper's memory");
    expect(memorySummary({ agent: "helper", clear: true })).toBe("clear helper's memory");
    expect(memorySummary({ agent: "helper", add: { message: "a", answer: "b" } })).toBe("add a turn to helper's memory");
  });

  it("writes one of read, add or clear, keeping the agent and the key", () => {
    const setBody = vi.fn();
    render(<MemoryBody fields={{ agent: "helper", key: "{{ value.chat_id }}", read: true }} setBody={setBody} />);
    fireEvent.change(screen.getByLabelText("What it does"), { target: { value: "add" } });
    expect(setBody).toHaveBeenLastCalledWith({ agent: "helper", key: "{{ value.chat_id }}", add: { message: "", answer: "" } });
    fireEvent.change(screen.getByLabelText("What it does"), { target: { value: "clear" } });
    expect(setBody).toHaveBeenLastCalledWith({ agent: "helper", key: "{{ value.chat_id }}", clear: true });
    fireEvent.change(screen.getByPlaceholderText("all"), { target: { value: "3" } });
    expect(setBody).toHaveBeenLastCalledWith({ agent: "helper", key: "{{ value.chat_id }}", read: 3 });
  });
});
