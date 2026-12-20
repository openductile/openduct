// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Files between steps: the forms of the steps that read and make files (extract, convert, file details, share by
// link, an e-invoice read), the file settings of an HTTP request and an e-mail, and the files a run's record names -
// each with a download for a kept one - and a shared file's link, revoked from the run.

import { useState } from "react";
import { api } from "./api";
import { Area, Expr, Text } from "./Steps";
import { PictureBody, freshPicture } from "./StepsPicture"; // pictures

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** The steps with a form here; `pdf` only in the list of steps to add, where it makes a convert step writing a PDF. */
export const FILE_KINDS = ["extract_file", "convert", "file_details", "share_file", "read_einvoice", "pdf", "picture"];

/** A new step of one of these kinds. */
export function freshFile(kind: string, name: string): Record<string, unknown> {
  switch (kind) {
    case "extract_file":
      return { name, extract_file: { file: "{{ value.upload }}" } };
    case "convert":
      return { name, convert: { format: "csv", rows: "{{ value.items }}", name: "items.csv" } };
    case "pdf":
      return { name, convert: { format: "pdf", name: "document.pdf", text: PDF_START } };
    case "share_file":
      return { name, share_file: { file: "{{ value.upload }}", expires: "1h" } };
    case "picture":
      return freshPicture(name);
    case "read_einvoice":
      return { name, read_einvoice: { file: "{{ value.upload }}" } };
    default:
      return { name, file_details: { file: "{{ value.upload }}" } };
  }
}

const READ = ["auto", "csv", "json", "xlsx", "xls", "ods", "text", "html", "pdf", "docx", "rtf", "ics", "base64"];
const WRITE = ["csv", "json", "xlsx", "xls", "ods", "text", "html", "pdf", "rtf", "ics", "base64"];
/** A new PDF's text: each thing its template writes, once. */
const PDF_START = "# Invoice {{ value.id }}\n\nFor **{{ value.name }}**\n\n| Item | Price |\n|---|---:|\n| {{ value.item }} | {{ value.price }} |\n\nThank you.";
/** What each format a file is made in is made of: a calendar is made of rows, each an event. */
const MADE_OF: Record<string, string> = {
  csv: "rows",
  xlsx: "rows",
  xls: "rows",
  ods: "rows",
  ics: "rows",
  json: "data",
  text: "text",
  html: "text",
  rtf: "text",
  pdf: "text", // or rows: a table
  base64: "base64",
};
/** The spreadsheets, whose sheet is named. */
const SHEETS = ["xlsx", "xls", "ods"];

