// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// E-mail, on the workspace's settings page: the suppression list - addresses no e-mail step sends to, put there by a
// provider's bounces, complaints and unsubscribes or by hand - taken off or added to; and a sending domain checked:
// its SPF, DKIM and DMARC, each said in plain words with what to do about it.

import { useEffect, useState } from "react";
import { call } from "./api";

export type Listed = {
  digest: string;
  /** The address: only where the installation keeps values. */
  address?: string | null;
  reason: string;
  source: string;
  at: string;
  soft_bounces?: number;
};
export type Suppressions = { listed: Listed[]; total: number; soft_bounces_counted: number; addresses_kept: boolean; change: boolean };
export type DomainCheck = { domain: string; ok: boolean; checks: { name: string; ok: boolean; said: string; records: string[] }[] };

export const emailApi = {
  suppressions: () => call<Suppressions>("GET", "/api/suppressions"),
  suppress: (address: string, reason: string) => call<Listed>("POST", "/api/suppressions", { address, reason }),
  unsuppress: (digest: string) => call<{ removed: boolean }>("DELETE", `/api/suppressions/${encodeURIComponent(digest)}`),
  domain: (name: string, selector: string) =>
    call<DomainCheck>("GET", `/api/email/domain?name=${encodeURIComponent(name)}${selector ? `&selector=${encodeURIComponent(selector)}` : ""}`),
};

/** Why an address is on the list, in plain words. */
export const REASONS: Record<string, string> = {
  hard_bounce: "It bounced",
  complaint: "They complained",
  unsubscribe: "They unsubscribed",
  soft_bounces: "It bounced again and again",
  manual: "Added by hand",
};

export function EmailSettings(props: { workspace: string }) {
  const [list, setList] = useState<Suppressions | null>(null);
  const [note, setNote] = useState("");
  const [address, setAddress] = useState("");
  const [reason, setReason] = useState("manual");
  const load = () =>
    emailApi
      .suppressions()
      .then(setList)
      .catch((e: Error) => setNote(e.message));
  useEffect(() => {
    setList(null);
    void load();
  }, [props.workspace]);
  const add = async () => {
    try {
      await emailApi.suppress(address.trim(), reason);
      setAddress("");
      setNote("");
      await load();
    } catch (e) {
      setNote((e as Error).message);
    }
  };
  const remove = async (digest: string) => {
    try {
      await emailApi.unsuppress(digest);
      await load();
    } catch (e) {
      setNote((e as Error).message);
    }
  };
  return (
    <>
      <section aria-label="Suppression list">
        <p className="hint">
          No e-mail step sends to these addresses: a provider's bounces, complaints and unsubscribes put them here (a suppression step keeps up
          with its delivery events), and so can you. Take one off only once its reason is gone.
        </p>
        {note && <p className="error">{note}</p>}
        {!list ? (
          <p className="hint set-loading">…</p>
        ) : (
          <>
            {list.listed.length === 0 ? (
              <p className="hint">No address is on the list.</p>
            ) : (
              <table className="compact">
                <tbody>
                  {list.listed.map((l) => (
                    <tr key={l.digest}>
                      <td>{l.address ?? <span className="hint" title="This installation keeps no values: the address is kept as a digest">{l.digest.slice(0, 12)}…</span>}</td>
                      <td>{REASONS[l.reason] ?? l.reason}</td>
                      <td className="hint">{l.source}</td>
                      <td className="hint">{l.at.slice(0, 10)}</td>
                      <td>{list.change && <button className="link" onClick={() => void remove(l.digest)}>Take off</button>}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
            {list.soft_bounces_counted > 0 && <p className="hint">{list.soft_bounces_counted} more bounced for a moment, and are counted.</p>}
            {list.change && (
              <div className="row">
                <input aria-label="Address to stop sending to" placeholder="someone@example.com" value={address} onChange={(e) => setAddress(e.target.value)} />
                <select aria-label="Why" value={reason} onChange={(e) => setReason(e.target.value)}>
                  {["manual", "hard_bounce", "complaint", "unsubscribe"].map((r) => (
                    <option key={r} value={r}>
                      {REASONS[r]}
                    </option>
                  ))}
                </select>
                <button disabled={!address.includes("@")} onClick={() => void add()}>
                  Add
                </button>
              </div>
            )}
          </>
        )}
      </section>
      <DomainCheckPanel />
    </>
  );
}

/** A sending domain looked up: its SPF, DKIM and DMARC, each in plain words. */
export function DomainCheckPanel() {
  const [name, setName] = useState("");
  const [selector, setSelector] = useState("");
  const [said, setSaid] = useState<DomainCheck | null>(null);
  const [trouble, setTrouble] = useState("");
  const [asking, setAsking] = useState(false);
  const check = async () => {
    setAsking(true);
    setTrouble("");
    try {
      setSaid(await emailApi.domain(name.trim(), selector.trim()));
    } catch (e) {
      setSaid(null);
      setTrouble((e as Error).message);
    } finally {
      setAsking(false);
    }
  };
  return (
    <section aria-label="Sending domain">
      <p className="hint">Whether mail from your domain can arrive: who may send for it, its signature, and what receivers do with mail that fails both.</p>
      <div className="row">
        <input aria-label="Domain" placeholder="mail.example.com" value={name} onChange={(e) => setName(e.target.value)} />
        <input aria-label="DKIM selector (optional)" placeholder="DKIM selector (optional)" value={selector} onChange={(e) => setSelector(e.target.value)} />
        <button disabled={asking || !name.includes(".")} onClick={() => void check()}>
          {asking ? "Checking…" : "Check"}
        </button>
      </div>
      {trouble && <p className="error">{trouble}</p>}
      {said && (
        <ul className="checks">
          {said.checks.map((c) => (
            <li key={c.name} className={c.ok ? "ok" : "warn"}>
              <strong>{c.name}</strong> {c.ok ? "✓" : "!"} {c.said}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
