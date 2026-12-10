// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's whole exchange on its step in a run: every message uncut, said to be masked, and absent where the
// run's record has none (an installation that keeps no record values).
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import type { StepRun } from "./api";
import { AgentCalls } from "./StepsAgent";

afterEach(cleanup);

const step = (result: unknown) => ({ name: "helper", kind: "agent", attempts: 1, ms: 5, error: null, result }) as unknown as StepRun;

describe("an agent's whole exchange", () => {
  it("is shown message by message, with what was done to it", () => {
    const long = "A".repeat(5000);
    render(
      <AgentCalls
        step={step({
          turns: [{ turn: 1 }, { turn: 2 }],
          calls: [{ turn: 1, tool: "order_status", arguments: { id: "1182" }, result: "cut short", ms: 3 }],
          exchange: {
            masked: true,
            limit_bytes: 524288,
            left_out: 1,
            messages: [
              { role: "user", content: "Where is my order? Write to [email 1]" },
              { role: "assistant", content: "", tool_calls: [{ id: "c1", function: { name: "order_status", arguments: '{"id":"1182"}' } }] },
              { role: "tool", content: long },
              { role: "assistant", content: "It was sent on Monday." },
            ],
          },
        })}
      />,
    );
    expect(screen.getByText("The whole exchange: 4 messages, masked as the requests to the model were, 1 left out to stay within 512 KiB")).toBeTruthy();
    expect(screen.getByText("Where is my order? Write to [email 1]")).toBeTruthy();
    expect(screen.getByText(long)).toBeTruthy();
    expect(screen.getByText(/"name": "order_status"/)).toBeTruthy();
  });

  it("is not there when the record has none", () => {
    render(<AgentCalls step={step({ turns: [{ turn: 1 }], calls: [] })} />);
    expect(screen.queryByText(/The whole exchange/)).toBeNull();
  });
});
