// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Log streaming, for the installation's admin: the places audit entries and finished runs are sent to (a webhook,
// a syslog server, a Sentry project), what each takes, a try, and how each has done.

import { useEffect, useState, type FormEvent } from "react";
import { api, type LogStream, type LogStreamChange, type LogStreamEvents, type LogStreamKind } from "./api";
import { Sym } from "./Sym";
import "./logStreams.css";

const KINDS: { kind: LogStreamKind; label: string }[] = [
  { kind: "webhook", label: "Webhook" },
  { kind: "syslog", label: "Syslog" },
  { kind: "sentry", label: "Sentry" },
];
const EVENTS: { events: LogStreamEvents; label: string }[] = [
  { events: "audit", label: "Audit entries" },
  { events: "runs", label: "Every finished run" },
  { events: "failed_runs", label: "Failed runs" },
];
const SECRET: Record<LogStreamKind, string> = {
  webhook: "Signing secret (optional)",
  syslog: "",
  sentry: "The project's DSN",
};

type Note = { ok: boolean; text: string } | null;

function Destination(props: { stream: LogStream | null; onSaved: () => void; onClose: () => void }) {
  const old = props.stream;
  const [d, setD] = useState<LogStreamChange>(
    old ? { name: old.name, kind: old.kind, on: old.on, events: old.events, address: old.address, port: old.port, tls: old.tls } : { name: "", kind: "webhook", on: true, events: ["audit"], address: "", port: 6514, tls: true },
  );
  const [note, setNote] = useState<Note>(null);
  const kind = d.kind ?? "webhook";
  const set = (change: LogStreamChange) => setD({ ...d, ...change });
  const toggle = (e: LogStreamEvents, on: boolean) => set({ events: on ? [...(d.events ?? []), e] : (d.events ?? []).filter((x) => x !== e) });
  const save = async (e: FormEvent) => {
    e.preventDefault();
    setNote(null);
    const sent = { ...d };
    if (!sent.secret) delete sent.secret;
    if (kind !== "syslog") {
      delete sent.port;
      delete sent.tls;
    }
    try {
      if (old) await api.saveLogStream(old.id, sent);
      else await api.addLogStream(sent);
      props.onSaved();
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot save it" });
    }
  };
  return (
    <form className="log-stream-form" onSubmit={save}>
      <label>
        Name
        <input value={d.name ?? ""} maxLength={60} placeholder="Security team's SIEM" onChange={(e) => set({ name: e.target.value })} />
      </label>
      <label>
        Kind
        <select value={kind} disabled={Boolean(old)} onChange={(e) => set({ kind: e.target.value as LogStreamKind })}>
          {KINDS.map((k) => (
            <option key={k.kind} value={k.kind}>
              {k.label}
            </option>
          ))}
        </select>
      </label>
      {kind !== "sentry" && (
        <label>
          {kind === "webhook" ? "Address" : "Server"}
          <input value={d.address ?? ""} placeholder={kind === "webhook" ? "https://siem.example.com/openduct" : "logs.example.com"} onChange={(e) => set({ address: e.target.value })} />
        </label>
      )}
      {kind === "syslog" && (
        <>
          <label>
            Port
            <input type="number" min={1} max={65535} value={d.port ?? 6514} onChange={(e) => set({ port: Number(e.target.value) })} />
          </label>
          <label className="switch-line">
            <input type="checkbox" checked={d.tls ?? true} onChange={(e) => set({ tls: e.target.checked })} />
            Over TLS
          </label>
          <label>
            The server's CA, if not a public one (PEM)
            <textarea rows={3} placeholder={old?.ca ? "Kept: paste a new one to change it" : "-----BEGIN CERTIFICATE-----"} onChange={(e) => set({ ca: e.target.value })} />
          </label>
        </>
      )}
      {kind !== "syslog" && (
        <label>
          {SECRET[kind]}
          <input type="password" autoComplete="off" value={d.secret ?? ""} placeholder={old?.secret ? "Kept: type a new one to change it" : ""} onChange={(e) => set({ secret: e.target.value })} />
        </label>
      )}
      <fieldset className="log-stream-events">
        <legend>Sends</legend>
        {EVENTS.map((x) => (
          <label className="switch-line" key={x.events}>
            <input type="checkbox" checked={(d.events ?? []).includes(x.events)} onChange={(e) => toggle(x.events, e.target.checked)} />
            {x.label}
          </label>
        ))}
      </fieldset>
      <label className="switch-line">
        <input type="checkbox" checked={d.on ?? true} onChange={(e) => set({ on: e.target.checked })} />
        On
      </label>
      <span className="set-inline">
        <button>Save</button>
        <button type="button" className="quiet" onClick={props.onClose}>
          Cancel
        </button>
        {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
      </span>
    </form>
  );
}

export function LogStreams() {
  const [streams, setStreams] = useState<LogStream[] | null>(null);
  const [editing, setEditing] = useState<LogStream | "new" | null>(null);
  const [note, setNote] = useState<Note>(null);
  const load = () =>
    api
      .logStreams()
      .then((r) => setStreams(r.destinations))
      .catch((e: Error) => setNote({ ok: false, text: e.message }));
  useEffect(() => {
    void load();
  }, []);
  if (!streams) return note ? <p className="error">{note.text}</p> : <span className="set-value">…</span>;
  const tryIt = async (s: LogStream) => {
    setNote(null);
    try {
      await api.tryLogStream(s.id);
      setNote({ ok: true, text: `Sent a test to ${s.name}.` });
    } catch (err) {
      setNote({ ok: false, text: `${s.name}: ${err instanceof Error ? err.message : "not reached"}` });
    }
  };
  const remove = async (s: LogStream) => {
    if (!window.confirm(`Stop sending to ${s.name}?`)) return;
    try {
      await api.removeLogStream(s.id);
      await load();
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot remove it" });
    }
  };
  return (
    <div className="log-streams">
      <p className="hint">Audit entries and finished runs, sent as they happen to your own tools. Each event is tried 5 times; up to 1,000 wait per place.</p>
      {streams.length === 0 && <p className="hint">Nothing is streamed yet.</p>}
      {streams.map((s) => (
        <div className="log-stream" key={s.id}>
          <strong>{s.name}</strong>
          <span className="set-value">
            {KINDS.find((k) => k.kind === s.kind)?.label}
            {s.on ? "" : " (off)"} · {s.events.map((e) => EVENTS.find((x) => x.events === e)?.label).join(", ")}
          </span>
          <span className="set-value">
            {s.sent} sent{s.failed ? ` · ${s.failed} not sent` : ""}
            {s.dropped ? ` · ${s.dropped} dropped` : ""}
          </span>
          {s.last_error && <span className="error">{s.last_error}</span>}
          <span className="set-inline">
            <button type="button" className="quiet" aria-label={`Send a test to ${s.name}`} onClick={() => void tryIt(s)}>
              <Sym name="send" />
            </button>
            <button type="button" className="quiet" aria-label={`Change ${s.name}`} onClick={() => setEditing(s)}>
              <Sym name="pencil" />
            </button>
            <button type="button" className="quiet danger-quiet" aria-label={`Remove ${s.name}`} onClick={() => void remove(s)}>
              <Sym name="trash" />
            </button>
          </span>
        </div>
      ))}
      {editing ? (
        <Destination
          stream={editing === "new" ? null : editing}
          onClose={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            void load();
          }}
        />
      ) : (
        <button type="button" className="quiet" onClick={() => setEditing("new")}>
          <Sym name="plus" />
          Stream to a new place
        </button>
      )}
      {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
    </div>
  );
}