export function FilesBody(props: { kind: string; fields: Fields; set: Put; setBody: (v: unknown) => void }) {
  const { fields, set } = props;
  if (props.kind === "picture") return <PictureBody fields={fields} set={set} />;
  if (props.kind === "extract_file") {
    const format = String(fields.format ?? "auto");
    return (
      <>
        <Expr label="File" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} />
        <div className="row">
          <label className="narrow">
            Format
            <select value={format} onChange={(e) => set("format", e.target.value === "auto" ? undefined : e.target.value)}>
              {READ.map((f) => (
                <option key={f} value={f}>
                  {f === "auto" ? "from its name or type" : f}
                </option>
              ))}
            </select>
          </label>
          {["auto", ...SHEETS].includes(format) && (
            <Text label="Sheet" value={String(fields.sheet ?? "")} onChange={(v) => set("sheet", v || undefined)} placeholder="the first" />
          )}
          {["auto", "csv"].includes(format) && (
            <Text label="Delimiter" value={String(fields.delimiter ?? "")} onChange={(v) => set("delimiter", v || undefined)} placeholder=", ; or tab" />
          )}
        </div>
        <label className="check">
          <input type="checkbox" checked={fields.header !== false} onChange={(e) => set("header", e.target.checked ? undefined : false)} />
          The first row names the columns
        </label>
        {["auto", "pdf"].includes(format) && (
          <>
            <label className="check">
              <input type="checkbox" checked={fields.by_page === true} onChange={(e) => set("by_page", e.target.checked || undefined)} />
              A PDF's text page by page as well (.page_texts)
            </label>
            <label className="check">
              <input type="checkbox" checked={fields.columns === true} onChange={(e) => set("columns", e.target.checked || undefined)} />
              A PDF table's cells a tab apart
            </label>
          </>
        )}
        <p className="hint">
          Rows from CSV and spreadsheets (.rows), a value from JSON (.data), text from text, web pages, PDFs, Word and RTF
          documents (.text), a calendar's events (.events), or Base64. The file is a step's file (steps.download.body) or an upload (value.photo).
        </p>
      </>
    );
  }
  if (props.kind === "convert") {
    const format = String(fields.format ?? "csv");
    // A PDF is a document of text or a table of rows: whichever it has.
    const from = format === "pdf" && "rows" in fields ? "rows" : (MADE_OF[format] ?? "rows");
    const madeOf = (next: "text" | "rows") => {
      const body: Fields = { ...fields };
      const was = body[from];
      delete body.text;
      delete body.rows;
      body[next] = was ?? "";
      props.setBody(body);
    };
    const setFormat = (next: string) => {
      const body: Fields = { ...fields, format: next };
      const was = body[from];
      for (const k of ["rows", "data", "text", "base64"]) delete body[k];
      // Rows made into a PDF stay rows: a table.
      body[next === "pdf" && from === "rows" ? "rows" : (MADE_OF[next] ?? "rows")] = was ?? "";
      props.setBody(body);
    };
    const columns = Array.isArray(fields.columns) ? (fields.columns as string[]).join(", ") : "";
    return (
      <>
        <div className="row">
          <label className="narrow">
            Format
            <select value={format} onChange={(e) => setFormat(e.target.value)}>
              {WRITE.map((f) => (
                <option key={f}>{f}</option>
              ))}
            </select>
          </label>
          {format === "pdf" && (
            <label className="narrow">
              Made of
              <select aria-label="Made of" value={from} onChange={(e) => madeOf(e.target.value as "text" | "rows")}>
                <option value="text">a document</option>
                <option value="rows">a table of rows</option>
              </select>
            </label>
          )}
          <Text label="File name" value={String(fields.name ?? "")} onChange={(v) => set("name", v || undefined)} placeholder="orders.csv" />
        </div>
        {from === "text" ? (
          <Area label="Text" hint="text, with formulas in {{ }}" value={String(fields.text ?? "")} onChange={(v) => set("text", v)} />
        ) : (
          <Expr
            label={format === "ics" ? "Events" : from === "rows" ? "Rows" : from === "data" ? "Value" : "Base64 text"}
            value={String(fields[from] ?? "")}
            onChange={(v) => set(from, v)}
          />
        )}
        {format === "pdf" && from === "text" && (
          <p className="hint">
            # a heading, **bold**, - a list, --- a rule, and tables: | Item | Price | with |---|---:| under it (---: sets a
            column of figures right). Each line stays a line; a blank line starts a paragraph.
          </p>
        )}
        {format === "pdf" && from === "rows" && <p className="hint">A table, its header row again at the top of each page.</p>}
        {format === "ics" && (
          <p className="hint">
            Each record an event: start (a day, or a time), and its summary, end, location, description, attendees, timezone
            as it has them.
          </p>
        )}
        {from === "rows" && format !== "ics" && (
          <div className="row">
            <Text
              label="Columns"
              value={columns}
              onChange={(v) => {
                const list = v.split(",").map((c) => c.trim()).filter(Boolean);
                set("columns", list.length ? list : undefined);
              }}
              placeholder="every column"
            />
            {SHEETS.includes(format) && <Text label="Sheet" value={String(fields.sheet ?? "")} onChange={(v) => set("sheet", v || undefined)} placeholder="Sheet1" />}
            {format === "csv" && (
              <Text label="Delimiter" value={String(fields.delimiter ?? "")} onChange={(v) => set("delimiter", v || undefined)} placeholder="," />
            )}
          </div>
        )}
        <p className="hint">Its result is the file: send it in an HTTP request, attach it to an e-mail, or read it again.</p>
      </>
    );
  }
  if (props.kind === "share_file") return <ShareBody fields={fields} set={set} />;
  if (props.kind === "read_einvoice") {
    return (
      <>
        <Expr label="File" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} />
        <label className="check">
          <input type="checkbox" checked={fields.strict === true} onChange={(e) => set("strict", e.target.checked || undefined)} />
          Fail the step when a check finds a problem, or the file holds no e-invoice
        </label>
        <label className="check">
          <input type="checkbox" checked={fields.attachments !== false} onChange={(e) => set("attachments", e.target.checked ? undefined : false)} />
          The documents the invoice carries become files of the run
        </label>
        <p className="hint">
          An XML file, a PDF with the invoice inside (Factur-X, ZUGFeRD), or XML text. Its fields are under .invoice (number,
          seller, buyer, lines, totals, payment), its problems under .problems; .found is false when the file holds no
          e-invoice, so it can be read another way.
        </p>
      </>
    );
  }
  return (
    <>
      <Expr label="File" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} />
      <div className="row">
        <Text label="New name" value={String(fields.name ?? "")} onChange={(v) => set("name", v || undefined)} placeholder="the same" />
        <Text label="New type" value={String(fields.type ?? "")} onChange={(v) => set("type", v || undefined)} placeholder="the same" />
      </div>
      <p className="hint">Its name, type, size, extension and SHA-256 - and the file again, renamed when asked.</p>
    </>
  );
}

