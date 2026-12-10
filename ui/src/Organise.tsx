// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Folders and tags on the Workflows page: the folder trail, the folders here (opened, renamed, moved, deleted), a
// new folder, the tags to narrow the list by, and a workflow's folder and tags changed in one small form.

import { useState } from "react";
import { Sym } from "./Sym";
import { type Folder, type Organised, organiseApi, tagProblem, tagsFrom } from "./organiseApi";
import "./organise.css";

type Trouble = (text: string) => void;
const said = (e: unknown, fallback: string) => (e instanceof Error ? e.message : fallback);

/** The folders from the top to `here`, each one opened by a click. */
export function FolderTrail(props: { folders: Folder[]; here: string | null; onGo: (id: string | null) => void }) {
  const trail: Folder[] = [];
  let at = props.folders.find((f) => f.id === props.here);
  while (at && trail.length < 10) {
    trail.unshift(at);
    at = props.folders.find((f) => f.id === at?.parent);
  }
  return (
    <nav className="folder-trail" aria-label="Folder trail">
      <button className="link" onClick={() => props.onGo(null)} aria-current={props.here === null ? "page" : undefined}>
        All workflows
      </button>
      {trail.map((f) => (
        <span key={f.id}>
          <span aria-hidden="true"> / </span>
          <button className="link" onClick={() => props.onGo(f.id)} aria-current={f.id === props.here ? "page" : undefined}>
            {f.name}
          </button>
        </span>
      ))}
    </nav>
  );
}

/** The folders a folder may move to: any but itself and those in it. */
function movesFor(folders: Folder[], moving: Folder): Folder[] {
  const inside = (f: Folder): boolean => {
    for (let at: Folder | undefined = f; at; at = folders.find((o) => o.id === at?.parent)) if (at.id === moving.id) return true;
    return false;
  };
  return folders.filter((f) => !inside(f));
}

function FolderRow(props: { folder: Folder; organised: Organised; onGo: (id: string) => void; onChanged: () => void; setTrouble: Trouble }) {
  const f = props.folder;
  const [doing, setDoing] = useState<"" | "rename" | "move" | "delete">("");
  const [name, setName] = useState(f.name);
  const [to, setTo] = useState(f.parent ?? "");
  const done = async (work: () => Promise<unknown>) => {
    try {
      await work();
      setDoing("");
      props.onChanged();
    } catch (e) {
      props.setTrouble(said(e, "cannot change the folder"));
    }
  };
  const count = `${f.workflows} workflow${f.workflows === 1 ? "" : "s"}${f.folders ? `, ${f.folders} folder${f.folders === 1 ? "" : "s"}` : ""}`;
  return (
    <li className="folder-row">
      <button className="folder-open" onClick={() => props.onGo(f.id)} title={f.path}>
        <Sym name="folder" />
        <span className="wf-name">{f.name}</span>
        <span className="wf-meta">{count}</span>
      </button>
      {props.organised.change && doing === "" && (
        <span className="folder-tools">
          <button className="quiet small" onClick={() => setDoing("rename")} aria-label={`Rename ${f.name}`}>
            <Sym name="pencil" />
          </button>
          <button className="quiet small" onClick={() => setDoing("move")} aria-label={`Move ${f.name}`}>
            <Sym name="arrow" />
          </button>
          <button className="quiet small" onClick={() => setDoing("delete")} aria-label={`Delete ${f.name}`}>
            <Sym name="trash" />
          </button>
        </span>
      )}
      {doing === "rename" && (
        <form className="folder-form" onSubmit={(e) => (e.preventDefault(), done(() => organiseApi.renameFolder(f.id, name)))}>
          <input aria-label="New name" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} autoFocus />
          <button type="submit" disabled={!name.trim() || name.includes("/")}>Rename</button>
          <button type="button" className="quiet" onClick={() => setDoing("")}>Cancel</button>
        </form>
      )}
      {doing === "move" && (
        <form className="folder-form" onSubmit={(e) => (e.preventDefault(), done(() => organiseApi.moveFolder(f.id, to || null)))}>
          <select aria-label="Move into" value={to} onChange={(e) => setTo(e.target.value)}>
            <option value="">The top</option>
            {movesFor(props.organised.folders, f).map((o) => (
              <option key={o.id} value={o.id}>
                {o.path}
              </option>
            ))}
          </select>
          <button type="submit">Move</button>
          <button type="button" className="quiet" onClick={() => setDoing("")}>Cancel</button>
        </form>
      )}
      {doing === "delete" && (
        <span className="folder-form">
          <span className="hint">Delete {f.name}? What is in it goes up a level.</span>
          <button className="danger" onClick={() => done(() => organiseApi.removeFolder(f.id))}>Delete</button>
          <button className="quiet" onClick={() => setDoing("")}>Keep</button>
        </span>
      )}
    </li>
  );
}

/** The folders in `here`, and a new one made in it. */
export function FolderList(props: { organised: Organised; here: string | null; onGo: (id: string | null) => void; onChanged: () => void; setTrouble: Trouble }) {
  const inner = props.organised.folders.filter((f) => f.parent === props.here);
  if (inner.length === 0) return null;
  return (
    <ul className="folder-list" aria-label="Folders here">
      {inner.map((f) => (
        <FolderRow key={f.id} folder={f} organised={props.organised} onGo={props.onGo} onChanged={props.onChanged} setTrouble={props.setTrouble} />
      ))}
    </ul>
  );
}

