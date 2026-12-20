// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The email step's form: sent through your own mail server, or via a provider you have an account with - on your own
// credential - with the message, a provider's template, and how it is sent: once for a key, and what an address on
// the suppression list does. And the suppression step's: a delivery event, or an address added, taken off or checked.

import { Area, CredentialPicker, Text } from "./Steps";
import { Attachments } from "./StepsFiles"; // files

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** The providers an email step sends through: the app each is, what its streams are called, and what it cannot do. */
export const PROVIDERS: { via: string; app: string; label: string; stream?: string; note: string }[] = [
  { via: "postmark", app: "postmark", label: "Postmark", stream: "Message stream", note: "Up to 50 people; a template by its alias or number." },
  { via: "resend", app: "resend", label: "Resend", note: "Keeps the key it is sent for a day: a send tried again goes once." },
  { via: "ses", app: "amazon_ses", label: "Amazon SES", stream: "Configuration set", note: "Up to 50 people; a template by its name, no files with one." },
  { via: "sendgrid", app: "sendgrid", label: "SendGrid", note: "Gives no message id back." },
  { via: "mailgun", app: "mailgun", label: "Mailgun", note: "One tag; no files." },
  { via: "brevo", app: "brevo", label: "Brevo", note: "A template by its number." },
  { via: "mailjet", app: "mailjet", label: "Mailjet", note: "A template by its number; no tags." },
];

/** The credential kind a step sending via `via` names: the provider's app, or a mail server. */
export function emailCredentialKind(via: unknown): string {
  return PROVIDERS.find((p) => p.via === via)?.app ?? "email";
}

export function EmailBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const provider = PROVIDERS.find((p) => p.via === fields.via);
  const once = String(fields.once ?? "");
  return (
    <>
      <label>
        Send through
        <select
          value={provider?.via ?? ""}
          // Another provider's credential is of another kind: it is picked again.
          onChange={(e) => props.setBody({ ...fields, via: e.target.value || undefined, credential: "" })}
        >
          <option value="">Your own mail server (SMTP)</option>
          {PROVIDERS.map((p) => (
            <option key={p.via} value={p.via}>
              {p.label}
            </option>
          ))}
        </select>
      </label>
      {provider && <p className="hint">{provider.note}</p>}
      <CredentialPicker kind={emailCredentialKind(fields.via)} value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
      <Text label="To" value={String(fields.to ?? "")} onChange={(v) => set("to", v)} placeholder="addresses, separated by commas" wide />
      <div className="row">
        <Text label="Cc" value={String(fields.cc ?? "")} onChange={(v) => set("cc", v || undefined)} />
        <Text label="Bcc" value={String(fields.bcc ?? "")} onChange={(v) => set("bcc", v || undefined)} />
        <Text label="Reply to" value={String(fields.reply_to ?? "")} onChange={(v) => set("reply_to", v || undefined)} />
      </div>
      {provider && <Text label="From (an address the provider lets you send from)" value={String(fields.from ?? "")} onChange={(v) => set("from", v || undefined)} wide />}
      <Text label="Subject" value={String(fields.subject ?? "")} onChange={(v) => set("subject", v)} wide />
      <Area label="Text" hint="text, with formulas in {{ }}" value={String(fields.text ?? "")} onChange={(v) => set("text", v || undefined)} />
      <Area label="HTML" hint="optional: sent beside the text" value={String(fields.html ?? "")} onChange={(v) => set("html", v || undefined)} />
      {provider && (
        <div className="row">
          <Text label="Or the provider's template" value={String(fields.template ?? "")} onChange={(v) => set("template", v || undefined)} />
          {fields.template !== undefined && <Text label="Its values" value={String(fields.values ?? "")} onChange={(v) => set("values", v || undefined)} placeholder="{{ value }}" />}
          {provider.stream && <Text label={provider.stream} value={String(fields.stream ?? "")} onChange={(v) => set("stream", v || undefined)} />}
        </div>
      )}
      <Attachments value={fields.attachments} onChange={(v) => set("attachments", v)} /> {/* files */}
      <div className="row">
        <Text label="Send once for this key (optional)" value={once} onChange={(v) => set("once", v || undefined)} placeholder="verify:{{ value.user_id }}" />
        {once !== "" && <Text label="Remembered for" value={String(fields.once_for ?? "")} onChange={(v) => set("once_for", v || undefined)} placeholder="30d" />}
        <label>
          An address on the suppression list
          <select value={String(fields.on_suppressed ?? "continue")} onChange={(e) => set("on_suppressed", e.target.value === "continue" ? undefined : e.target.value)}>
            <option value="continue">Is left out</option>
            <option value="fail">Fails the step</option>
          </select>
        </label>
      </div>
    </>
  );
}

/** A new suppression step: the delivery event the workflow's trigger brought. */
export function freshSuppression(name: string): Record<string, unknown> {
  return { name, suppression: { event: "{{ value }}" } };
}

const SUPPRESSION_ACTIONS: [string, string][] = [
  ["event", "Keep up with a delivery event"],
  ["add", "Add an address"],
  ["remove", "Take an address off"],
  ["check", "Check an address"],
];

export function SuppressionBody(props: { fields: Fields; setBody: (v: unknown) => void }) {
  const { fields, setBody } = props;
  const action = SUPPRESSION_ACTIONS.find(([a]) => a in fields)?.[0] ?? "event";
  const put = (name: string, value: unknown) => setBody({ ...fields, [name]: value });
  return (
    <>
      <label>
        What it does
        <select value={action} onChange={(e) => setBody(e.target.value === "event" ? { event: "{{ value }}" } : { [e.target.value]: "" })}>
          {SUPPRESSION_ACTIONS.map(([a, label]) => (
            <option key={a} value={a}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {action === "event" ? (
        <>
          <Text label="The delivery event (a provider trigger's)" value={String(fields.event ?? "")} onChange={(v) => put("event", v)} wide />
          <Text label="Soft bounces in a row before an address is listed" value={String(fields.soft_bounces ?? "")} onChange={(v) => put("soft_bounces", v.trim() === "" ? undefined : Number(v) || v)} placeholder="3" />
        </>
      ) : (
        <Text label="The address" value={String(fields[action] ?? "")} onChange={(v) => put(action, v)} wide />
      )}
      {action === "add" && (
        <label>
          Why
          <select value={String(fields.reason ?? "manual")} onChange={(e) => put("reason", e.target.value === "manual" ? undefined : e.target.value)}>
            <option value="manual">Added by hand</option>
            <option value="hard_bounce">It bounced</option>
            <option value="complaint">They complained</option>
            <option value="unsubscribe">They unsubscribed</option>
          </select>
        </label>
      )}
    </>
  );
}