/** A file shared by link: for how long, how many downloads, and - instead of OpenDuct - a store that serves it. */
function ShareBody(props: { fields: Fields; set: Put }) {
  const { fields, set } = props;
  const via = String(fields.via ?? "");
  return (
    <>
      <Expr label="File" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} />
      <div className="row">
        <Text label="For" value={String(fields.expires ?? "")} onChange={(v) => set("expires", v || undefined)} placeholder="1h (at most 7d)" />
        {!via && (
          <Text
            label="Downloads"
            value={fields.downloads === undefined ? "" : String(fields.downloads)}
            onChange={(v) => set("downloads", /^\d+$/.test(v.trim()) ? Number(v.trim()) : undefined)}
            placeholder="any until it expires"
          />
        )}
      </div>
      <div className="row">
        <Text label="Name" value={String(fields.name ?? "")} onChange={(v) => set("name", v || undefined)} placeholder="the file's" />
        <Text label="Type" value={String(fields.type ?? "")} onChange={(v) => set("type", v || undefined)} placeholder="the file's" />
      </div>
      <div className="row">
        <Text
          label="Through a store"
          value={via}
          onChange={(v) => {
            set("via", v || undefined);
            if (!v) set("path", undefined);
          }}
          placeholder="none: OpenDuct serves it"
        />
        {via && <Text label="Path" value={String(fields.path ?? "")} onChange={(v) => set("path", v || undefined)} placeholder="openduct-links/..." />}
      </div>
      <p className="hint">
        Its result is the link (.url) and when it stops working (.expires_at): give it to a service that takes a file only by its
        address. OpenDuct serves the file itself when its admin turned file links on; through a store (an S3, Azure Blob Storage or
        Google Cloud Storage credential) the link is that store&apos;s.
      </p>
    </>
  );
}

/** A shared file's link in a run's record: until when it works, and a way to revoke it. Not a store's (`via`). */
export function SharedLink(props: { result: unknown }) {
  const r = (props.result ?? {}) as Record<string, unknown>;
  const [state, setState] = useState<"" | "revoking" | "revoked">("");
  const [trouble, setTrouble] = useState("");
  if (typeof r.id !== "string" || typeof r.expires_at !== "string" || "via" in r) return null;
  const ends = new Date(r.expires_at);
  const over = ends.getTime() <= Date.now();
  return (
    <p className="shared-link hint">
      {state === "revoked" ? "Link revoked: it answers nothing now." : `Link ${over ? "expired" : "works until"} ${ends.toLocaleString()}.`}{" "}
      {!over && state !== "revoked" && (
        <button
          className="link"
          disabled={state === "revoking"}
          onClick={() => {
            setTrouble("");
            setState("revoking");
            api
              .revokeLink(String(r.id))
              .then(() => setState("revoked"))
              .catch((e: Error) => {
                setState("");
                setTrouble(e.message);
              });
          }}
        >
          revoke
        </button>
      )}
      {trouble && <span className="error-text"> {trouble}</span>}
    </p>
  );
}

