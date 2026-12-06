// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The HTTP step's settings beyond one request: a list read page after page, requests sent in batches, and the
// step's own way (its certificate unchecked, a proxy); and its request read from a cURL command.

import { useContext, useState } from "react";
import { REQUEST_FIELDS, fromCurl } from "./curl";
import { Area, CredentialsContext, Expr, Pairs, Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** How the next page is found: by its address in the answer, or by values that change (an offset, a cursor). */
type PageWay = "off" | "next" | "values";

function wayOf(pages: Fields | undefined): PageWay {
  if (!pages) return "off";
  return "next" in pages ? "next" : "values";
}

/** `pages`: page after page, until there are no more. */
export function HttpPages({ fields, set }: { fields: Fields; set: Put }) {
  const pages = (fields.pages ?? undefined) as Fields | undefined;
  const way = wayOf(pages);
  const put = (name: string, value: unknown) => {
    const next: Fields = { ...(pages ?? {}), [name]: value };
    if (value === undefined || value === "") delete next[name];
    set("pages", next);
  };
  const setWay = (w: PageWay) => {
    if (w === "off") return set("pages", undefined);
    const keep: Fields = {};
    for (const k of ["items", "until", "max", "wait"]) if (pages && k in pages) keep[k] = pages[k];
    set("pages", w === "next" ? { next: "{{ page.links.next }}", ...keep } : { query: { page: "{{ page.number + 1 }}" }, ...keep });
  };
  return (
    <details open={way !== "off"}>
      <summary>Pages</summary>
      <label>
        Read page after page
        <select value={way} onChange={(e) => setWay(e.target.value as PageWay)}>
          <option value="off">no: one request</option>
          <option value="next">yes: the answer gives the next page's address</option>
          <option value="values">yes: a value changes for each page (page number, offset, cursor)</option>
        </select>
      </label>
      {way === "next" && (
        <Expr label="Next page's address (blank when there is none)" value={String(pages?.next ?? "")} onChange={(v) => put("next", v)} />
      )}
      {way === "values" && (
        <>
          <p className="hint">{"Query values for the next page, from the page just read: {{ page.number * 100 }}, {{ page.body.next_cursor }}. When all come out blank, there are no more pages."}</p>
          <Pairs value={(pages?.query ?? {}) as Record<string, string>} onChange={(v) => put("query", v)} keyLabel="Query" valueLabel="Value" />
        </>
      )}
      {way !== "off" && (
        <>
          <Expr label="Each page's items (joined into one list)" value={String(pages?.items ?? "")} onChange={(v) => put("items", v)} />
          <Expr label="Stop after a page when" value={String(pages?.until ?? "")} onChange={(v) => put("until", v)} />
          <div className="row">
            <Text label="At most (pages)" value={String(pages?.max ?? "")} placeholder="100" onChange={(v) => put("max", v === "" ? undefined : Number(v))} />
            <Text label="Pause between pages" value={String(pages?.wait ?? "")} placeholder="500ms" onChange={(v) => put("wait", v)} />
          </div>
          <p className="hint">{"Formulas read the page just read as page: page.body, page.headers, page.status, page.links.next, page.number."}</p>
        </>
      )}
    </details>
  );
}

/** `batch`: a pause after each batch of requests the step sends in a run (in a loop, say). */
export function HttpBatch({ fields, set }: { fields: Fields; set: Put }) {
  const batch = (fields.batch ?? undefined) as { size?: number; wait?: string } | undefined;
  return (
    <details open={!!batch}>
      <summary>Batches</summary>
      <label>
        <input type="checkbox" checked={!!batch} onChange={(e) => set("batch", e.target.checked ? { size: 10, wait: "1s" } : undefined)} /> Pause after each
        batch of requests
      </label>
      {batch && (
        <div className="row">
          <Text label="Requests in a batch" value={String(batch.size ?? "")} onChange={(v) => set("batch", { ...batch, size: Number(v) || 1 })} />
          <Text label="Pause after each" value={String(batch.wait ?? "")} placeholder="1s" onChange={(v) => set("batch", { ...batch, wait: v })} />
        </div>
      )}
    </details>
  );
}

/** `certificate` and `proxy`: how this one step's requests go, when not as every other's. */
export function HttpWay({ fields, set }: { fields: Fields; set: Put }) {
  const basics = useContext(CredentialsContext).filter((c) => c.kind === "basic");
  const proxy = fields.proxy as string | { url?: string; credential?: string } | undefined;
  const url = typeof proxy === "string" ? proxy : (proxy?.url ?? "");
  const credential = typeof proxy === "object" ? (proxy?.credential ?? "") : "";
  const setProxy = (u: string, c: string) => set("proxy", !u && !c ? undefined : c ? { url: u, credential: c } : u);
  const unchecked = fields.certificate === "unchecked";
  return (
    <details open={unchecked || !!proxy}>
      <summary>Certificate and proxy</summary>
      <label>
        <input type="checkbox" checked={unchecked} onChange={(e) => set("certificate", e.target.checked ? "unchecked" : undefined)} /> Take any certificate,
        unchecked
      </label>
      {unchecked && (
        <p className="error">Unsafe: whoever sits between could read and change what this step sends and gets, its credential too. Only for a device or a test server of your own.</p>
      )}
      <div className="row">
        <Text label="Proxy" value={url} placeholder="http://proxy.example.com:3128" onChange={(v) => setProxy(v, credential)} />
        <label>
          Signed in to it with
          <select value={credential} onChange={(e) => setProxy(url, e.target.value)}>
            <option value="">no one</option>
            {basics.map((c) => (
              <option key={c.name} value={c.name}>
                {c.name}
              </option>
            ))}
          </select>
        </label>
      </div>
    </details>
  );
}

/** A cURL command pasted (from an API's documentation, or a browser's "Copy as cURL"): the step's request made from
 * it, its other settings kept, and what was left out said. */
export function HttpFromCurl({ fields, setBody }: { fields: Fields; setBody: (v: unknown) => void }) {
  const [command, setCommand] = useState("");
  const [said, setSaid] = useState<{ error?: string; notes: string[] } | null>(null);
  const use = () => {
    const read = fromCurl(command);
    if ("error" in read) return setSaid({ error: read.error, notes: [] });
    const kept = Object.fromEntries(Object.entries(fields).filter(([k]) => !REQUEST_FIELDS.includes(k)));
    setBody({ ...kept, ...read.fields });
    setSaid({ notes: read.notes });
    setCommand("");
  };
  return (
    <details>
      <summary>Paste a cURL command</summary>
      <Area label="cURL command" hint="its address, method, headers and body become this step's" value={command} onChange={(v) => { setCommand(v); setSaid(null); }} />
      <button type="button" disabled={!command.trim()} onClick={use}>
        Use it
      </button>
      {said?.error && <p className="error" role="alert">{said.error}</p>}
      {said && !said.error && <p className="hint">Read into the step{said.notes.length ? ":" : "."}</p>}
      {said?.notes.map((n) => (
        <p className="hint" key={n}>
          {n}
        </p>
      ))}
    </details>
  );
}
