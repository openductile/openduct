// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What an API token reaches: everything its role allows, or only some parts of the public API, each read or read
// and changed. The parts and their words are the studio's (GET /api/openapi.json describes them).

import "./apiAccess.css";

const PARTS: { area: string; label: string; changes: boolean; reads?: false }[] = [
  { area: "workflows", label: "Workflows", changes: true },
  { area: "runs", label: "Runs", changes: true },
  { area: "credentials", label: "Credentials (names only)", changes: false },
  { area: "variables", label: "Variables", changes: true },
  { area: "folders", label: "Folders and tags", changes: true },
  { area: "embedding", label: "Signing members in to frames", changes: true, reads: false },
];

type Level = "" | "read" | "change";

function levelOf(scopes: string[], area: string): Level {
  if (scopes.includes(area)) return "change";
  return scopes.includes(`${area}:read`) ? "read" : "";
}

/** The scopes in words, for the list of tokens. */
export function scopesInWords(scopes: string[]): string {
  return scopes.map((s) => (s.endsWith(":read") ? `${s.slice(0, -5)} (read)` : s)).join(", ");
}

/** Chooses a token's scopes: `null` for everything its role allows. */
export function TokenScopes(props: { value: string[] | null; onChange: (scopes: string[] | null) => void }) {
  const some = props.value !== null;
  const scopes = props.value ?? [];
  const set = (area: string, level: Level) => {
    const rest = scopes.filter((s) => s !== area && s !== `${area}:read`);
    props.onChange(level === "" ? rest : [...rest, level === "read" ? `${area}:read` : area]);
  };
  return (
    <div className="token-scopes">
      <select aria-label="What it reaches" value={some ? "some" : "all"} onChange={(e) => props.onChange(e.target.value === "some" ? ["workflows:read"] : null)}>
        <option value="all">Everything its role allows</option>
        <option value="some">Only some parts of the API</option>
      </select>
      {some && (
        <span className="scope-parts" role="group" aria-label="Parts of the API">
          {PARTS.map((p) => (
            <label key={p.area}>
              {p.label}
              <select aria-label={p.label} value={levelOf(scopes, p.area)} onChange={(e) => set(p.area, e.target.value as Level)}>
                <option value="">No</option>
                {p.reads !== false && <option value="read">Read</option>}
                {p.changes && <option value="change">{p.reads === false ? "Yes" : "Read and change"}</option>}
              </select>
            </label>
          ))}
        </span>
      )}
    </div>
  );
}
