// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Custom roles: a workspace's own named sets of permissions, beside Admin, Editor and Viewer - such as a Builder who
// changes workflows but does not turn them on. Everyone in a workspace may look at it; each permission adds
// something they may do.

import { useState, type FormEvent } from "react";
import { api, type CustomRole, type Permission } from "./api";
import { Sym } from "./Sym";
import "./roles.css";

export const PERMISSIONS: { permission: Permission; label: string }[] = [
  { permission: "edit_workflows", label: "Build and change workflows" },
  { permission: "publish_workflows", label: "Turn workflows on and off" },
  { permission: "run_workflows", label: "Run workflows by hand" },
  { permission: "edit_credentials", label: "Add and change credentials" },
  { permission: "edit_data", label: "Change files, tables and variables" },
  { permission: "manage_members", label: "Manage members and roles" },
  { permission: "read_audit", label: "Read the audit log" },
  { permission: "manage_settings", label: "Change the workspace's settings" },
];

function RoleForm(props: { role: CustomRole | null; onSaved: () => void; onCancel: () => void }) {
  const [name, setName] = useState(props.role?.name ?? "");
  const [chosen, setChosen] = useState<Permission[]>(props.role?.permissions ?? ["edit_workflows"]);
  const [trouble, setTrouble] = useState("");
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setTrouble("");
    try {
      await api.saveRole(props.role?.id ?? null, name.trim(), chosen);
      props.onSaved();
    } catch (err) {
      setTrouble(err instanceof Error ? err.message : "cannot save the role");
    }
  };
  const flip = (p: Permission) => setChosen(chosen.includes(p) ? chosen.filter((c) => c !== p) : [...chosen, p]);
  return (
    <form className="role-form" onSubmit={submit}>
      <input aria-label="Role name" placeholder="Role name, such as Builder" value={name} maxLength={60} onChange={(e) => setName(e.target.value)} required />
      <span className="hint">Everyone in the workspace may look at it. This role may also:</span>
      {PERMISSIONS.map((p) => (
        <label key={p.permission} className="switch-line">
          <input type="checkbox" checked={chosen.includes(p.permission)} onChange={() => flip(p.permission)} />
          {p.label}
        </label>
      ))}
      {trouble && <p className="error">{trouble}</p>}
      <span className="set-inline">
        <button disabled={!name.trim()}>
          <Sym name="check" />
          Save the role
        </button>
        <button type="button" className="quiet" onClick={props.onCancel}>
          Cancel
        </button>
      </span>
    </form>
  );
}

/** The workspace's custom roles: listed with who holds them, made, changed and removed. */
export function RolesEditor(props: { roles: CustomRole[]; onChanged: () => void }) {
  const [editing, setEditing] = useState<CustomRole | "new" | null>(null);
  const [trouble, setTrouble] = useState("");
  const remove = async (id: string) => {
    setTrouble("");
    await api.removeRole(id).catch((e: Error) => setTrouble(e.message));
    props.onChanged();
  };
  const label = (p: Permission) => PERMISSIONS.find((x) => x.permission === p)?.label.toLowerCase() ?? p;
  return (
    <section className="roles" aria-label="Custom roles">
      <h2>Custom roles</h2>
      {trouble && <p className="error banner">{trouble}</p>}
      {props.roles.length === 0 && !editing && <p className="hint">Beside Admin, Editor and Viewer, a role of your own: for example a Builder who changes workflows but does not turn them on.</p>}
      <ul className="role-list">
        {props.roles.map((r) => (
          <li key={r.id}>
            <strong>{r.name}</strong> <span className="hint">({r.members} {r.members === 1 ? "person" : "people"})</span>
            <span className="hint role-says">{r.permissions.length ? `Looks, and may ${r.permissions.map(label).join(", ")}` : "Looks only"}</span>
            <button className="quiet" onClick={() => setEditing(r)}>
              <Sym name="pencil" />
              Change
            </button>
            <button className="quiet danger-quiet" onClick={() => remove(r.id)}>
              <Sym name="trash" />
              Remove
            </button>
          </li>
        ))}
      </ul>
      {editing ? (
        <RoleForm
          role={editing === "new" ? null : editing}
          onCancel={() => setEditing(null)}
          onSaved={() => {
            setEditing(null);
            props.onChanged();
          }}
        />
      ) : (
        <button className="quiet" onClick={() => setEditing("new")}>
          <Sym name="plus" />
          Make a role
        </button>
      )}
    </section>
  );
}
