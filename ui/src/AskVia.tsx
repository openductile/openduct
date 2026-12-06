// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Send and wait in a messenger: a form step's or an approval's question sent to Slack, Teams, Telegram, Discord,
// Google Chat, WhatsApp or e-mail, with buttons that open its page. The run waits as it does for any form.

type Fields = Record<string, unknown>;

export const MESSENGERS: [string, string, string][] = [
  ["slack", "Slack", "#channel or its id"],
  ["teams", "Microsoft Teams", "the channel's id (with the team) or a chat's id"],
  ["telegram", "Telegram", "the chat's id, or @channel"],
  ["discord", "Discord", "the channel's id (a bot)"],
  ["google_chat", "Google Chat", "spaces/AAAA (signed in)"],
  ["whatsapp", "WhatsApp", "the number, with its country code"],
  ["email", "E-mail", "boss@example.com, deputy@example.com"],
];

function text(v: unknown): string {
  return typeof v === "string" || typeof v === "number" ? String(v) : "";
}

/** Where a form step's or an approval's question is sent, if anywhere. */
export function AskVia(props: { via: unknown; approval: boolean; onChange: (v: Fields | undefined) => void }) {
  const via = (props.via && typeof props.via === "object" ? props.via : undefined) as Fields | undefined;
  const app = text(via?.app);
  const set = (k: string, v: string) => {
    const next: Fields = { ...(via ?? {}), [k]: v };
    if (!v) delete next[k];
    props.onChange(next);
  };
  const choose = (a: string) => props.onChange(a ? { app: a, credential: text(via?.credential) || undefined, to: text(via?.to) || undefined } : undefined);
  const hint = MESSENGERS.find(([id]) => id === app)?.[2] ?? "";
  return (
    <fieldset className="ff-via">
      <legend>Ask in a messenger</legend>
      <label className="ff-line">
        <span>Send the question to</span>
        <select aria-label="Messenger" value={app} onChange={(e) => choose(e.target.value)}>
          <option value="">nowhere: I send its address myself</option>
          {MESSENGERS.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
      </label>
      {app && (
        <>
          <div className="ff-pair">
            <label className="ff-line">
              <span>{app === "email" ? "Mail server credential (SMTP)" : "Credential"}</span>
              <input aria-label="Credential" value={text(via?.credential)} onChange={(e) => set("credential", e.target.value)} />
            </label>
            <label className="ff-line">
              <span>To</span>
              <input aria-label="To" value={text(via?.to)} placeholder={hint} onChange={(e) => set("to", e.target.value)} />
            </label>
          </div>
          {app === "teams" && (
            <label className="ff-line">
              <span>Team (for a channel)</span>
              <input aria-label="Team" value={text(via?.team)} onChange={(e) => set("team", e.target.value)} />
            </label>
          )}
          {app === "email" && (
            <label className="ff-line">
              <span>Subject</span>
              <input aria-label="Subject" value={text(via?.subject)} placeholder="the title" onChange={(e) => set("subject", e.target.value)} />
            </label>
          )}
          <label className="ff-line">
            <span>Message</span>
            <textarea aria-label="Message" value={text(via?.text)} placeholder="the title and the description" onChange={(e) => set("text", e.target.value)} />
          </label>
          {!props.approval && (
            <label className="ff-line">
              <span>Its button</span>
              <input aria-label="Button" value={text(via?.button)} placeholder="Answer" onChange={(e) => set("button", e.target.value)} />
            </label>
          )}
          <p className="hint">
            {props.approval
              ? "The message has a button for each choice. Each opens the approval's page with that choice made: one more press sends it, so a link preview answers nothing."
              : "The message has a button that opens the form's page."}{" "}
            Anyone who has the message can answer: send it to the people who decide. What the messenger answered is <code>.sent</code>.
          </p>
        </>
      )}
    </fieldset>
  );
}
