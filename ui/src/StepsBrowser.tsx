// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The browser in the builder: the browser step's form (the page it opens, its actions one after another, its
// limits), what it says on the canvas, and the settings of an agent's browse tool. The form says when the
// installation has no browser set up.

import { useEffect, useState } from "react";
import { call } from "./api";
import { Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;
type Action = Record<string, unknown>;

/** Whether the installation has a browser (`GET /api/browser`). */
export type BrowserSetUp = { set_up: boolean; address: string | null; allow_private_network: boolean };

export function freshBrowser(name: string): Record<string, unknown> {
  return { name, browser: { url: "https://", actions: [{ text: "page" }] } };
}

/** Each action a step takes: its key, what a person calls it, and what a new one holds. */
export const ACTIONS: { kind: string; label: string; start: () => unknown }[] = [
  { kind: "open", label: "Open a page", start: () => "https://" },
  { kind: "click", label: "Click", start: () => "" },
  { kind: "type", label: "Type into a field", start: () => ({ into: "", text: "" }) },
  { kind: "select", label: "Choose an option", start: () => ({ from: "", value: "" }) },
  { kind: "press", label: "Press a key", start: () => "Enter" },
  { kind: "scroll", label: "Scroll", start: () => ({ by: 800 }) },
  { kind: "wait_for", label: "Wait for something on the page", start: () => "" },
  { kind: "wait", label: "Wait a while", start: () => "2s" },
  { kind: "read", label: "Read an element", start: () => ({ name: "value", selector: "" }) },
  { kind: "text", label: "Read the page's text", start: () => "page" },
  { kind: "fields", label: "Read the form's fields", start: () => "fields" },
  { kind: "screenshot", label: "Take a picture", start: () => "picture" },
  { kind: "pdf", label: "Print to PDF", start: () => "pdf" },
  { kind: "download", label: "Fetch a file", start: () => ({ name: "file", link: "" }) },
  { kind: "back", label: "Go back", start: () => true },
];

const KEYS = ["Enter", "Tab", "Escape", "Backspace", "Delete", "Space", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "PageUp", "PageDown", "Home", "End"];

function kindOf(action: Action): string {
  return Object.keys(action)[0] ?? "click";
}

const short = (v: unknown, n: number) => {
  const t = String(v ?? "");
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
};

/** What a browser step says on the canvas. */
export function browserSummary(f: Fields): string {
  const actions = Array.isArray(f.actions) ? (f.actions as Action[]) : [];
  const first = f.url ?? actions.find((a) => "open" in a)?.open ?? "";
  const n = actions.length;
  return `${short(String(first).replace(/^https?:\/\//, ""), 40)}${n ? ` - ${n} action${n === 1 ? "" : "s"}` : ""}`;
}

/** One setting of an action that is a record: a text. */
function Part(props: { label: string; body: Fields; name: string; put: (b: unknown) => void; placeholder?: string }) {
  return (
    <Text
      label={props.label}
      value={String(props.body[props.name] ?? "")}
      placeholder={props.placeholder}
      onChange={(v) => {
        const next = { ...props.body, [props.name]: v };
        if (v === "") delete next[props.name];
        props.put(next);
      }}
    />
  );
}

function ActionRow(props: { action: Action; onChange: (a: Action) => void; onRemove: () => void }) {
  const kind = kindOf(props.action);
  const body = props.action[kind];
  const put = (b: unknown) => props.onChange({ [kind]: b });
  const record = (typeof body === "object" && body !== null ? body : {}) as Fields;
  const plain = typeof body === "string" ? body : "";
  return (
    <div className="row">
      <label className="narrow">
        Action
        <select
          aria-label="Action"
          value={kind}
          onChange={(e) => props.onChange({ [e.target.value]: ACTIONS.find((a) => a.kind === e.target.value)?.start() })}
        >
          {ACTIONS.map((a) => (
            <option key={a.kind} value={a.kind}>
              {a.label}
            </option>
          ))}
        </select>
      </label>
      {kind === "open" && <Text label="Address" value={plain} onChange={put} wide />}
      {kind === "click" &&
        (typeof body === "object" && body !== null && "text" in record ? (
          <Part label="The element that says" body={record} name="text" put={put} placeholder="Sign in" />
        ) : (
          <Text label="Element (a CSS selector)" value={typeof body === "object" ? String(record.selector ?? "") : plain} onChange={put} placeholder="#sign-in" />
        ))}
      {kind === "type" && (
        <>
          <Part label="Into (a CSS selector)" body={record} name="into" put={put} placeholder="#email" />
          {"secret" in record ? (
            <Part label="A credential's field" body={record} name="secret" put={put} placeholder="portal.password" />
          ) : (
            <Part label="Text" body={record} name="text" put={put} />
          )}
          <label className="check">
            <input
              type="checkbox"
              checked={"secret" in record}
              onChange={(e) => put(e.target.checked ? { into: record.into ?? "", secret: "" } : { into: record.into ?? "", text: "" })}
            />
            a stored secret
          </label>
        </>
      )}
      {kind === "select" && (
        <>
          <Part label="The choice (a CSS selector)" body={record} name="from" put={put} placeholder="#year" />
          <Part label="Option" body={record} name="value" put={put} />
        </>
      )}
      {kind === "press" && (
        <label className="narrow">
          Key
          <select value={plain} onChange={(e) => put(e.target.value)}>
            {KEYS.map((k) => (
              <option key={k}>{k}</option>
            ))}
          </select>
        </label>
      )}
      {kind === "scroll" && (
        <label className="narrow">
          Pixels down
          <input type="number" value={Number(record.by ?? 800)} onChange={(e) => put({ by: Number(e.target.value) || 0 })} />
        </label>
      )}
      {kind === "wait_for" && <Text label="Element (a CSS selector)" value={typeof body === "object" ? String(record.selector ?? record.text ?? "") : plain} onChange={put} placeholder=".invoices" />}
      {kind === "wait" && <Text label="How long" value={plain} onChange={put} placeholder="2s" />}
      {kind === "read" && (
        <>
          <Part label="Kept as" body={record} name="name" put={put} placeholder="total" />
          <Part label="Element (a CSS selector)" body={record} name="selector" put={put} placeholder=".total" />
          <Part label="Attribute" body={record} name="attribute" put={put} placeholder="its text" />
          <label className="check">
            <input type="checkbox" checked={record.all === true} onChange={(e) => put({ ...record, all: e.target.checked || undefined })} />
            every match
          </label>
        </>
      )}
      {["text", "fields", "pdf"].includes(kind) && <Text label="Kept as" value={plain} onChange={put} />}
      {kind === "screenshot" && <Text label="Kept as" value={typeof body === "object" ? String(record.name ?? "") : plain} onChange={put} />}
      {kind === "download" && (
        <>
          <Part label="Kept as" body={record} name="name" put={put} placeholder="invoice" />
          <Part label="The link (a CSS selector)" body={record} name="link" put={put} placeholder="a.download" />
        </>
      )}
      <button type="button" className="icon-button remove" title="Remove the action" aria-label="Remove the action" onClick={props.onRemove}>
        ✕
      </button>
    </div>
  );
}

/** Says so when the installation has no browser set up. */
function NoBrowser() {
  const [setUp, setSetUp] = useState<BrowserSetUp | null>(null);
  useEffect(() => {
    call<BrowserSetUp>("GET", "/api/browser")
      .then(setSetUp)
      .catch(() => undefined);
  }, []);
  if (!setUp || setUp.set_up) return null;
  return (
    <p className="tg-note">
      No browser is set up on this installation: its admin runs a Chrome or Chromium and starts OpenDuct with --browser ws://host:9222. The step can be written
      and tested (a test run opens nothing), and runs once there is one.
    </p>
  );
}

export function BrowserBody(props: { fields: Fields; set: Put }) {
  const { fields, set } = props;
  const actions = (Array.isArray(fields.actions) ? fields.actions : []) as Action[];
  const setActions = (next: Action[]) => set("actions", next.length ? next : undefined);
  return (
    <>
      <NoBrowser />
      <Text label="Page to open" value={String(fields.url ?? "")} onChange={(v) => set("url", v || undefined)} placeholder="https://portal.example.com/login" wide />
      {actions.map((action, i) => (
        <ActionRow key={i} action={action} onChange={(a) => setActions(actions.map((x, j) => (j === i ? a : x)))} onRemove={() => setActions(actions.filter((_, j) => j !== i))} />
      ))}
      <button type="button" className="quiet" onClick={() => setActions([...actions, { click: "" }])}>
        Add an action
      </button>
      <details>
        <summary>Limits</summary>
        <div className="row">
          <Text label="Time" value={String(fields.timeout ?? "")} onChange={(v) => set("timeout", v || undefined)} placeholder="60s (at most 10m)" />
          <label className="narrow">
            Pages at most
            <input type="number" min={1} max={100} value={Number(fields.max_pages ?? 20)} onChange={(e) => set("max_pages", Number(e.target.value) || undefined)} />
          </label>
        </div>
      </details>
      <p className="tg-note">Each run gets a browser profile of its own, thrown away after it. Results: steps.&lt;name&gt;.read.&lt;kept as&gt; and steps.&lt;name&gt;.files.&lt;kept as&gt;.</p>
    </>
  );
}

/** The settings of an agent's browse tool. */
export function BrowseToolBody(props: { fields: Fields; setField: Put }) {
  const { fields, setField } = props;
  const hosts = Array.isArray(fields.hosts) ? (fields.hosts as unknown[]).map(String).join(", ") : "";
  return (
    <>
      <NoBrowser />
      <Text label="Starts on" value={String(fields.start ?? "")} onChange={(v) => setField("start", v || undefined)} placeholder="https://portal.example.com" wide />
      <div className="row">
        <Text
          label="Only these hosts"
          value={hosts}
          placeholder="any (portal.example.com, ...)"
          onChange={(v) => {
            const list = v
              .split(",")
              .map((h) => h.trim())
              .filter(Boolean);
            setField("hosts", list.length ? list : undefined);
          }}
        />
        <label className="narrow">
          A person approves
          <select value={String(fields.approve ?? "none")} onChange={(e) => setField("approve", e.target.value === "none" ? undefined : e.target.value)}>
            <option value="none">nothing</option>
            <option value="submit">before a form is sent</option>
            <option value="all">every action</option>
          </select>
        </label>
        <label className="narrow">
          Actions at most
          <input type="number" min={1} max={200} value={Number(fields.max_actions ?? 30)} onChange={(e) => setField("max_actions", Number(e.target.value) || undefined)} />
        </label>
      </div>
      <p className="hint">The model reads the page as text with numbered elements and acts by number. One browser session, with a profile of its own, lasts the step.</p>
    </>
  );
}
