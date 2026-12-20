// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The intake step's form: the fields a conversation fills in, each with its question, and a preview that plays a
// conversation through the settings as they are - each reply, stage and the record after it. The model only reads
// what a message gives; the step's own rules ask, count tries and confirm.

import { useState } from "react";
import type { Step } from "./api";
import { call } from "./api";
import { Area, CredentialPicker, ModelPicker, Text } from "./Steps";

type Fields = Record<string, unknown>;
type IntakeField = { name?: string; ask?: string; type?: string; choices?: string[]; required?: boolean; label?: string; description?: string };

export const INTAKE_KIND = { kind: "intake", label: "Fill in fields by conversation", hint: "Ask for what is still missing, one message at a time, until every field is filled and confirmed" };

const TYPES = ["string", "number", "integer", "boolean", "date", "file"];

/** A new intake step: one field, asked of whoever sent the message. */
export function freshIntake(name: string): Step {
  return { name, intake: { key: "{{ value.from }}", message: "{{ value.text }}", fields: [{ name: "request", ask: "How can we help?" }] } };
}

const list = (v: unknown) => (Array.isArray(v) ? v.map(String).join(", ") : "");
const items = (text: string) =>
  text
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);

/** A line about an intake step on the canvas: the fields it fills. */
export function intakeSummary(f: Fields): string {
  const names = (Array.isArray(f.fields) ? (f.fields as IntakeField[]) : []).map((x) => x.name).filter(Boolean) as string[];
  if (!names.length) return "fill in fields by conversation";
  const shown = names.length > 3 ? `${names.slice(0, 3).join(", ")} and ${names.length - 3} more` : names.join(", ");
  return `ask for ${shown}`;
}

/** The messages written for the preview, one a line: `tap: Soon` is a tapped button, anything else what was written. */
export function messagesOf(text: string): { message?: string; choice?: string }[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter(Boolean)
    .map((l) => (/^tap:/i.test(l) ? { choice: l.slice(4).trim() } : { message: l }));
}

function FieldRows({ value, onChange }: { value: IntakeField[]; onChange: (v: IntakeField[]) => void }) {
  const change = (i: number, part: Partial<IntakeField>) =>
    onChange(
      value.map((x, j) => {
        if (j !== i) return x;
        const next: IntakeField = { ...x, ...part };
        for (const k of Object.keys(next) as (keyof IntakeField)[]) if (next[k] === undefined) delete next[k];
        return next;
      }),
    );
  return (
    <>
      <div className="rows">
        {value.map((f, i) => (
          <div className="case-row" key={i}>
            <input aria-label="Field name" placeholder="name" value={f.name ?? ""} onChange={(e) => change(i, { name: e.target.value.replace(/[^A-Za-z0-9_]/g, "_") })} />
            <input aria-label="Question" placeholder="the question that asks for it" value={f.ask ?? ""} onChange={(e) => change(i, { ask: e.target.value || undefined })} />
            <select aria-label="Field type" value={f.type ?? "string"} onChange={(e) => change(i, { type: e.target.value === "string" ? undefined : e.target.value, choices: e.target.value === "string" ? f.choices : undefined })}>
              {TYPES.map((t) => (
                <option key={t}>{t}</option>
              ))}
            </select>
            {(f.type ?? "string") === "string" && (
              <input aria-label="Choices" placeholder="choices, as buttons (optional)" value={list(f.choices)} onChange={(e) => change(i, { choices: items(e.target.value).length ? items(e.target.value) : undefined })} />
            )}
            <label className="check" title="Asked until it is given; one that is not is asked once and may be skipped">
              <input type="checkbox" checked={f.required !== false} onChange={(e) => change(i, { required: e.target.checked ? undefined : false })} />
              needed
            </label>
            <button className="icon-button remove" title="Remove the field" aria-label="Remove the field" disabled={value.length < 2} onClick={() => onChange(value.filter((_, j) => j !== i))}>
              ✕
            </button>
          </div>
        ))}
      </div>
      <button className="quiet add-row" onClick={() => onChange([...value, { name: `field_${value.length + 1}`, ask: "" }])}>
        + Field
      </button>
    </>
  );
}

