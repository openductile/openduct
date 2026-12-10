// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Computer use in the builder: the computer step's form (the model, the desktop the installation's admin named, the
// task, its limits), what it says on the canvas, and the sessions that run now, each with a Stop button.

import { useEffect, useState } from "react";
import { call } from "./api";
import { Area, CredentialPicker, Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;
type Session = { id: string; workflow: string; step: string; desktop: string; actions: number; stopping: boolean };
type Computer = { desktops: string[]; sessions: Session[] };

export function freshComputer(name: string): Record<string, unknown> {
  return { name, computer: { credential: "", desktop: "", input: "{{ value.task }}" } };
}

/** What a computer step says on the canvas. */
export function computerSummary(f: Fields): string {
  const task = String(f.input ?? "");
  return `on ${String(f.desktop ?? "")}: ${task.length > 44 ? `${task.slice(0, 43)}…` : task}`;
}

export function ComputerBody(props: { fields: Fields; set: Put }) {
  const { fields, set } = props;
  const [desktops, setDesktops] = useState<string[] | null>(null);
  useEffect(() => {
    call<Computer>("GET", "/api/computer")
      .then((c) => setDesktops(c.desktops))
      .catch(() => undefined);
  }, []);
  const desktop = String(fields.desktop ?? "");
  return (
    <>
      {desktops && desktops.length === 0 && (
        <p className="tg-note">
          This installation has no desktop: its admin runs one (a machine or a container of its own, with a VNC server) and starts OpenDuct with --desktop
          office=host:5900. The step can be written and tested (a test run connects to nothing).
        </p>
      )}
      <div className="row">
        <CredentialPicker kind="ai" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
        <label className="narrow">
          Desktop
          <select value={desktop} onChange={(e) => set("desktop", e.target.value)}>
            <option value="">{desktops?.length || desktop ? "choose" : "none here"}</option>
            {[...new Set([...(desktops ?? []), ...(desktop ? [desktop] : [])])].map((d) => (
              <option key={d} value={d}>
                {d}
              </option>
            ))}
          </select>
        </label>
        <CredentialPicker kind="computer" value={String(fields.desktop_credential ?? "")} onChange={(v) => set("desktop_credential", v || undefined)} optional />
      </div>
      <Area label="Task" hint="what to do on the desktop, in full" value={String(fields.input ?? "")} onChange={(v) => set("input", v)} />
      <Area label="Instructions" hint="how to go about it; what never to do" value={String(fields.instructions ?? "")} onChange={(v) => set("instructions", v || undefined)} />
      <div className="row">
        <label className="narrow">
          Actions at most
          <input type="number" min={1} max={200} value={Number(fields.max_actions ?? 30)} onChange={(e) => set("max_actions", Number(e.target.value) || undefined)} />
        </label>
        <Text label="Time" value={String(fields.timeout ?? "")} onChange={(v) => set("timeout", v || undefined)} placeholder="10m (at most 30m)" />
        <label className="narrow">
          A person approves
          <select value={String(fields.approve ?? "none")} onChange={(e) => set("approve", e.target.value === "none" ? undefined : e.target.value)}>
            <option value="none">nothing</option>
            <option value="all">every action</option>
          </select>
        </label>
      </div>
      <p className="tg-note">The model sees pictures of the desktop and acts on it. Give it a desktop that holds only what the task needs.</p>
    </>
  );
}

/** The desktop sessions that run now, each with a Stop button: shown only while there are some. */
export function ComputerSessions() {
  const [sessions, setSessions] = useState<Session[]>([]);
  const load = () =>
    call<Computer>("GET", "/api/computer")
      .then((c) => setSessions(c.sessions))
      .catch(() => undefined);
  useEffect(() => {
    void load();
    const every = setInterval(() => void load(), 10000);
    return () => clearInterval(every);
  }, []);
  if (sessions.length === 0) return null;
  return (
    <div className="approvals" role="region" aria-label="Desktop sessions">
      {sessions.map((s) => (
        <div key={s.id} className="row">
          <span>
            <b>{s.workflow}</b> is working the desktop {s.desktop}: {s.actions} action{s.actions === 1 ? "" : "s"} so far
          </span>
          <button type="button" disabled={s.stopping} onClick={() => void call("POST", `/api/computer/sessions/${s.id}/stop`).catch(() => undefined).then(load)}>
            {s.stopping ? "Stopping" : "Stop"}
          </button>
        </div>
      ))}
    </div>
  );
}
