// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Credential sharing: who and where a credential is used - a personal one by its owner and the people they share it
// with, any one by the workflows of the workspaces it is shared with.

import { useEffect, useState, type FormEvent } from "react";
import { api, type CredentialSummary, type WorkspaceSummary } from "./api";
import { Sym } from "./Sym";
import { Popup } from "./flow/Popup";

/** Who uses a credential, in a few words. */
/** Beside a credential's name, only when it is not simply the workspace's own: whose it is and where else it is used. */
export function SharedWith(props: { credential: CredentialSummary }) {
  const c = props.credential;
  const where = (c.workspaces ?? []).map((w) => w.name).join(", ");
  const people = (c.people ?? []).join(", ");
  if (!c.shared_from && !c.personal && !where) return null;
  return (
    <span className="used-by">
      {c.shared_from && <span className="chip">Shared from {c.shared_from.name}</span>}
      {c.personal && (
        <span className="chip" title={people ? `Shared with ${people}` : "Only its owner uses it in a workflow"}>
          {c.mine ? "Personal: yours" : `Personal: ${c.owner ?? "someone"}`}
        </span>
      )}
      {where && (
        <span className="chip" title={`Workflows of ${where} find it under its name`}>
          Also in {where}
        </span>
      )}
      {c.usable === false && <span className="hint"> not yours to use</span>}
    </span>
  );
}

export function ShareWindow(props: { credential: CredentialSummary; workspace: string; onDone: () => void; onCancel: () => void }) {
  const c = props.credential;
  const [people, setPeople] = useState((c.people ?? []).join(", "));
  const [chosen, setChosen] = useState<string[]>((c.workspaces ?? []).map((w) => w.id));
  const [personal, setPersonal] = useState(!!c.personal);
  const [workspaces, setWorkspaces] = useState<WorkspaceSummary[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    api
      .workspaces()
      .then((all) => setWorkspaces(all.filter((w) => w.id !== props.workspace && w.role !== "viewer")))
      .catch(() => setWorkspaces([]));
  }, [props.workspace]);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setError("");
    const emails = personal ? people.split(/[,\s]+/).map((p) => p.trim()).filter(Boolean) : [];
    try {
      await api.shareCredential(c.name, { people: emails, workspaces: chosen, ...(c.personal && !personal ? { personal: false } : {}) });
      props.onDone();
    } catch (err) {
      setError(err instanceof Error ? err.message : "cannot share it");
    }
  };
  const flip = (id: string) => setChosen(chosen.includes(id) ? chosen.filter((w) => w !== id) : [...chosen, id]);
  return (
    <Popup label={`Share ${c.name}`} title={<h3>Share {c.name}</h3>} onClose={props.onCancel}>
      <form className="share-form" onSubmit={submit}>
        {c.personal && (
          <>
            <label className="switch-line">
              <input type="checkbox" checked={personal} onChange={(e) => setPersonal(e.target.checked)} />
              Personal: only you, and the people below, use it in a workflow
            </label>
            {personal && (
              <label>
                <span className="field-label">People</span>
                <input aria-label="People" placeholder="grace@example.com, bob@example.com" value={people} onChange={(e) => setPeople(e.target.value)} />
              </label>
            )}
          </>
        )}
        <span className="field-label">Also used by the workflows of</span>
        {workspaces.length === 0 && <span className="hint">No other workspace where you may change credentials.</span>}
        {workspaces.map((w) => (
          <label key={w.id} className="switch-line">
            <input type="checkbox" checked={chosen.includes(w.id)} onChange={() => flip(w.id)} />
            {w.name}
          </label>
        ))}
        {error && <p className="error">{error}</p>}
        <span className="set-inline">
          <button>
            <Sym name="check" />
            Share
          </button>
          <button type="button" className="quiet" onClick={props.onCancel}>
            Cancel
          </button>
        </span>
      </form>
    </Popup>
  );
}
