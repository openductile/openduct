// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Send and wait in a messenger: where a form step's or an approval's question is sent, set in its step's window.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { AskVia } from "./AskVia";
import { FormStepBody } from "./FormBuilder";

afterEach(cleanup);

function Held(props: { approval: boolean; seen: unknown[] }) {
  const [via, setVia] = useState<unknown>(undefined);
  return (
    <AskVia
      via={via}
      approval={props.approval}
      onChange={(v) => {
        props.seen.push(v);
        setVia(v);
      }}
    />
  );
}

describe("asking in a messenger", () => {
  it("is nowhere until a messenger is chosen, then takes its credential and whom it goes to", () => {
    const seen: unknown[] = [];
    render(<Held approval seen={seen} />);
    expect(screen.queryByLabelText("Credential")).toBeNull();
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "slack" } });
    fireEvent.change(screen.getByLabelText("Credential"), { target: { value: "team-slack" } });
    fireEvent.change(screen.getByLabelText("To"), { target: { value: "#refunds" } });
    expect(seen.at(-1)).toEqual({ app: "slack", credential: "team-slack", to: "#refunds" });
    expect(screen.queryByLabelText("Button")).toBeNull();
    expect(screen.queryByLabelText("Subject")).toBeNull();
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "" } });
    expect(seen.at(-1)).toBeUndefined();
  });

  it("asks e-mail for a subject, Teams for a team, and a form for its button", () => {
    const seen: unknown[] = [];
    render(<Held approval={false} seen={seen} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "email" } });
    fireEvent.change(screen.getByLabelText("Subject"), { target: { value: "Please answer" } });
    fireEvent.change(screen.getByLabelText("Button"), { target: { value: "Reply" } });
    expect(seen.at(-1)).toEqual({ app: "email", subject: "Please answer", button: "Reply" });
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "teams" } });
    expect(screen.getByLabelText("Team")).toBeTruthy();
    expect(screen.queryByLabelText("Subject")).toBeNull();
  });

  it("is part of an approval's window", () => {
    const seen: unknown[] = [];
    render(<FormStepBody kind="approval" fields={{ title: "Refund?" }} setBody={(v) => seen.push(v)} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "telegram" } });
    expect(seen.at(-1)).toEqual({ title: "Refund?", via: { app: "telegram" } });
  });
});
