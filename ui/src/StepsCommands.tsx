// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Commands in the builder: the command step's form (a program the installation's admin named, or a script through a
// shell the admin allowed), the ssh step's form, and what each says on the canvas. A form writes each argument as one
// item of a list: nothing here joins them into a line.

import { useEffect, useState } from "react";
import { call } from "./api";
import { Area, CredentialPicker, Expr, Pairs, Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** What the installation's admin allows of commands (`GET /api/commands`). */
export type Allowed = { enabled: boolean; programs: string[]; shells: string[]; ssh_trust_first_use: boolean; tools_unapproved: boolean };

export function freshCommand(name: string): Record<string, unknown> {
  return { name, command: { program: "", args: [] } };
}

export function freshSsh(name: string): Record<string, unknown> {
  return { name, ssh: { credential: "", command: "", args: [] } };
}

const short = (v: unknown, n: number) => {
  const t = String(v ?? "");
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
};

/** What a command or ssh step says on the canvas. */
export function commandSummary(kind: string, f: Fields): string {
  const args = Array.isArray(f.args) ? f.args.map(String).join(" ") : typeof f.args === "string" ? `(${f.args})` : "";
  const what = f.script !== undefined ? `${String(f.shell ?? "sh")} script` : `${String((kind === "ssh" ? f.command : f.program) ?? "")} ${args}`.trim();
  return kind === "ssh" ? `${short(what, 40)} on ${String(f.credential ?? "")}` : short(what, 56);
}

/** Arguments, one a line: each line is one argument, whatever it holds. */
function Args(props: { value: unknown; set: (v: unknown) => void }) {
  if (typeof props.value === "string") {
    return <Expr label="Arguments (an expression that gives the list)" value={props.value} onChange={(v) => props.set(v)} />;
  }
  const lines = Array.isArray(props.value) ? props.value.map(String) : [];
  return (
    <Area
      label="Arguments"
      hint="one a line; each line is one argument, never part of a command line"
      value={lines.join("\n")}
      onChange={(v) => props.set(v === "" ? [] : v.split("\n"))}
    />
  );
}

function Limits(props: { fields: Fields; set: Put; memory: boolean }) {
  const { fields, set } = props;
  return (
    <details>
      <summary>Input and limits</summary>
      <Area label="Input" hint="what the command reads" value={String(fields.input ?? "")} onChange={(v) => set("input", v || undefined)} />
      <div className="row">
        <Text label="Time" value={String(fields.timeout ?? "")} onChange={(v) => set("timeout", v || undefined)} placeholder="30s (at most 10m)" />
        <Text label="Output kept" value={String(fields.max_output ?? "")} onChange={(v) => set("max_output", v || undefined)} placeholder="1MB (at most 8MB)" />
        {props.memory && <Text label="Memory (Linux)" value={String(fields.memory ?? "")} onChange={(v) => set("memory", v || undefined)} placeholder="1GB" />}
      </div>
      <label className="check">
        <input type="checkbox" checked={fields.fail_on_exit !== false} onChange={(e) => set("fail_on_exit", e.target.checked ? undefined : false)} />
        An exit code other than 0 fails the step
      </label>
    </details>
  );
}

function What(props: { fields: Fields; setBody: (v: unknown) => void; word: "program" | "command"; shells: string[] }) {
  const { fields } = props;
  const script = fields.script !== undefined;
  const to = (asScript: boolean) => {
    const next: Fields = { ...fields };
    delete next.script;
    delete next.shell;
    delete next[props.word];
    if (asScript) next.script = "";
    else next[props.word] = "";
    props.setBody(next);
  };
  return (
    <label className="narrow">
      Runs
      <select value={script ? "script" : "program"} onChange={(e) => to(e.target.value === "script")}>
        <option value="program">{props.word === "program" ? "a program" : "a command"}</option>
        <option value="script" disabled={props.shells.length === 0 && !script}>
          a script
        </option>
      </select>
    </label>
  );
}

export function CommandBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const [allowed, setAllowed] = useState<Allowed | null>(null);
  const [roots, setRoots] = useState<string[]>([]);
  useEffect(() => {
    call<Allowed>("GET", "/api/commands")
      .then(setAllowed)
      .catch(() => undefined);
    call<{ roots: string[] }>("GET", "/api/storage/roots")
      .then((r) => setRoots(r.roots))
      .catch(() => undefined);
  }, []);
  const script = fields.script !== undefined;
  const programs = allowed?.programs ?? [];
  const shells = allowed?.shells ?? [];
  const program = String(fields.program ?? "");
  return (
    <>
      {allowed && !allowed.enabled && (
        <p className="tg-note">
          Commands are off on this installation: its admin starts OpenDuct with --allow-commands and names each program (--command df=/bin/df). The step can
          be written and tested (a test run runs nothing), and runs once they are on.
        </p>
      )}
      <div className="row">
        <What fields={fields} setBody={props.setBody} word="program" shells={shells} />
        {!script && (
          <label className="narrow">
            Program
            <select value={program} onChange={(e) => set("program", e.target.value)}>
              <option value="">{programs.length || program ? "choose" : "none allowed here"}</option>
              {[...new Set([...programs, ...(program ? [program] : [])])].map((p) => (
                <option key={p} value={p}>
                  {p}
                </option>
              ))}
            </select>
          </label>
        )}
        {script && (
          <label className="narrow">
            Shell
            <select value={String(fields.shell ?? "sh")} onChange={(e) => set("shell", e.target.value === "sh" ? undefined : e.target.value)}>
              {[...new Set([...shells, String(fields.shell ?? "sh")])].map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          </label>
        )}
      </div>
      {script && (
        <Area label="Script" hint="no {{ }} here: values come in as arguments ($1, $2) or variables" value={String(fields.script ?? "")} onChange={(v) => set("script", v)} />
      )}
      <Args value={fields.args} set={(v) => set("args", v)} />
      <div className="row">
        <label className="narrow">
          Works in
          <select value={String(fields.root ?? "")} onChange={(e) => set("root", e.target.value || undefined)}>
            <option value="">an empty folder of its own</option>
            {[...new Set([...roots, ...(fields.root ? [String(fields.root)] : [])])].map((r) => (
              <option key={r} value={r}>
                {r}
              </option>
            ))}
          </select>
        </label>
        {fields.root !== undefined && <Text label="Folder inside it" value={String(fields.folder ?? "")} onChange={(v) => set("folder", v || undefined)} placeholder="inbox" />}
      </div>
      <details>
        <summary>Variables</summary>
        <Pairs value={(fields.env ?? {}) as Record<string, string>} onChange={(v) => set("env", Object.keys(v).length ? v : undefined)} keyLabel="Variable" valueLabel="Text" />
        <Pairs
          value={(fields.secrets ?? {}) as Record<string, string>}
          onChange={(v) => set("secrets", Object.keys(v).length ? v : undefined)}
          keyLabel="Variable"
          valueLabel="A credential's field, as billing-api.token"
        />
      </details>
      <Limits fields={fields} set={set} memory />
    </>
  );
}

export function SshBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const script = fields.script !== undefined;
  return (
    <>
      <div className="row">
        <CredentialPicker kind="ssh" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
        <What fields={fields} setBody={props.setBody} word="command" shells={["sh", "bash"]} />
        {!script && <Text label="Command" value={String(fields.command ?? "")} onChange={(v) => set("command", v)} placeholder="systemctl" />}
        {script && (
          <label className="narrow">
            Shell
            <select value={String(fields.shell ?? "sh")} onChange={(e) => set("shell", e.target.value === "sh" ? undefined : e.target.value)}>
              <option>sh</option>
              <option>bash</option>
            </select>
          </label>
        )}
      </div>
      {script && <Area label="Script" hint="no {{ }} here: values come in as arguments ($1, $2)" value={String(fields.script ?? "")} onChange={(v) => set("script", v)} />}
      <Args value={fields.args} set={(v) => set("args", v)} />
      <p className="tg-note">The credential holds the server&apos;s host key; every argument reaches the server&apos;s shell quoted whole.</p>
      <Limits fields={fields} set={set} memory={false} />
    </>
  );
}
