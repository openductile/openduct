// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Data steps in the builder: a JSON Web Token signed, checked or read (jwt); Markdown written as HTML and back
// (markdown); two lists of records compared (compare); only the items no earlier run passed (only_new); a few values
// saved with the run, to find its runs by (run_data). Each step's
// form, its first settings, and what it says on the canvas.

import { CredentialPicker, Expr, Pairs, Text } from "./Steps";
import { onText, onValue } from "./StepsMore";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** The data steps this file has the forms of. */
export const DATA_KINDS = ["jwt", "markdown", "compare", "only_new", "run_data"];

export function freshData(kind: string, name: string): Record<string, unknown> {
  switch (kind) {
    case "markdown":
      return { name, markdown: { to: "html", text: "{{ value.text }}" } };
    case "compare":
      return { name, compare: { a: "{{ value.before }}", b: "{{ value.after }}", on: "id" } };
    case "only_new":
      return { name, only_new: { items: "{{ value.items }}", key: "{{ item.id }}" } };
    case "run_data":
      return { name, run_data: { order: "{{ value.id }}" } };
    default:
      return { name, jwt: { action: "sign", credential: "", claims: { sub: "{{ value.id }}" }, expires_in: "1h" } };
  }
}

const short = (v: unknown, n: number) => {
  const t = typeof v === "string" ? v : v == null ? "" : JSON.stringify(v);
  return t.length > n ? `${t.slice(0, n - 1)}…` : t;
};

/** What a data step says on the canvas. */
export function dataSummary(kind: string, f: Fields): string {
  switch (kind) {
    case "markdown":
      return `${short(f.text, 26)} as ${f.to === "markdown" ? "Markdown" : "HTML"}`;
    case "compare":
      return `${short(f.a, 16)} and ${short(f.b, 16)} on ${short(onText(f.on), 14)}`;
    case "run_data":
      return `save ${Object.keys(f).join(", ") || "nothing yet"}`;
    case "only_new":
      if (f.clear === true) return `forget ${String(f.history ?? "the history")}`;
      return `${short(f.items, 22)}${f.keep === "higher" ? ", higher" : f.keep === "later" ? ", later" : ""} by ${short(f.key ?? "the whole item", 16)}`;
    default: {
      const alg = String(f.algorithm ?? "HS256");
      if (f.action === "verify") return `check a ${alg} token`;
      if (f.action === "decode") return `read ${short(f.token, 30)}`;
      return `sign a ${alg} token${f.expires_in ? ` for ${String(f.expires_in)}` : ""}`;
    }
  }
}

export const ALGORITHMS = ["HS256", "HS384", "HS512", "RS256", "RS384", "RS512", "PS256", "PS384", "PS512", "ES256", "ES384", "EdDSA"];

/** The settings an action does not read, left out when it changes. */
const ONLY: Record<string, string[]> = {
  sign: ["action", "credential", "algorithm", "claims", "header", "expires_in"],
  verify: ["action", "credential", "algorithm", "token", "issuer", "audience", "leeway"],
  decode: ["action", "token"],
};

function asPairs(v: unknown): Record<string, string> {
  if (!v || typeof v !== "object" || Array.isArray(v)) return {};
  return Object.fromEntries(Object.entries(v as Fields).map(([k, x]) => [k, typeof x === "string" ? x : JSON.stringify(x)]));
}

function JwtBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const action = String(fields.action ?? "sign");
  const choose = (next: string) => {
    const kept = Object.fromEntries(Object.entries(fields).filter(([k]) => ONLY[next]!.includes(k)));
    props.setBody({ ...kept, action: next, ...(next === "decode" ? {} : { credential: fields.credential ?? "" }) });
  };
  const optional = (name: string) => (v: string) => set(name, v === "" ? undefined : v);
  return (
    <>
      <div className="row">
        <label className="narrow">
          Action
          <select value={action} onChange={(e) => choose(e.target.value)}>
            <option value="sign">Sign a token</option>
            <option value="verify">Check a token</option>
            <option value="decode">Read a token, unchecked</option>
          </select>
        </label>
        {action !== "decode" && <CredentialPicker kind="jwt" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />}
        {action !== "decode" && (
          <label className="narrow">
            Algorithm
            <select value={String(fields.algorithm ?? "HS256")} onChange={(e) => set("algorithm", e.target.value === "HS256" ? undefined : e.target.value)}>
              {ALGORITHMS.map((a) => (
                <option key={a}>{a}</option>
              ))}
            </select>
          </label>
        )}
      </div>
      {action === "sign" && (
        <>
          <Pairs value={asPairs(fields.claims)} onChange={(v) => set("claims", v)} keyLabel="Claim" valueLabel="Value" expressions />
          <div className="row">
            <Text label="Lasts" value={String(fields.expires_in ?? "")} onChange={optional("expires_in")} placeholder="1h (sets exp)" />
            <Text label="Key id (kid)" value={String((fields.header as Fields | undefined)?.kid ?? "")} onChange={(v) => set("header", v ? { ...((fields.header as Fields) ?? {}), kid: v } : undefined)} />
          </div>
        </>
      )}
      {action !== "sign" && <Expr label="Token" value={String(fields.token ?? "")} onChange={(v) => set("token", v)} />}
      {action === "verify" && (
        <div className="row">
          <Text label="Issuer (iss)" value={String(fields.issuer ?? "")} onChange={optional("issuer")} placeholder="any" />
          <Text label="Audience (aud)" value={String(fields.audience ?? "")} onChange={optional("audience")} placeholder="any" />
          <Text label="Clocks may differ by" value={String(fields.leeway ?? "")} onChange={optional("leeway")} placeholder="60s" />
        </div>
      )}
      <p className="tg-note">
        {action === "verify"
          ? "A token not to be taken gives valid: false and the reason; the run goes on, so a branch can answer it."
          : action === "decode"
            ? "Reads the header and claims without checking the signature: never trust them for access."
            : "The result holds the token, its header and its claims. A test run signs with a stand-in."}
      </p>
    </>
  );
}

function MarkdownBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const toHtml = fields.to !== "markdown";
  return (
    <>
      <div className="row">
        <label className="narrow">
          Write
          <select
            value={toHtml ? "html" : "markdown"}
            onChange={(e) => {
              const { raw_html: _dropped, ...rest } = fields;
              props.setBody(e.target.value === "html" ? { ...rest, to: "html" } : { ...rest, to: "markdown" });
            }}
          >
            <option value="html">Markdown as HTML</option>
            <option value="markdown">HTML as Markdown</option>
          </select>
        </label>
        {toHtml && (
          <label className="narrow">
            HTML inside it
            <select value={String(fields.raw_html ?? "escape")} onChange={(e) => set("raw_html", e.target.value === "escape" ? undefined : e.target.value)}>
              <option value="escape">shown as text</option>
              <option value="keep">kept (your own Markdown only)</option>
            </select>
          </label>
        )}
      </div>
      <Expr label="Text" value={String(fields.text ?? "")} onChange={(v) => set("text", v)} />
      <p className="tg-note">
        {toHtml
          ? "Tables, strikethrough and task lists too. A link to a script never becomes one."
          : "What a reader sees: headings, lists, links, bold and tables; no scripts, styles or hidden parts."}
      </p>
    </>
  );
}

/** Field names, written apart by commas. */
function namesText(v: unknown): string {
  return Array.isArray(v) ? v.map(String).join(", ") : typeof v === "string" ? v : "";
}

function namesValue(text: string): string[] | undefined {
  const names = text
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  return names.length ? names : undefined;
}