/** An HTTP request's file settings: a file or a form with files as its body, and what its answer is made. */
export function HttpFiles(props: { fields: Fields; set: Put; bodyKind: string }) {
  const { fields, set } = props;
  const parts = (fields.multipart ?? {}) as Record<string, unknown>;
  const rows = Object.entries(parts);
  const write = (next: [string, unknown][]) => set("multipart", Object.fromEntries(next));
  return (
    <>
      {props.bodyKind === "file" && (
        <Expr label="The file to send" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} />
      )}
      {props.bodyKind === "multipart" && (
        <div className="pairs">
          {rows.map(([name, value], i) => {
            const file = value && typeof value === "object" ? String((value as { file?: unknown }).file ?? "") : null;
            return (
              <div className="pair" key={i}>
                <input aria-label="Field" placeholder="field" value={name} onChange={(e) => write(rows.map((r, j) => (j === i ? [e.target.value, r[1]] : r)))} />
                <select
                  aria-label="Field kind"
                  value={file === null ? "text" : "file"}
                  onChange={(e) => write(rows.map((r, j) => (j === i ? [r[0], e.target.value === "file" ? { file: "" } : ""] : r)))}
                >
                  <option value="text">text</option>
                  <option value="file">file</option>
                </select>
                <input
                  aria-label={file === null ? "Text" : "File"}
                  className="code"
                  placeholder={file === null ? "text, or a formula" : "{{ steps.report }}"}
                  value={file ?? String(value ?? "")}
                  onChange={(e) => write(rows.map((r, j) => (j === i ? [r[0], file === null ? e.target.value : { file: e.target.value }] : r)))}
                />
                <button className="icon-button remove" title="Remove the field" aria-label="Remove the field" onClick={() => write(rows.filter((_, j) => j !== i))}>
                  ✕
                </button>
              </div>
            );
          })}
          <button className="quiet add-row" onClick={() => write([...rows, [`field_${rows.length + 1}`, ""]])}>
            + Field
          </button>
        </div>
      )}
      <label className="narrow">
        Its answer
        <select value={String(fields.response ?? "auto")} onChange={(e) => set("response", e.target.value === "auto" ? undefined : e.target.value)}>
          <option value="auto">a file when it is one</option>
          <option value="file">always a file</option>
          <option value="text">always text</option>
        </select>
      </label>
    </>
  );
}

/** An e-mail's attachments: an expression giving a file or a list of them. */
export function Attachments(props: { value: unknown; onChange: (v: unknown) => void }) {
  const text = Array.isArray(props.value) ? `[${(props.value as unknown[]).map(String).join(", ")}]` : String(props.value ?? "");
  return <Expr label="Attachments (optional)" value={text} onChange={(v) => props.onChange(v.trim() ? v : undefined)} />;
}

export type FileValue = { file: string; name: string; type: string; size: number };

const REFERENCE = /^(m|\d+\.\d+)\/[0-9a-f]{64}$/;

/** Every file a value names, looked for a few levels deep. */
export function filesIn(value: unknown, depth = 0, found: FileValue[] = []): FileValue[] {
  if (!value || typeof value !== "object" || depth > 6 || found.length >= 50) return found;
  const v = value as Record<string, unknown>;
  if (typeof v.file === "string" && REFERENCE.test(v.file) && typeof v.name === "string") {
    if (!found.some((f) => f.file === v.file && f.name === v.name)) {
      found.push({ file: v.file, name: v.name, type: String(v.type ?? ""), size: Number(v.size ?? 0) });
    }
    return found;
  }
  for (const inner of Array.isArray(value) ? value : Object.values(v)) filesIn(inner, depth + 1, found);
  return found;
}

export function size(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** The files a step's result (or a run's event) names: name, type, size, and a download for a kept one. */
export function FilesIn(props: { value: unknown; label?: string }) {
  const files = filesIn(props.value);
  const [trouble, setTrouble] = useState("");
  if (files.length === 0) return null;
  return (
    <div className="files-in">
      <p className="hint">{props.label ?? "Files"}</p>
      <ul>
        {files.map((f) => (
          <li key={`${f.file}-${f.name}`}>
            <strong>{f.name}</strong> <span className="hint">{f.type} - {size(f.size)}</span>{" "}
            {f.file.startsWith("m/") ? (
              <span className="hint">held for this test only</span>
            ) : (
              <button
                className="link"
                onClick={() => {
                  setTrouble("");
                  api.downloadRunFile(f.file, f.name).catch((e: Error) => setTrouble(e.message));
                }}
              >
                download
              </button>
            )}
          </li>
        ))}
      </ul>
      {trouble && <p className="error-text">{trouble}</p>}
    </div>
  );
}
