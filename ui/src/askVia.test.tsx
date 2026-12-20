// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Send and wait in a messenger: where a form step's or an approval's question is sent, set in its step's window.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { AskVia, shownFields } from "./AskVia";
import { FormStepBody, remindersOf, remindersShown } from "./FormBuilder";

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

describe("reminders before it expires", () => {
  it("reads and writes the plain whiles, and leaves one that says more to the workflow file", () => {
    expect(remindersOf("4h, 24h")).toEqual([{ after: "4h" }, { after: "24h" }]);
    expect(remindersOf(" ")).toBeUndefined();
    expect(remindersShown([{ after: "4h" }, { after: "24h" }])).toBe("4h, 24h");
    expect(remindersShown(undefined)).toBe("");
    expect(remindersShown([{ after: "4h", to: { app: "slack" } }])).toBeUndefined();
    expect(remindersShown([{ after: "{{ If(x, \"4h\", \"1d\") }}" }])).toBeUndefined();
  });

  it("are set in an approval's window, with working hours", () => {
    const seen: unknown[] = [];
    render(<FormStepBody kind="approval" fields={{ title: "Refund?", via: { app: "slack", credential: "c", to: "#a", update: false } }} setBody={(v) => seen.push(v)} />);
    fireEvent.change(screen.getByLabelText("Remind after"), { target: { value: "4h, 1d" } });
    expect(seen.at(-1)).toEqual({ title: "Refund?", via: { app: "slack", credential: "c", to: "#a", update: false }, remind: [{ after: "4h" }, { after: "1d" }] });
    fireEvent.click(screen.getByLabelText("Working hours only"));
    expect((seen.at(-1) as Record<string, unknown>).hours).toBe("business");
  });
});

describe("asking in the same chat", () => {
  it("is offered for an approval in a messenger whose buttons call back, with a Change button and fields shown", () => {
    const seen: unknown[] = [];
    render(<Held approval seen={seen} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "telegram" } });
    fireEvent.change(screen.getByLabelText("To"), { target: { value: "{{ value.chat_id }}" } });
    fireEvent.change(screen.getByLabelText("Answered"), { target: { value: "in_chat" } });
    fireEvent.click(screen.getByLabelText("Change button"));
    fireEvent.change(screen.getByLabelText("Fields shown"), { target: { value: "total, delivery" } });
    expect(seen.at(-1)).toEqual({ app: "telegram", to: "{{ value.chat_id }}", answer: "in_chat", change: true, show: ["total", "delivery"] });
    fireEvent.change(screen.getByLabelText("Answered"), { target: { value: "page" } });
    expect((seen.at(-1) as Record<string, unknown>).answer).toBeUndefined();
  });

  it("is not offered where the buttons open the page, nor for a form", () => {
    render(<Held approval seen={[]} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "email" } });
    expect(screen.queryByLabelText("Answered")).toBeNull();
    cleanup();
    render(<Held approval={false} seen={[]} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "telegram" } });
    expect(screen.queryByLabelText("Answered")).toBeNull();
    expect(screen.queryByLabelText("Fields shown")).toBeNull();
  });

  it("sends an approval's files with its question, a form's none", () => {
    const seen: unknown[] = [];
    render(<Held approval seen={seen} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "telegram" } });
    fireEvent.change(screen.getByLabelText("Files"), { target: { value: "{{ steps.render.file }}" } });
    expect(seen.at(-1)).toEqual({ app: "telegram", files: "{{ steps.render.file }}" });
    fireEvent.change(screen.getByLabelText("Files"), { target: { value: " " } });
    expect((seen.at(-1) as Record<string, unknown>).files).toBeUndefined();
    cleanup();
    render(<Held approval={false} seen={[]} />);
    fireEvent.change(screen.getByLabelText("Messenger"), { target: { value: "telegram" } });
    expect(screen.queryByLabelText("Files")).toBeNull();
  });

  it("leaves fields shown with labels to the workflow file", () => {
    expect(shownFields(["total"])).toBe("total");
    expect(shownFields(undefined)).toBe("");
    expect(shownFields([{ field: "total", label: "Total" }])).toBeUndefined();
  });
});

