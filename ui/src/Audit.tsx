// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The audit log: who changed what in this workspace, when and from where - for its admins. Newest first, narrowed
// by words, read further back a page at a time, and saved as a file. Nothing here changes an entry: there is no
// request that could.

import { useEffect, useState } from "react";
import { call } from "./api";

export type AuditEntry = {
  id: string;
  at: number;
  action: string;
  target: { kind: string; id: string | null; name?: string };
  by: { kind: "person" | "token" | "nobody"; email?: string; name?: string; made_by?: string; hint?: string };
  address: string;
  answered: number;
  done: boolean;
  place: number;
};

type AuditPage = { entries: AuditEntry[]; before: number | null; kept_days: number };

const PAGE = 100;

/** Who made a change, in a few words: a person's address, or a token's name and whose it is. */
export function whoOf(entry: AuditEntry): string {
  if (entry.by.kind === "token") return `token "${entry.by.name ?? ""}" of ${entry.by.made_by ?? "someone"}`;
  if (entry.by.kind === "person") return entry.by.email ?? entry.by.name ?? "someone";
  return "nobody signed in";
}

/** What a change was made to: its name when the entry has one, else its id. */
export function whatOf(entry: AuditEntry): string {
  const named = entry.target.name ?? entry.target.id ?? "";
  return named ? `${entry.target.kind} ${named}` : entry.target.kind;
}

/** The entries as a CSV file's text: a field with a comma, a quote or a line break is quoted. */
export function asCsv(entries: AuditEntry[]): string {
  const cell = (v: string | number) => {
    const text = String(v);
    return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
  };
  const rows = entries.map((e) => [new Date(e.at).toISOString(), whoOf(e), e.action, whatOf(e), e.done ? "done" : "refused", e.answered, e.address].map(cell).join(","));
  return ["when,who,what,to,result,answered,address", ...rows].join("\n");
}

export function Audit(props: { installationAdmin: boolean }) {
  const [entries, setEntries] = useState<AuditEntry[] | null>(null);
  const [query, setQuery] = useState("");
  const [scope, setScope] = useState<"workspace" | "installation">("workspace");
  // Where each page starts: the newest, then each "before" the oldest entry of the page before it.
  const [starts, setStarts] = useState<(number | null)[]>([null]);
  const [older, setOlder] = useState<number | null>(null);
  const [kept, setKept] = useState(0);
  const [trouble, setTrouble] = useState("");
  const at = starts.length - 1;
  useEffect(() => setStarts([null]), [query, scope]);
  useEffect(() => {
    let live = true;
    const wait = setTimeout(
      () => {
        const asked = new URLSearchParams({ limit: String(PAGE) });
        if (query.trim()) asked.set("q", query.trim());
        if (scope === "installation") asked.set("scope", "installation");
        const before = starts[at];
        if (before != null) asked.set("before", String(before));
        call<AuditPage>("GET", `/api/audit?${asked}`)
          .then((page) => {
            if (!live) return;
            setEntries(page.entries);
            setKept(page.kept_days);
            // A full page may have more behind it.
            setOlder(page.entries.length === PAGE ? page.before : null);
            setTrouble("");
          })
          .catch((e: Error) => live && setTrouble(e.message));
      },
      query ? 250 : 0,
    );
    return () => {
      live = false;
      clearTimeout(wait);
    };
  }, [query, scope, starts]);
  const save = () => {
    const file = new Blob([asCsv(entries ?? [])], { type: "text/csv" });
    const link = document.createElement("a");
    link.href = URL.createObjectURL(file);
    link.download = `audit-${new Date().toISOString().slice(0, 10)}.csv`;
    link.click();
    URL.revokeObjectURL(link.href);
  };
  return (
    <main className="page list-page audit-page">
      <div className="head-line">
        <h1 className="visually-hidden">Audit log</h1>
        <p className="hint">Every change, who made it and how it was answered. Kept {kept || 400} days; nothing here can be changed or removed.</p>
        {props.installationAdmin && (
          <select aria-label="Whose entries" value={scope} onChange={(e) => setScope(e.target.value as "workspace" | "installation")}>
            <option value="workspace">This workspace</option>
            <option value="installation">Sign-ins</option>
          </select>
        )}
        <input className="search" type="search" placeholder="Search: a name, an address, an action" aria-label="Search the audit log" value={query} onChange={(e) => setQuery(e.target.value)} />
        <button className="quiet" onClick={save} disabled={!entries?.length}>
          Save as CSV
        </button>
        {(at > 0 || older != null) && (
          <nav className="pager" aria-label="Pages">
            {at > 0 && (
              <button className="quiet" onClick={() => setStarts(starts.slice(0, -1))}>
                Newer
              </button>
            )}
            {older != null && (
              <button className="quiet" onClick={() => setStarts([...starts, older])}>
                Older
              </button>
            )}
          </nav>
        )}
      </div>
      {trouble && <p className="error banner">{trouble}</p>}
      {entries && entries.length === 0 && !trouble && <p className="hint empty-note">{query ? "No entry holds those words." : "No change has been made yet."}</p>}
      {entries && entries.length > 0 && (
        <table className="compact runs-table audit-table">
          <thead>
            <tr>
              <th>When</th>
              <th>Who</th>
              <th>What</th>
              <th>To</th>
              <th>Result</th>
              <th>From</th>
            </tr>
          </thead>
          <tbody>
            {entries.map((e) => (
              <tr key={e.id} className="detail">
                <td className="muted">
                  <time dateTime={new Date(e.at).toISOString()}>{new Date(e.at).toLocaleString()}</time>
                </td>
                <td>{whoOf(e)}</td>
                <td>
                  <code>{e.action}</code>
                </td>
                <td>{whatOf(e)}</td>
                <td>
                  <span className={`status ${e.done ? "done" : "failed"}`}>{e.done ? "done" : `refused (${e.answered})`}</span>
                </td>
                <td className="muted">{e.address}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </main>
  );
}
