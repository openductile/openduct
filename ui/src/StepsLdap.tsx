// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The LDAP step's form: a directory's entries searched, added, changed or deleted. Each writes only the settings its
// action takes, as the engine reads them.

import type { Step } from "./api";
import { CredentialPicker, Text } from "./Steps";
import { JsonField } from "./StepsMongo";
import { keepFor } from "./StepsStorage";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

export const LDAP_KIND = "ldap";

const ACTIONS: [string, string][] = [
  ["search", "Search the directory"],
  ["add", "Add an entry"],
  ["change", "Change an entry"],
  ["delete", "Delete an entry"],
];

const OWN: Record<string, string[]> = {
  search: ["base", "scope", "filter", "attributes", "limit"],
  add: ["dn", "attributes"],
  change: ["dn", "replace", "add", "remove"],
  delete: ["dn"],
};

const STARTS: Record<string, Fields> = {
  search: { base: "ou=people,dc=example,dc=com", filter: "(mail={{ value.email }})" },
  add: { dn: "uid={{ value.uid }},ou=people,dc=example,dc=com", attributes: { objectClass: ["inetOrgPerson"], uid: "{{ value.uid }}", cn: "{{ value.name }}", sn: "{{ value.surname }}" } },
  change: { dn: "uid={{ value.uid }},ou=people,dc=example,dc=com", replace: { title: "{{ value.title }}" } },
  delete: { dn: "uid={{ value.uid }},ou=people,dc=example,dc=com" },
};

/** A new step: find someone by their email. */
export function freshLdap(name: string): Step {
  return { name, ldap: { credential: "", action: "search", ...STARTS.search } };
}

const SCOPES: [string, string][] = [
  ["sub", "Everything under it"],
  ["one", "Just under it"],
  ["base", "That entry alone"],
];

export function LdapBody(props: { fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  const action = String(fields.action ?? "search");
  const choose = (next: string) => {
    const kept = keepFor(next, fields, OWN, ["action", "credential"]);
    // A search's attributes are names; an add's are values: never carried from one to the other.
    delete kept.attributes;
    for (const [k, v] of Object.entries(STARTS[next] ?? {})) if (kept[k] === undefined) kept[k] = v;
    props.setBody(kept);
  };
  const names = Array.isArray(fields.attributes) ? (fields.attributes as unknown[]).map(String).join(", ") : "";
  return (
    <>
      <CredentialPicker kind={LDAP_KIND} value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
      <label>
        What it does
        <select value={action} onChange={(e) => choose(e.target.value)}>
          {ACTIONS.map(([a, label]) => (
            <option key={a} value={a}>
              {label}
            </option>
          ))}
        </select>
      </label>
      {action === "search" ? (
        <>
          <div className="row">
            <Text label="Search under" value={String(fields.base ?? "")} placeholder="ou=people,dc=example,dc=com" onChange={(v) => set("base", v.trim())} wide />
            <label>
              Where
              <select value={String(fields.scope ?? "sub")} onChange={(e) => set("scope", e.target.value === "sub" ? undefined : e.target.value)}>
                {SCOPES.map(([s, label]) => (
                  <option key={s} value={s}>
                    {label}
                  </option>
                ))}
              </select>
            </label>
          </div>
          <Text label="Filter" value={String(fields.filter ?? "")} placeholder="(&(objectClass=person)(mail={{ value.email }}))" onChange={(v) => set("filter", v.trim() || undefined)} wide />
          <p className="hint">Values in {"{{ }}"} are escaped: a value is matched as the text it is, never read as part of the filter.</p>
          <div className="row">
            <Text
              label="Attributes given"
              value={names}
              placeholder="cn, mail, memberOf (all when empty)"
              onChange={(v) => {
                const list = v.split(",").map((s) => s.trim()).filter(Boolean);
                set("attributes", list.length ? list : undefined);
              }}
            />
            <Text label="Most entries" value={fields.limit === undefined ? "" : String(fields.limit)} placeholder="100" onChange={(v) => set("limit", v.trim() && Number.isFinite(Number(v)) ? Number(v) : undefined)} />
          </div>
        </>
      ) : (
        <Text label="Entry (its DN)" value={String(fields.dn ?? "")} placeholder="uid={{ value.uid }},ou=people,dc=example,dc=com" onChange={(v) => set("dn", v.trim())} wide />
      )}
      {action === "add" && <JsonField key="attributes" label="Attributes" hint="each name and its value, or a list of values; its objectClass among them" value={fields.attributes} onChange={(v) => set("attributes", v)} />}
      {action === "change" && (
        <>
          <JsonField key="replace" label="Replace" hint={'the values an attribute has now: {"title": "{{ value.title }}"}'} value={fields.replace} onChange={(v) => set("replace", v)} />
          <JsonField key="add" label="Add values" hint={'kept beside the ones it has: {"memberOf": "cn=staff,dc=example,dc=com"}'} value={fields.add} onChange={(v) => set("add", v)} />
          <JsonField key="remove" label="Remove values" hint={'those listed, or all with []: {"telephoneNumber": []}'} value={fields.remove} onChange={(v) => set("remove", v)} />
        </>
      )}
    </>
  );
}
