// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's calls that wait for a person: what would run and where, with Approve and Refuse. Shown only while there
// are some.

import { useEffect, useState } from "react";
import { call } from "./api";

type Waiting = { id: string; workflow: string; tool: string; kind: string; what: string; place: string; since: string };

/** An agent's calls that wait for a person: shown only while there are some. */
export function Approvals() {
  const [waiting, setWaiting] = useState<Waiting[]>([]);
  const load = () =>
    call<{ approvals: Waiting[] }>("GET", "/api/approvals")
      .then((r) => setWaiting(r.approvals))
      .catch(() => undefined);
  useEffect(() => {
    void load();
    const every = setInterval(() => void load(), 10000);
    return () => clearInterval(every);
  }, []);
  if (waiting.length === 0) return null;
  const answer = (id: string, approve: boolean) =>
    call("POST", `/api/approvals/${id}`, { approve })
      .catch(() => undefined)
      .then(load);
  return (
    <div className="approvals" role="region" aria-label="Calls waiting for approval">
      {waiting.map((w) => (
        <div key={w.id} className="row">
          <span>
            An agent of <b>{w.workflow}</b> asks to run on {w.place}: <code>{w.what}</code>
          </span>
          <button type="button" onClick={() => void answer(w.id, true)}>
            Approve
          </button>
          <button type="button" className="quiet" onClick={() => void answer(w.id, false)}>
            Refuse
          </button>
        </div>
      ))}
    </div>
  );
}