type Turn = { stage: string; reply: string; buttons: { id: string; title: string }[]; record: Fields; refused?: Fields; read?: string };

/** Plays a conversation through the settings: nothing is kept and nothing is sent. */
function Played({ fields }: { fields: Fields }) {
  const [text, setText] = useState("Hello\n");
  const [model, setModel] = useState(false);
  const [turns, setTurns] = useState<{ said: { message?: string; choice?: string }; turn: Turn }[] | null>(null);
  const [trouble, setTrouble] = useState("");
  const [busy, setBusy] = useState(false);
  const play = async (lines: string) => {
    const messages = messagesOf(lines);
    if (!messages.length) return setTrouble("Write a message or two first.");
    setBusy(true);
    setTrouble("");
    try {
      const played = await call<{ turns: Turn[] }>("POST", "/api/intake/play", { intake: fields, messages, model, format: 2 });
      setTurns(played.turns.map((turn, i) => ({ said: messages[i] ?? {}, turn })));
    } catch (e) {
      setTurns(null);
      setTrouble(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const tap = (id: string) => {
    const next = `${text.trimEnd()}\ntap: ${id}\n`;
    setText(next);
    void play(next);
  };
  const last = turns?.[turns.length - 1]?.turn;
  return (
    <details className="more">
      <summary>Try a conversation</summary>
      <Area label="What the person sends" hint="one message a line; tap: Soon taps a button" value={text} onChange={setText} />
      <div className="row">
        <button onClick={() => void play(text)} disabled={busy}>
          {busy ? "Playing…" : "Play"}
        </button>
        {typeof fields.credential === "string" && fields.credential && (
          <label className="check" title="The credential's model reads each message for real; without it, each message answers the question asked">
            <input type="checkbox" checked={model} onChange={(e) => setModel(e.target.checked)} />
            Read with the model
          </label>
        )}
      </div>
      {trouble && <p className="error">{trouble}</p>}
      {turns && (
        <ol className="rows" aria-label="The conversation played">
          {turns.map(({ said, turn }, i) => (
            <li key={i}>
              <div className="hint">{said.choice !== undefined ? `taps ${said.choice}` : said.message}</div>
              <div>
                <strong>{turn.stage}</strong> {turn.reply}
                {turn.refused && <span className="hint"> - not taken: {Object.entries(turn.refused).map(([k, v]) => `${k} (${String(v)})`).join(", ")}</span>}
              </div>
              {i === turns.length - 1 && turn.buttons.length > 0 && (
                <div className="row">
                  {turn.buttons.map((b) => (
                    <button className="quiet" key={b.id} onClick={() => tap(b.id)} disabled={busy}>
                      {b.title}
                    </button>
                  ))}
                </div>
              )}
            </li>
          ))}
        </ol>
      )}
      {last && (
        <p className="hint">
          The record: {Object.entries(last.record).map(([k, v]) => `${k}: ${v === null ? "-" : typeof v === "object" ? "(a file)" : String(v)}`).join("; ")}
        </p>
      )}
      <p className="hint">Nothing is kept and nothing is sent.</p>
    </details>
  );
}

export function IntakeBody({ fields, setBody }: { fields: Fields; setBody: (v: unknown) => void }) {
  const set = (name: string, value: unknown) => {
    const out: Fields = { ...fields, [name]: value };
    if (value === undefined || value === "") delete out[name];
    setBody(out);
  };
  const rows = Array.isArray(fields.fields) ? (fields.fields as IntakeField[]) : [];
  const texts = (fields.texts ?? {}) as Fields;
  const setText = (name: string, value: string) => {
    const next: Fields = { ...texts, [name]: value };
    if (!value) delete next[name];
    set("texts", Object.keys(next).length ? next : undefined);
  };
  const store = fields.store;
  const table = store === undefined ? "" : typeof store === "object" && store && !("store" in store) ? String((store as Fields).table ?? "") : null;
  const credential = String(fields.credential ?? "");
  return (
    <>
      <div className="row">
        <Text label="Whose conversation" value={String(fields.key ?? "")} onChange={(v) => set("key", v)} placeholder="{{ value.from }}" />
        <Text label="The message" value={String(fields.message ?? "")} onChange={(v) => set("message", v)} placeholder="{{ value.text }}" wide />
      </div>
      <div className="row">
        <Text label="A tapped button (optional)" value={String(fields.choice ?? "")} onChange={(v) => set("choice", v || undefined)} placeholder="{{ value.button_id }}" />
        <Text label="A file sent (optional)" value={String(fields.file ?? "")} onChange={(v) => set("file", v || undefined)} placeholder="{{ value.image }}" />
      </div>
      <div className="row top">
        <CredentialPicker kind="ai" value={credential} onChange={(v) => set("credential", v || undefined)} optional />
        {credential && <ModelPicker credential={credential} value={String(fields.model ?? "")} onChange={(v) => set("model", v || undefined)} />}
      </div>
      <p className="hint">
        {credential
          ? "The model only reads what each message gives for the fields - never who sent it or what was found before. The step asks, counts tries and confirms."
          : "With no model, each message is taken as the answer to the question asked."}
      </p>
      <FieldRows value={rows} onChange={(v) => set("fields", v)} />
      <details className="more">
        <summary>Tries, confirming and words</summary>
        <div className="row">
          <label className="narrow">
            Tries
            <input type="number" min={1} max={10} placeholder="2" value={String(fields.attempts ?? "")} onChange={(e) => set("attempts", e.target.value === "" ? undefined : Number(e.target.value))} />
          </label>
          <Text label="A new conversation after" value={String(fields.expires ?? "")} onChange={(v) => set("expires", v || undefined)} placeholder="2d" />
          {table !== null && <Text label="Kept in the data table" value={table} onChange={(v) => set("store", v ? { table: v } : undefined)} placeholder="intake" />}
        </div>
        {table === null && <p className="hint">Kept in a store of the workflow's own: edit it as text.</p>}
        <label className="check">
          <input type="checkbox" checked={fields.confirm !== false} onChange={(e) => set("confirm", e.target.checked ? undefined : false)} />
          Show a summary to confirm before it is done
        </label>
        <label className="check" title="Only the step's own sentences go to the model, never a value">
          <input type="checkbox" checked={fields.word_with_model === true} disabled={!credential} onChange={(e) => set("word_with_model", e.target.checked || undefined)} />
          Reply in the person's language (the model words the step's sentences)
        </label>
        <Text label="Words that start over" value={list(fields.restart_words)} onChange={(v) => set("restart_words", items(v).length ? items(v) : undefined)} placeholder="start over, restart, reset" wide />
        <Text label="Said first" value={String(texts.start ?? "")} onChange={(v) => setText("start", v)} placeholder="Hi! A few questions to log your request." wide />
        <Text label="Said when done" value={String(texts.done ?? "")} onChange={(v) => setText("done", v)} placeholder="Thank you, that is everything." wide />
        <Text label="Said when a person takes over" value={String(texts.hand_off ?? "")} onChange={(v) => setText("hand_off", v)} placeholder="Thank you. Someone from our team will take it from here." wide />
        {credential && <Area label="Instructions" hint="optional: a few words more for the model about the messages it reads" value={String(fields.instructions ?? "")} onChange={(v) => set("instructions", v || undefined)} />}
      </details>
      <Played fields={fields} />
      <p className="hint">Gives stage (asking, confirm, done, hand_off, restarted), reply, buttons, record, found and missing. It sends nothing: send reply with the channel's step.</p>
    </>
  );
}