/** A button that opens a small form for a new folder in `here`. */
export function NewFolder(props: { organised: Organised; here: string | null; onMade: () => void; setTrouble: Trouble }) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const here = props.organised.folders.find((f) => f.id === props.here);
  if (!props.organised.change) return null;
  if (here && here.depth >= props.organised.limits.depth) return null;
  if (!open)
    return (
      <button className="quiet" onClick={() => setOpen(true)}>
        <Sym name="folder" />
        New folder
      </button>
    );
  const make = async () => {
    try {
      await organiseApi.addFolder(name, props.here);
      setOpen(false);
      setName("");
      props.onMade();
    } catch (e) {
      props.setTrouble(said(e, "cannot make the folder"));
    }
  };
  return (
    <form className="folder-form" onSubmit={(e) => (e.preventDefault(), make())}>
      <input aria-label="Folder name" placeholder="Folder name" value={name} maxLength={80} onChange={(e) => setName(e.target.value)} autoFocus />
      <button type="submit" disabled={!name.trim() || name.includes("/")}>Make</button>
      <button type="button" className="quiet" onClick={() => setOpen(false)}>Cancel</button>
    </form>
  );
}

/** The workspace's tags, each a filter: the list shows workflows with every tag chosen. */
export function TagFilter(props: { organised: Organised; chosen: string[]; onChange: (tags: string[]) => void }) {
  const tags = props.organised.tags.filter((t) => t.workflows > 0);
  if (tags.length === 0) return null;
  const on = (tag: string) => props.chosen.some((c) => c.toLowerCase() === tag.toLowerCase());
  return (
    <div className="filters tag-filter" role="group" aria-label="Tags">
      {tags.map((t) => (
        <button
          key={t.tag}
          className={on(t.tag) ? "filter here" : "filter"}
          aria-pressed={on(t.tag)}
          onClick={() => props.onChange(on(t.tag) ? props.chosen.filter((c) => c.toLowerCase() !== t.tag.toLowerCase()) : [...props.chosen, t.tag])}
        >
          <Sym name="tag" size={12} />
          {t.tag} <span className="count">{t.workflows}</span>
        </button>
      ))}
    </div>
  );
}

/** A workflow's tags, small, under its name. */
export function TagChips(props: { tags?: string[] }) {
  if (!props.tags?.length) return null;
  return (
    <span className="tag-chips">
      {props.tags.map((t) => (
        <span key={t} className="tag-chip">
          {t}
        </span>
      ))}
    </span>
  );
}

/** A workflow's folder and tags, changed together. */
export function PlaceEditor(props: {
  workflow: { id: string; name: string; folder?: string | null; tags?: string[] };
  organised: Organised;
  onDone: () => void;
  onCancel: () => void;
  setTrouble: Trouble;
}) {
  const [folder, setFolder] = useState(props.workflow.folder ?? "");
  const [text, setText] = useState((props.workflow.tags ?? []).join(", "));
  const tags = tagsFrom(text);
  const wrong = tags.map(tagProblem).find(Boolean) ?? (tags.length > props.organised.limits.tags ? `at most ${props.organised.limits.tags} tags` : "");
  const save = async () => {
    try {
      if ((props.workflow.folder ?? "") !== folder) await organiseApi.moveWorkflow(props.workflow.id, folder || null);
      await organiseApi.tagWorkflow(props.workflow.id, tags);
      props.onDone();
    } catch (e) {
      props.setTrouble(said(e, "cannot change it"));
    }
  };
  return (
    <form className="place-editor" aria-label={`Folder and tags of ${props.workflow.name}`} onSubmit={(e) => (e.preventDefault(), save())}>
      <label>
        Folder
        <select value={folder} onChange={(e) => setFolder(e.target.value)}>
          <option value="">No folder</option>
          {props.organised.folders.map((f) => (
            <option key={f.id} value={f.id}>
              {f.path}
            </option>
          ))}
        </select>
      </label>
      <label>
        Tags
        <input value={text} placeholder="billing, clients" onChange={(e) => setText(e.target.value)} list="known-tags" />
        <datalist id="known-tags">
          {props.organised.tags.map((t) => (
            <option key={t.tag} value={t.tag} />
          ))}
        </datalist>
      </label>
      {wrong && <span className="error">{wrong}</span>}
      <span className="place-buttons">
        <button type="submit" disabled={Boolean(wrong)}>
          Save
        </button>
        <button type="button" className="quiet" onClick={props.onCancel}>
          Cancel
        </button>
      </span>
    </form>
  );
}

/** A credential's tags, shown, and changed by an editor in place. */
export function CredentialTags(props: { name: string; tags?: string[]; canEdit: boolean; onChanged: () => void; setTrouble: Trouble }) {
  const [open, setOpen] = useState(false);
  const [text, setText] = useState((props.tags ?? []).join(", "));
  if (!open)
    return (
      <span className="credential-tags">
        <TagChips tags={props.tags} />
        {props.canEdit && (
          <button className="quiet small" onClick={() => setOpen(true)} aria-label={`Tags of ${props.name}`} title="Tags">
            <Sym name="tag" size={12} />
          </button>
        )}
      </span>
    );
  const tags = tagsFrom(text);
  const wrong = tags.map(tagProblem).find(Boolean) ?? "";
  const save = async () => {
    try {
      await organiseApi.tagCredential(props.name, tags);
      setOpen(false);
      props.onChanged();
    } catch (e) {
      props.setTrouble(said(e, "cannot change its tags"));
    }
  };
  return (
    <form className="folder-form" onSubmit={(e) => (e.preventDefault(), save())}>
      <input aria-label={`Tags of ${props.name}`} value={text} placeholder="billing, clients" onChange={(e) => setText(e.target.value)} autoFocus />
      <button type="submit" disabled={Boolean(wrong)}>Save</button>
      <button type="button" className="quiet" onClick={() => setOpen(false)}>Cancel</button>
      {wrong && <span className="error">{wrong}</span>}
    </form>
  );
}
