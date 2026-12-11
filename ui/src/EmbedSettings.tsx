// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Embedding, on the settings page: the sites that may show the workspace's studio in a frame, signed in, and how
// long a framed session lasts. The site's own server asks for each frame, with an API token; how is shown here.

import { useEffect, useState } from "react";
import { call } from "./api";
import "./apiAccess.css";

type Embedding = { sites: string[]; minutes: number; max_sites: number; max_minutes: number };

export const embedApi = {
  get: () => call<Embedding>("GET", "/api/embed"),
  set: (change: { sites: string[]; minutes: number }) => call<Embedding>("PUT", "/api/embed", change),
};

export function EmbedSettings(props: { workspace: string }) {
  const [got, setGot] = useState<Embedding | null>(null);
  const [sites, setSites] = useState("");
  const [minutes, setMinutes] = useState(480);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const show = (e: Embedding) => {
    setGot(e);
    setSites(e.sites.join("\n"));
    setMinutes(e.minutes);
  };
  useEffect(() => {
    setGot(null);
    embedApi
      .get()
      .then(show)
      .catch((e: Error) => setNote({ ok: false, text: e.message }));
  }, [props.workspace]);
  if (!got) return <p className="hint set-loading">{note?.text || "…"}</p>;
  const save = async () => {
    setNote(null);
    try {
      const list = sites
        .split(/[\n,]/)
        .map((s) => s.trim())
        .filter(Boolean);
      show(await embedApi.set({ sites: list, minutes }));
      setNote({ ok: true, text: "Saved." });
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot save it" });
    }
  };
  const listed = sites
    .split(/[\n,]/)
    .map((s) => s.trim())
    .filter(Boolean);
  const dirty = listed.join("\n") !== got.sites.join("\n") || minutes !== got.minutes;
  const first = got.sites[0] ?? "https://portal.example.com";
  return (
    <div className="embed-settings">
      <div className="set-row">
        <div className="set-name">
          <span>Sites</span>
          <span className="hint">May show this workspace's studio in a frame, signed in as one of its members. One a line.</span>
        </div>
        <div className="set-control">
          <textarea aria-label="Sites that may frame the studio" rows={3} placeholder="https://portal.example.com" value={sites} onChange={(e) => setSites(e.target.value)} />
        </div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>A frame lasts</span>
          <span className="hint">Then the site asks for a new one.</span>
        </div>
        <div className="set-control set-inline">
          <input type="number" aria-label="Minutes a frame lasts" min={5} max={got.max_minutes} value={minutes} onChange={(e) => setMinutes(Number(e.target.value))} />
          <span className="hint">minutes</span>
        </div>
      </div>
      {got.sites.length > 0 && (
        <p className="hint">
          The site's server asks for each frame with an API token of this workspace (an admin's, or one reaching only Embedding), and the page frames the
          address it gets back:
          <code className="embed-example">
            POST /api/embed/sessions {`{"email": "member@example.com", "site": "${first}", "open": "/workflows"}`}
          </code>
        </p>
      )}
      <div className="set-foot">
        <div className="set-foot-do">
          <button className="primary" onClick={save} disabled={!dirty || minutes < 5 || minutes > got.max_minutes}>
            Save
          </button>
          {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
        </div>
      </div>
    </div>
  );
}
