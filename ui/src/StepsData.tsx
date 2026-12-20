// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Data steps in the builder: a JSON Web Token signed, checked or read (jwt); Markdown written as HTML and back
// (markdown); two lists of records compared, or one with itself last time (compare); only the items no earlier run
// passed (only_new); a few values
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
      if (f.against === "last_time") return `${short(f.a, 22)} since last time, by ${short(onText(f.on), 14)}`;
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
          <Pairs value={asPairs(fields.claims)} onChange={(v) => set("claims", v)} keyLabel="Claim" valueLabel="Value" marked />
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

const RULE_KINDS: [string, string][] = [
  ["text", "text"],
  ["number", "a number"],
  ["set", "a list, any order"],
  ["list", "a list, in order"],
  ["url", "an address"],
  ["colour", "a colour"],
  ["json", "JSON, part by part"],
];

type RuleValue = string | { as?: string; within?: string | number; case?: boolean };

/** Each field (or path) with how it is compared: its kind, how far apart for a number or a colour, capitals for text. */
function RulesEditor(props: { value: unknown; onChange: (v: Record<string, RuleValue> | undefined) => void }) {
  const given = (props.value && typeof props.value === "object" ? props.value : {}) as Record<string, RuleValue>;
  const rows = Object.entries(given).map(([field, r]) => {
    const rule = typeof r === "string" ? { as: r } : r;
    return { field, as: String(rule.as ?? "text"), within: rule.within == null ? "" : String(rule.within), nocase: rule.case === false };
  });
  type Row = (typeof rows)[number];
  const write = (next: Row[]) => {
    const out: Record<string, RuleValue> = {};
    for (const row of next) {
      const tolerant = (row.as === "number" || row.as === "colour") && row.within.trim() !== "";
      const nocase = row.as === "text" && row.nocase;
      out[row.field] = tolerant || nocase ? { as: row.as, ...(tolerant ? { within: row.within.trim() } : {}), ...(nocase ? { case: false } : {}) } : row.as;
    }
    props.onChange(next.length ? out : undefined);
  };
  const change = (i: number, part: Partial<Row>) => write(rows.map((row, j) => (j === i ? { ...row, ...part } : row)));
  return (
    <div className="rules">
      {rows.map((row, i) => (
        <div className="row" key={i}>
          <Text label={`Field ${i + 1}`} value={row.field} onChange={(v) => change(i, { field: v })} placeholder="price, or address.city" />
          <label className="narrow">
            Compared as
            <select value={row.as} onChange={(e) => change(i, { as: e.target.value, within: "", nocase: false })}>
              {RULE_KINDS.map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          </label>
          {(row.as === "number" || row.as === "colour") && (
            <Text label={`Alike within ${i + 1}`} value={row.within} onChange={(v) => change(i, { within: v })} placeholder={row.as === "number" ? "0.5 or 1%" : "3 (2 is hard to see)"} />
          )}
          {row.as === "text" && (
            <label className="check">
              <input type="checkbox" checked={row.nocase} onChange={(e) => change(i, { nocase: e.target.checked })} />
              Capitals don&apos;t count
            </label>
          )}
          <button type="button" className="quiet" aria-label={`Remove rule ${i + 1}`} onClick={() => write(rows.filter((_, j) => j !== i))}>
            Remove
          </button>
        </div>
      ))}
      <button type="button" className="quiet" onClick={() => write([...rows, { field: `field_${rows.length + 1}`, as: "set", within: "", nocase: false }])}>
        Add a rule
      </button>
    </div>
  );
}

const LAST_TIME_ONLY = ["against", "keep", "gone_after", "failed", "report_first"];

function CompareBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const lastTime = fields.against === "last_time";
  const keep = (fields.keep && typeof fields.keep === "object" ? fields.keep : {}) as { in?: string; table?: string; history?: number };
  const putKeep = (next: { in?: string; table?: string; history?: number }) => {
    const cleaned = Object.fromEntries(Object.entries(next).filter(([, v]) => v !== undefined && v !== ""));
    set("keep", Object.keys(cleaned).length ? cleaned : undefined);
  };
  const choose = (last: boolean) => {
    const rest = Object.fromEntries(Object.entries(fields).filter(([k]) => k !== "b" && !LAST_TIME_ONLY.includes(k)));
    props.setBody(last ? { ...rest, against: "last_time" } : { ...rest, b: "{{ value.after }}" });
  };
  return (
    <>
      <label className="narrow">
        Compare with
        <select value={lastTime ? "last_time" : "list"} onChange={(e) => choose(e.target.value === "last_time")}>
          <option value="list">another list</option>
          <option value="last_time">the list last time</option>
        </select>
      </label>
      <Expr label={lastTime ? "List" : "List A"} value={String(fields.a ?? "")} onChange={(v) => set("a", v)} />
      {!lastTime && <Expr label="List B" value={String(fields.b ?? "")} onChange={(v) => set("b", v)} />}
      <div className="row">
        <Text label={lastTime ? "Told apart by" : "Matched on"} value={onText(fields.on)} onChange={(v) => set("on", onValue(v))} placeholder={lastTime ? "site, or site, page" : "id, or customer_id = id"} />
        <Text label="Compare only" value={namesText(fields.fields)} onChange={(v) => set("fields", namesValue(v))} placeholder="every field" />
        <Text label="Never compare" value={namesText(fields.ignore)} onChange={(v) => set("ignore", namesValue(v))} placeholder="updated_at" />
      </div>
      <label className="check">
        <input type="checkbox" checked={fields.loosely === true} onChange={(e) => set("loosely", e.target.checked || undefined)} />
        Compare as text (1 and &quot;1&quot; alike, blank and missing alike)
      </label>
      <RulesEditor value={fields.rules} onChange={(v) => set("rules", v)} />
      {lastTime && (
        <>
          <Expr label="Not read when" value={String(fields.failed ?? "")} onChange={(v) => set("failed", v || undefined)} />
          <div className="row">
            <label className="narrow">
              Keep the list
              <select value={keep.table !== undefined ? "table" : "state"} onChange={(e) => putKeep(e.target.value === "table" ? { table: "snapshots", history: keep.history } : { history: keep.history })}>
                <option value="state">with the workflow</option>
                <option value="table">in a data table</option>
              </select>
            </label>
            {keep.table !== undefined && <Text label="Table" value={String(keep.table)} onChange={(v) => putKeep({ ...keep, table: v })} placeholder="with columns key and snapshot" />}
            <Text label="Versions kept" value={keep.history == null ? "" : String(keep.history)} onChange={(v) => putKeep({ ...keep, history: v === "" ? undefined : Number(v) })} placeholder="10" />
            <Text label="Gone after" value={fields.gone_after == null ? "" : String(fields.gone_after)} onChange={(v) => set("gone_after", v === "" ? undefined : Number(v))} placeholder="1 run missing" />
          </div>
          <label className="check">
            <input type="checkbox" checked={fields.report_first === true} onChange={(e) => set("report_first", e.target.checked || undefined)} />
            Tell the first run&apos;s items as new
          </label>
          <p className="tg-note">The first run keeps the list quietly. Then the result holds new, changed (each field before and after), unchanged, missing, gone, failed, counts and a summary in words.</p>
        </>
      )}
      {!lastTime && <p className="tg-note">The result holds same, different (each with a, b and the fields that differ), only_in_a and only_in_b.</p>}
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
              // Higher numbers and later times remember only the highest key: no remember or forget_after for the engine to refuse.
              const { remember: _r, forget_after: _f, keep: _k, ...rest } = fields;
              props.setBody(
                e.target.value === "new"
                  ? { ...rest, ...(fields.remember ? { remember: fields.remember } : {}), ...(fields.forget_after ? { forget_after: fields.forget_after } : {}) }
                  : { ...rest, keep: e.target.value },
              );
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
        {keep === "new" && (
          <Text label="Forget after" value={String(fields.forget_after ?? "")} onChange={(v) => set("forget_after", v || undefined)} placeholder="never (as 30d)" />
        )}
        <Text label="History" value={String(fields.history ?? "")} onChange={(v) => set("history", v || undefined)} placeholder="this step's name" />
      </div>
      <p className="tg-note">
        Kept with the workflow, on every node and through restarts. A test run reads it and keeps nothing.
        {keep === "new" && " With Forget after, an item passes again once no run has seen it for that long; one still in each list is not passed again."}{" "}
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
      return <CompareBody fields={props.fields} set={props.set} setBody={props.setBody} />;
    case "markdown":
      return <MarkdownBody fields={props.fields} set={props.set} setBody={props.setBody} />;
    default:
      return <JwtBody fields={props.fields} set={props.set} setBody={props.setBody} />;
  }
}
