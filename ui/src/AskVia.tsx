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

/** The messengers whose buttons call back, so an approval may be answered in the chat. */
export const CALL_BACK = ["telegram", "slack", "discord", "whatsapp"];

/** The fields a message shows, as the box writes them: names apart by commas - or none to show, when one says more
 * (a label, a format), which the workflow file holds as it is. */
export function shownFields(show: unknown): string | undefined {
  if (!Array.isArray(show)) return "";
  return show.every((f) => typeof f === "string") ? show.join(", ") : undefined;
}

function text(v: unknown): string {
  return typeof v === "string" || typeof v === "number" ? String(v) : "";
}

/** Where a form step's or an approval's question is sent, if anywhere. */
export function AskVia(props: { via: unknown; approval: boolean; onChange: (v: Fields | undefined) => void }) {
  const via = (props.via && typeof props.via === "object" ? props.via : undefined) as Fields | undefined;
  const app = text(via?.app);
  const set = (k: string, v: unknown) => {
    const next: Fields = { ...(via ?? {}), [k]: v };
    if (v === "" || v === undefined || v === false) delete next[k];
    props.onChange(next);
  };
  const inChat = via?.answer === "in_chat";
  const shown = shownFields(via?.show);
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
          {props.approval && CALL_BACK.includes(app) && (
            <div className="ff-pair">
              <label className="ff-line">
                <span>Answered</span>
                <select aria-label="Answered" value={inChat ? "in_chat" : "page"} onChange={(e) => set("answer", e.target.value === "in_chat" ? "in_chat" : undefined)}>
                  <option value="page">on its page (each button opens it)</option>
                  <option value="in_chat">in the chat (a press is the answer)</option>
                </select>
              </label>
              {inChat && (
                <label className="check">
                  <input type="checkbox" aria-label="Change button" checked={via?.change === true} onChange={(e) => set("change", e.target.checked)} /> A Change button
                </label>
              )}
            </div>
          )}
          {props.approval && (
            <label className="ff-line">
              <span>Files sent with it</span>
              <input
                aria-label="Files"
                value={text(via?.files)}
                placeholder="none - or {{ steps.render.file }}: the picture or video it is about"
                onChange={(e) => set("files", e.target.value.trim() || undefined)}
              />
            </label>
          )}
          {props.approval &&
            (shown === undefined ? (
              <p className="hint">The fields its message shows have labels or formats: they are set in the workflow file.</p>
            ) : (
              <label className="ff-line">
                <span>Fields the message shows</span>
                <input
                  aria-label="Fields shown"
                  value={shown}
                  placeholder="none - or total, delivery (of the run's value)"
                  onChange={(e) => {
                    const names = e.target.value.split(",").map((f) => f.trim()).filter(Boolean);
                    set("show", names.length ? names : undefined);
                  }}
                />
              </label>
            ))}
          <p className="hint">
            {props.approval
              ? inChat
                ? "The message has a button for each choice, pressed in the chat: the press is the answer. Only the person whose message started the run may press, unless the approvers say."
                : "The message has a button for each choice. Each opens the approval's page with that choice made: one more press sends it, so a link preview answers nothing."
              : "The message has a button that opens the form's page."}{" "}
            {inChat ? "" : "Anyone who has the message can answer: send it to the people who decide. "}What the messenger answered is <code>.sent</code>.
          </p>
        </>
      )}
    </fieldset>
  );
}
