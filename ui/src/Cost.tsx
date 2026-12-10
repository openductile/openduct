// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What runs cost: a run's AI tokens and, where the installation has a price for its models, the sum - worked out by
// the studio as the run is read, with the day the prices were set. And the price list itself, which only the
// installation's admin sets: empty until then, because OpenDuct comes with no prices.

import { useEffect, useState } from "react";
import { api, type CostMetrics, type PriceList, type RunCost } from "./api";

const count = (n: number) => n.toLocaleString("en-US");

/** A run's tokens and what they cost. Shown only for a run the studio gave a cost: one that asked a model, while there are prices. */
export function CostLine({ cost }: { cost?: RunCost }) {
  if (!cost) return null;
  return (
    <p className="run-cost">
      <span className="muted">
        {count(cost.tokens_in + cost.tokens_out)} AI tokens ({count(cost.tokens_in)} in, {count(cost.tokens_out)} out)
      </span>
      {cost.says && <span> - {cost.says}</span>}
      {cost.each && (
        <span className="muted">
          {" "}
          - {cost.each.says}
          {cost.each.unit ? ` (${cost.each.unit})` : ""}
        </span>
      )}
    </p>
  );
}

/** A workflow's cost across its measured runs, with each day's. */
export function CostStat({ cost }: { cost?: CostMetrics | null }) {
  if (!cost?.says) return null;
  return (
    <div className="stat cost-stat">
      <strong>{cost.says.replace(/ \(prices set.*$/, "")}</strong>
      <span>
        for {cost.runs} run{cost.runs === 1 ? "" : "s"} that asked a model (prices set {cost.prices_set})
        {cost.each ? `, ${cost.each.says}` : ""}
      </span>
      {cost.by_day.slice(0, 7).map((d) => (
        <span key={d.day} className="muted">
          {d.day}: {count(d.tokens_in + d.tokens_out)} tokens{d.says ? `, ${d.says.replace(/ \(prices set.*$/, "")}` : ""}
        </span>
      ))}
    </div>
  );
}

type Row = { model: string; input: string; output: string; cache_read: string; cache_write: string; set?: string };

/** A price a row may leave empty: not sent, so its tokens are priced as the tokens in. */
const maybe = (text: string) => (text.trim() === "" ? undefined : Number(text));

/** The installation's price list, for its admin: a model, and the price of a million tokens in and out. */
export function PricesSettings() {
  const [currency, setCurrency] = useState("USD");
  const [rows, setRows] = useState<Row[] | null>(null);
  // What was saved last, to tell whether there is anything to save.
  const [saved, setSaved] = useState("");
  const snap = (cur: string, list: Row[]) => JSON.stringify([cur, list.map((r) => [r.model, r.input, r.output, r.cache_read, r.cache_write])]);
  const [note, setNote] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const shown = (list: PriceList) => {
    const got = list.prices.map((p) => ({
        model: p.model,
        input: String(p.input),
        output: String(p.output),
        cache_read: p.cache_read === undefined ? "" : String(p.cache_read),
        cache_write: p.cache_write === undefined ? "" : String(p.cache_write),
        set: p.set,
      }));
    setCurrency(list.currency || "USD");
    setRows(got);
    setSaved(snap(list.currency || "USD", got));
  };
  useEffect(() => {
    api
      .prices()
      .then(shown)
      .catch(() => setRows([]));
  }, []);
  if (!rows) return null;
  const put = (i: number, name: keyof Row, value: string) => setRows(rows.map((r, n) => (n === i ? { ...r, [name]: value, set: undefined } : r)));
  const save = async () => {
    try {
      const prices = rows
        .filter((r) => r.model.trim())
        .map((r) => ({ model: r.model.trim(), input: Number(r.input), output: Number(r.output), cache_read: maybe(r.cache_read), cache_write: maybe(r.cache_write) }));
      shown(await api.setPrices({ currency, prices }));
      setNote({ kind: "ok", text: prices.length ? "Saved. Every run is shown with its cost from now on, earlier runs too." : "Saved. Runs show their tokens only." });
    } catch (e) {
      setNote({ kind: "error", text: e instanceof Error ? e.message : "the prices could not be saved" });
    }
  };
  return (
    <div className="prices">
      <div className="set-row">
        <div className="set-name">
          <span>Currency</span>
          <span className="hint">The prices below are in it</span>
        </div>
        <div className="set-control">
          <input className="code prices-currency" aria-label="Currency" value={currency} maxLength={3} onChange={(e) => setCurrency(e.target.value.toUpperCase())} />
        </div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>Model prices</span>
          {/* One line says what it is; the rest is there for whoever asks. */}
          <span className="hint">
            What a million tokens cost you, as your service bills them. Until set, runs show tokens only.{" "}
            <span
              className="prices-more"
              title="A run's cost is worked out when it is shown and never kept with it, so a price put right here puts every figure right. A model answering under a dated name is priced by the name it begins with. Tokens read from a cache, or written to it, are priced as tokens in unless their own price is given."
            >
              How it is worked out
            </span>
          </span>
        </div>
        <div className="set-control">
          {rows.length === 0 && <span className="set-value">None yet</span>}
          <button type="button" className="quiet" onClick={() => setRows([...rows, { model: "", input: "", output: "", cache_read: "", cache_write: "" }])}>
            Add a model
          </button>
        </div>
      </div>
      {rows.length > 0 && (
        <div className="prices-table">
        <table className="cases-table">
          <thead>
            <tr>
              <th>Model</th>
              <th>A million tokens in</th>
              <th>A million tokens out</th>
              <th>Read from a cache</th>
              <th>Written to a cache</th>
              <th>Since</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {rows.map((r, i) => (
              <tr key={i}>
                <td>
                  <input className="code" aria-label="Model" placeholder="the model's name" value={r.model} onChange={(e) => put(i, "model", e.target.value)} />
                </td>
                <td>
                  <input className="code" aria-label="Price in" inputMode="decimal" value={r.input} onChange={(e) => put(i, "input", e.target.value)} />
                </td>
                <td>
                  <input className="code" aria-label="Price out" inputMode="decimal" value={r.output} onChange={(e) => put(i, "output", e.target.value)} />
                </td>
                <td>
                  <input className="code" aria-label="Price read from a cache" inputMode="decimal" placeholder="as in" value={r.cache_read} onChange={(e) => put(i, "cache_read", e.target.value)} />
                </td>
                <td>
                  <input className="code" aria-label="Price written to a cache" inputMode="decimal" placeholder="as in" value={r.cache_write} onChange={(e) => put(i, "cache_write", e.target.value)} />
                </td>
                <td className="muted">{r.set ?? "when saved"}</td>
                <td>
                  <button type="button" className="quiet danger-quiet" aria-label={`Remove ${r.model || "this price"}`} onClick={() => setRows(rows.filter((_, n) => n !== i))}>
                    Remove
                  </button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        </div>
      )}
      <div className="set-foot">
        <div className="set-foot-do">
          <button type="button" className="primary" onClick={save} disabled={snap(currency, rows) === saved}>
            Save the prices
          </button>
          {note && <span className={note.kind === "ok" ? "ok set-note" : "error set-note"}>{note.text}</span>}
        </div>
      </div>
    </div>
  );
}
