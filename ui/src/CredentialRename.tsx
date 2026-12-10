// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A credential renamed: the window says what follows it - each workflow that names it gets a new version naming the
// new name, its tags go with it, and a trigger that polls through it goes on where it was.

import { useState } from "react";
import { createPortal } from "react-dom";
import { api } from "./api";

const NAME = /^[A-Za-z0-9_-]{1,64}$/;

export function CredentialRename(props: { name: string; usedBy: { id: string; name: string }[]; onDone: (said: string) => void; onClose: () => void }) {
  const [to, setTo] = useState(props.name);
  const [busy, setBusy] = useState(false);
  const [trouble, setTrouble] = useState("");
  const wanted = to.trim();
  const fine = NAME.test(wanted) && wanted !== props.name;
  const rename = async () => {
    setBusy(true);
    setTrouble("");
    try {
      const r = await api.renameCredential(props.name, wanted);
      const n = r.workflows.length;
      props.onDone(`Renamed ${props.name} to ${wanted}${n ? `, and ${n === 1 ? "1 workflow" : `${n} workflows`} with it` : ""}.`);
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot rename it");
      setBusy(false);
    }
  };
  const users = props.usedBy;
  return createPortal(
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <form
        className="modal credential-rename"
        role="dialog"
        aria-modal="true"
        aria-label={`Rename ${props.name}`}
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onClose();
        }}
        onSubmit={(e) => {
          e.preventDefault();
          if (fine && !busy) void rename();
        }}
      >
        <h3>Rename {props.name}</h3>
        <label className="field">
          <span className="field-label">New name</span>
          <input autoFocus value={to} onChange={(e) => setTo(e.target.value)} spellCheck={false} />
          <span className="hint">Letters, digits, - and _.</span>
        </label>
        {users.length > 0 ? (
          <div className="rename-users">
            <p>
              {users.length === 1 ? "1 workflow uses it" : `${users.length} workflows use it`}: each is saved as a new version with the new name. A live
              trigger carries on where it was.
            </p>
            <ul>
              {users.map((u) => (
                <li key={u.id}>{u.name}</li>
              ))}
            </ul>
          </div>
        ) : (
          <p className="hint">No workflow uses it.</p>
        )}
        {trouble && <p className="error">{trouble}</p>}
        <div className="ws-remove-actions">
          <button type="button" className="quiet" onClick={props.onClose}>
            Cancel
          </button>
          <button type="submit" disabled={!fine || busy}>
            {busy ? "Renaming…" : "Rename"}
          </button>
        </div>
      </form>
    </div>,
    document.body,
  );
}
