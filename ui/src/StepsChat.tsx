// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The chat during a run in the builder: a `chat_message` step says something to the person now, or asks a question
// and waits for their next message. Its form, its first settings, and what it says on the canvas.

import { Text } from "./Steps";

type Fields = Record<string, unknown>;

/** The steps this file has the forms of. */
export const CHAT_KINDS = ["chat_message"];

export function freshChat(name: string): Record<string, unknown> {
  return { name, chat_message: { say: "One moment, looking that up..." } };
}

const short = (v: unknown, n: number) => {
  const t = typeof v === "string" ? v : "";
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
};

/** What the step says on the canvas. */
export function chatSummary(f: Fields): string {
  return "ask" in f ? `ask: ${short(f.ask, 34)}` : `say: ${short(f.say, 34)}`;
}

/** The step's form: say or ask; a question's wait and what happens when it runs out. */
export function ChatBody(props: { fields: Fields; setBody: (v: unknown) => void }) {
  const f = props.fields;
  const asks = "ask" in f;
  const text = String((asks ? f.ask : f.say) ?? "");
  const set = (k: string, v: unknown) => {
    const next = { ...f, [k]: v };
    if (v === undefined || v === "") delete next[k];
    props.setBody(next);
  };
  return (
    <>
      <label>
        What it does
        <select value={asks ? "ask" : "say"} onChange={(e) => props.setBody(e.target.value === "ask" ? { ask: text } : { say: text })}>
          <option value="say">Say something now, before the answer</option>
          <option value="ask">Ask a question and wait for the reply</option>
        </select>
      </label>
      <Text label={asks ? "Question" : "Message"} wide value={text} placeholder={asks ? "Which size would you like?" : "One moment..."} onChange={(v) => props.setBody({ ...f, [asks ? "ask" : "say"]: v })} />
      {asks && (
        <>
          <Text label="Wait at most" value={String(f.timeout ?? "")} placeholder="1h (at most 90d)" onChange={(v) => set("timeout", v.trim())} />
          <label>
            If no reply comes
            <select value={f.on_timeout === "continue" ? "continue" : "fail"} onChange={(e) => set("on_timeout", e.target.value === "fail" ? undefined : e.target.value)}>
              <option value="fail">the step fails</option>
              <option value="continue">go on: timed_out is true</option>
            </select>
          </label>
          <p className="hint">The person's next message in the conversation is the reply: steps.this.message, and steps.this.files.</p>
        </>
      )}
    </>
  );
}