function CompareBody(props: { fields: Fields; set: Put }) {
  const { fields, set } = props;
  return (
    <>
      <Expr label="List A" value={String(fields.a ?? "")} onChange={(v) => set("a", v)} />
      <Expr label="List B" value={String(fields.b ?? "")} onChange={(v) => set("b", v)} />
      <div className="row">
        <Text label="Matched on" value={onText(fields.on)} onChange={(v) => set("on", onValue(v))} placeholder="id, or customer_id = id" />
        <Text label="Compare only" value={namesText(fields.fields)} onChange={(v) => set("fields", namesValue(v))} placeholder="every field" />
        <Text label="Never compare" value={namesText(fields.ignore)} onChange={(v) => set("ignore", namesValue(v))} placeholder="updated_at" />
      </div>
      <label className="check">
        <input type="checkbox" checked={fields.loosely === true} onChange={(e) => set("loosely", e.target.checked || undefined)} />
        Compare as text (1 and &quot;1&quot; alike, blank and missing alike)
      </label>
      <p className="tg-note">The result holds same, different (each with a, b and the fields that differ), only_in_a and only_in_b.</p>
    </>
  );
}

function OnlyNewBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  if (fields.clear === true) {
    return (
      <>
        <Text label="History to forget" value={String(fields.history ?? "")} onChange={(v) => set("history", v || undefined)} placeholder="this step's name" />
        <button type="button" className="quiet" onClick={() => props.setBody({ items: "{{ value.items }}", key: "{{ item.id }}", ...(fields.history ? { history: fields.history } : {}) })}>
          Pass new items instead
        </button>
      </>
    );
  }
  const keep = String(fields.keep ?? "new");
  return (
    <>
      <Expr label="Items" value={String(fields.items ?? "")} onChange={(v) => set("items", v)} />
      <div className="row">
        <Text label="Key" value={String(fields.key ?? "")} onChange={(v) => set("key", v || undefined)} placeholder="{{ item.id }} (the whole item when empty)" wide />
        <label className="narrow">
          Pass
          <select
            value={keep}
            onChange={(e) => {
              const { remember: _r, keep: _k, ...rest } = fields;
              props.setBody(e.target.value === "new" ? { ...rest, ...(fields.remember ? { remember: fields.remember } : {}) } : { ...rest, keep: e.target.value });
            }}
          >
            <option value="new">keys not seen before</option>
            <option value="higher">numbers higher than before</option>
            <option value="later">times later than before</option>
          </select>
        </label>
        {keep === "new" && (
          <Text label="Remember" value={String(fields.remember ?? "")} onChange={(v) => set("remember", v === "" ? undefined : Number(v))} placeholder="1000 keys" />
        )}
        <Text label="History" value={String(fields.history ?? "")} onChange={(v) => set("history", v || undefined)} placeholder="this step's name" />
      </div>
      <p className="tg-note">
        Kept with the workflow, on every node and through restarts. A test run reads it and keeps nothing.{" "}
        <button type="button" className="link" onClick={() => props.setBody({ clear: true, ...(fields.history ? { history: fields.history } : {}) })}>
          Forget the history instead
        </button>
      </p>
    </>
  );
}

/** A run's own data: names and the text each saves, to find the workflow's runs by on the Runs page. */
function RunDataBody(props: { fields: Fields; setBody: (v: unknown) => void }) {
  const names = Object.keys(props.fields);
  return (
    <>
      <Pairs value={asPairs(props.fields)} onChange={(v) => props.setBody(v)} keyLabel="Name" valueLabel="Value, as {{ value.id }}" />
      <p className="tg-note">
        Kept with the run and shown with it - even when the workflow hides its runs&apos; values - so save no personal data here. Find runs by them on the Runs page.
        {names.length > 10 ? " At most 10 names." : ""}
      </p>
    </>
  );
}

export function DataBody(props: { kind: string; fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  switch (props.kind) {
    case "run_data":
      return <RunDataBody fields={props.fields} setBody={props.setBody} />;
    case "only_new":
      return <OnlyNewBody fields={props.fields} set={props.set} setBody={props.setBody} />;
    case "compare":
      return <CompareBody fields={props.fields} set={props.set} />;
    case "markdown":
      return <MarkdownBody fields={props.fields} set={props.set} setBody={props.setBody} />;
    default:
      return <JwtBody fields={props.fields} set={props.set} setBody={props.setBody} />;
  }
}
