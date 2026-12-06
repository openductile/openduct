// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Guards: a text checked before it goes on - personal data and secret keys masked; words, links, topics and a JSON
// shape refusing it. The guard step's form, and the same settings on an agent (its input and its answer).

import type { Step } from "./api";
import { Area, CredentialPicker, Text } from "./Steps";

type Fields = Record<string, unknown>;

export const GUARD_KIND = { kind: "guard", label: "Guard a text", hint: "Mask personal data; refuse words, links, topics" };

const PERSONAL = ["email", "phone", "card", "iban", "ip", "national_id"];

/** A new guard step: personal data masked. */
export function freshGuard(name: string): Step {
  return { name, guard: { text: "{{ value.message }}", mask: "personal" } };
}

const list = (v: unknown) => (Array.isArray(v) ? v.map(String).join(", ") : "");
const items = (text: string) =>
  text
    .split(",")
    .map((t) => t.trim())
    .filter(Boolean);

/** A line about a guard on the canvas. */
export function guardSummary(f: Fields): string {
  const refuse = (f.refuse ?? {}) as Fields;
  const said: string[] = [];
  if (f.mask === "all") said.push("mask personal data and keys");
  else if (f.mask) said.push(f.mask === "personal" ? "mask personal data" : `mask ${list(f.mask) || String(f.mask)}`);
  const checks = Object.keys(refuse);
  if (checks.length) said.push(`refuse on ${checks.join(", ")}`);
  return said.join("; ") || "check a text";
}

/** What a guard masks and what refuses a text: the settings a guard step and an agent's guard share. */
export function GuardFields({ fields, put, agent }: { fields: Fields; put: (next: Fields) => void; agent?: boolean }) {
  const refuse = (fields.refuse ?? {}) as Fields;
  const setRefuse = (name: string, value: unknown) => {
    const next: Fields = { ...refuse, [name]: value };
    if (value === undefined) delete next[name];
    const out: Fields = { ...fields, refuse: next };
    if (!Object.keys(next).length) delete out.refuse;
    put(out);
  };
  const set = (name: string, value: unknown) => {
    const out: Fields = { ...fields, [name]: value };
    if (value === undefined) delete out[name];
    put(out);
  };
  const found = Array.isArray(refuse.found) ? refuse.found.map(String) : [];
  const toggleFound = (kinds: string[], on: boolean) => {
    const next = on ? [...new Set([...found, ...kinds])] : found.filter((k) => !kinds.includes(k));
    setRefuse("found", next.length ? next : undefined);
  };
  const links = refuse.links;
  const linksMode = links === true ? "any" : links && typeof links === "object" ? "others" : "";
  const topics = Array.isArray(refuse.topics) ? refuse.topics : [];
  return (
    <>
      <div className="row">
        <label className="narrow">
          Mask
          <select aria-label="Mask" value={typeof fields.mask === "string" ? fields.mask : fields.mask ? "list" : ""} onChange={(e) => set("mask", e.target.value || undefined)}>
            <option value="">nothing</option>
            <option value="personal">personal data</option>
            <option value="all">personal data and secret keys</option>
            {Array.isArray(fields.mask) && <option value="list">{list(fields.mask)}</option>}
          </select>
        </label>
        <label className="check">
          <input type="checkbox" checked={found.includes("secret")} onChange={(e) => toggleFound(["secret"], e.target.checked)} />
          Refuse a secret key
        </label>
        <label className="check">
          <input type="checkbox" checked={PERSONAL.every((k) => found.includes(k))} onChange={(e) => toggleFound(PERSONAL, e.target.checked)} />
          Refuse personal data
        </label>
      </div>
      <Text label="Refuse these words" value={list(refuse.words)} onChange={(v) => setRefuse("words", items(v).length ? items(v) : undefined)} placeholder="wire transfer, gift cards" wide />
      <div className="row">
        <label className="narrow">
          Links
          <select aria-label="Links" value={linksMode} onChange={(e) => setRefuse("links", e.target.value === "any" ? true : e.target.value === "others" ? { allow: [] } : undefined)}>
            <option value="">not checked</option>
            <option value="any">any link refuses</option>
            <option value="others">only these hosts</option>
          </select>
        </label>
        {linksMode === "others" && (
          <Text label="Hosts allowed" value={list((links as Fields).allow)} onChange={(v) => setRefuse("links", { allow: items(v) })} placeholder="shop.example" wide />
        )}
      </div>
      <Text label="Refuse these topics (a model judges)" value={list(topics)} onChange={(v) => setRefuse("topics", items(v).length ? items(v) : undefined)} placeholder="politics, medical advice" wide />
      {topics.length > 0 && (
        <CredentialPicker kind="ai" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v || undefined)} optional={agent} />
      )}
      <label className="check">
        <input type="checkbox" checked={refuse.json !== undefined} onChange={(e) => setRefuse("json", e.target.checked ? true : undefined)} />
        It must be JSON
      </label>
      <p className="hint">
        Topics are judged on the masked text, so no personal data the guard masks reaches the model.
        {agent ? " The input is checked before the model reads it, the answer before it is given." : " Gives text (masked), passed, refused and found."}
      </p>
    </>
  );
}

export function GuardBody({ fields, setBody }: { fields: Fields; setBody: (v: unknown) => void }) {
  return (
    <>
      <Area label="Text" hint="the text to check, with formulas in {{ }}" value={String(fields.text ?? "")} onChange={(v) => setBody({ ...fields, text: v })} />
      <GuardFields fields={fields} put={setBody} />
      <label className="check">
        <input type="checkbox" checked={fields.stop === true} onChange={(e) => setBody({ ...fields, stop: e.target.checked || undefined })} />
        A refused text fails the step
      </label>
    </>
  );
}
