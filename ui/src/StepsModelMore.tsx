// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What Ask AI, the AI steps and an agent share beyond their model: the run's files given to the model (pictures,
// audio, documents), and the models asked in turn when the first is busy, down or refuses.

import { CredentialPicker, Expr } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** The run's files the model is given: a formula naming a file, or a list of them. */
export function ModelFiles({ fields, set }: { fields: Fields; set: Put }) {
  const value = fields.files;
  const text = Array.isArray(value) ? `[${(value as unknown[]).map(String).join(", ")}]` : String(value ?? "");
  return (
    <>
      <Expr label="Files for the model (optional)" value={text} onChange={(v) => set("files", v.trim() ? v : undefined)} />
      <p className="hint">
        Pictures, audio, PDFs or documents of this run, as {"{{ value.photo }}"} or a list. Each goes to the model in the form its service takes;
        one it does not take stops the step before anything is sent, saying why.
      </p>
    </>
  );
}

export type FallbackRow = { credential: string; model?: string };

/** The fallback models as rows, whatever form the file has them in. */
export function fallbackRows(value: unknown): FallbackRow[] {
  const list = Array.isArray(value) ? value : value == null || value === "" ? [] : [value];
  return list.map((f) => (typeof f === "string" ? { credential: f } : { credential: String((f as FallbackRow).credential ?? ""), model: (f as FallbackRow).model }));
}

/** Up to three other models, asked in turn when the one before is busy, down, unreachable or refuses. */
export function ModelFallback({ fields, set }: { fields: Fields; set: Put }) {
  const rows = fallbackRows(fields.fallback);
  const write = (next: FallbackRow[]) => set("fallback", next.length ? next.map((r) => (r.model ? r : { credential: r.credential })) : undefined);
  return (
    <details className="more" open={rows.length > 0}>
      <summary>Fallback models</summary>
      <p className="hint">Asked in order when the model before is busy, down, cannot be reached or refuses to answer - not for an answer you find wrong.</p>
      <div className="rows">
        {rows.map((r, i) => (
          <div className="case-row" key={i}>
            <span className="case-n">{i + 1}</span>
            <CredentialPicker kind="ai" value={r.credential} onChange={(v) => write(rows.map((x, j) => (j === i ? { ...x, credential: v } : x)))} />
            <input
              aria-label="Fallback model"
              placeholder="its model (optional: the credential's)"
              value={r.model ?? ""}
              onChange={(e) => write(rows.map((x, j) => (j === i ? { ...x, model: e.target.value || undefined } : x)))}
            />
            <button className="icon-button remove" title="Remove the fallback" aria-label="Remove the fallback" onClick={() => write(rows.filter((_, j) => j !== i))}>
              ✕
            </button>
          </div>
        ))}
      </div>
      {rows.length < 3 && (
        <button className="quiet add-row" onClick={() => write([...rows, { credential: "" }])}>
          + Fallback model
        </button>
      )}
    </details>
  );
}
