// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Notes and groups drawn on the canvas, and the window that writes them. A note sits beside the diagram, level with
// its step; a group is a frame around its steps with its name on top. Clicking one opens it to change or remove.

import { type NodeProps, type Node } from "@xyflow/react";
import { useState } from "react";
import type { Definition } from "../api";
import { Popup } from "./Popup";
import { COLOURS, type CanvasGroup, type CanvasNote, type Colour, groupsOf, notesOf, notesProblem, type Placed } from "./notes";
import "./notes.css";

type NoteData = { note: CanvasNote; index: number; onOpen: (what: Opened) => void };
type GroupData = { group: CanvasGroup; index: number; onOpen: (what: Opened) => void };
export type Opened = { kind: "note" | "group"; index: number | null };

export function NoteNode(props: NodeProps<Node<NoteData>>) {
  const { note, index, onOpen } = props.data;
  return (
    <button className={`canvas-note colour-${note.colour ?? "yellow"}`} onClick={() => onOpen({ kind: "note", index })} aria-label={`Note: ${note.text}`}>
      {note.step && <span className="note-step">{note.step}</span>}
      <span className="note-text">{note.text}</span>
    </button>
  );
}

export function GroupFrame(props: NodeProps<Node<GroupData>>) {
  const { group, index, onOpen } = props.data;
  return (
    <div className={`canvas-group colour-${group.colour ?? "blue"}`}>
      <button className="group-name nodrag" onClick={() => onOpen({ kind: "group", index })} aria-label={`Group: ${group.name}`}>
        {group.name}
      </button>
    </div>
  );
}

export const noteNodeTypes = { note: NoteNode, "group-frame": GroupFrame };

/** The canvas's nodes for the notes and groups placed. */
export function noteNodes(placed: Placed[], onOpen: (what: Opened) => void): Node[] {
  return placed.map((p) => {
    const base = { position: { x: p.x, y: p.y }, draggable: false, connectable: false, style: { width: p.width, height: p.height } };
    return p.kind === "note"
      ? { ...base, id: `note-${p.index}`, type: "note", data: { note: p.note, index: p.index, onOpen } }
      : { ...base, id: `group-${p.index}`, type: "group-frame", data: { group: p.group, index: p.index, onOpen }, selectable: false, zIndex: -2 };
  });
}

/** The buttons over the canvas that add a note or a group. */
export function NoteButtons(props: { onOpen: (what: Opened) => void; hasSteps: boolean }) {
  return (
    <div className="note-buttons" role="toolbar" aria-label="Notes and groups">
      <button className="small canvas-tool tool-note" onClick={() => props.onOpen({ kind: "note", index: null })}>
        Add a note
      </button>
      {props.hasSteps && (
        <button className="small canvas-tool tool-group" onClick={() => props.onOpen({ kind: "group", index: null })}>
          Group steps
        </button>
      )}
    </div>
  );
}

function ColourPick(props: { value: Colour; onChange: (c: Colour) => void }) {
  return (
    <span className="colour-pick" role="radiogroup" aria-label="Colour">
      {COLOURS.map((c) => (
        <label key={c} className={`swatch colour-${c}`} title={c}>
          <input type="radio" name="colour" checked={props.value === c} onChange={() => props.onChange(c)} aria-label={c} />
        </label>
      ))}
    </span>
  );
}

/** The window that writes a note or a group, changes one, or removes it: the definition changed, to be saved. */
export function NoteWindow(props: { opened: Opened; definition: Definition; stepNames: string[]; onChange: (d: Definition) => void; onClose: () => void }) {
  const notes = notesOf(props.definition);
  const groups = groupsOf(props.definition);
  const isNote = props.opened.kind === "note";
  const at = props.opened.index;
  const [note, setNote] = useState<CanvasNote>(isNote && at !== null ? notes[at]! : { text: "" });
  const [group, setGroup] = useState<CanvasGroup>(!isNote && at !== null ? groups[at]! : { name: "", steps: [] });
  const next = (): Definition => {
    const tidy = <T,>(list: T[]) => (list.length ? list : undefined);
    if (isNote) {
      const item: CanvasNote = { text: note.text.trim(), ...(note.step ? { step: note.step } : {}), ...(note.colour && note.colour !== "yellow" ? { colour: note.colour } : {}) };
      const list = at === null ? [...notes, item] : notes.map((n, i) => (i === at ? item : n));
      return { ...props.definition, notes: tidy(list) };
    }
    const item: CanvasGroup = { name: group.name.trim(), steps: group.steps, ...(group.colour && group.colour !== "blue" ? { colour: group.colour } : {}) };
    const list = at === null ? [...groups, item] : groups.map((g, i) => (i === at ? item : g));
    return { ...props.definition, groups: tidy(list) };
  };
  const remove = () => {
    if (at === null) return props.onClose();
    const d = isNote
      ? { ...props.definition, notes: notes.filter((_, i) => i !== at) }
      : { ...props.definition, groups: groups.filter((_, i) => i !== at) };
    if (d.notes?.length === 0) delete d.notes;
    if (d.groups?.length === 0) delete d.groups;
    props.onChange(d);
    props.onClose();
  };
  const wrong = notesProblem(next(), props.stepNames);
  const title = isNote ? (at === null ? "A new note" : "Note") : at === null ? "A new group" : "Group";
  const footer = (
    <>
      {wrong && <span className="error">{wrong}</span>}
      {at !== null && (
        <button className="quiet danger-quiet" onClick={remove}>
          Remove
        </button>
      )}
      <button
        disabled={Boolean(wrong)}
        onClick={() => {
          props.onChange(next());
          props.onClose();
        }}
      >
        Done
      </button>
    </>
  );
  return (
    <Popup label={title} title={<h3>{title}</h3>} onClose={props.onClose} footer={footer}>
      <p className="hint">Kept with the workflow when it is saved; a run never reads it.</p>
      {isNote ? (
        <div className="note-form">
          <label>
            Note
            <textarea rows={4} maxLength={2000} value={note.text} onChange={(e) => setNote({ ...note, text: e.target.value })} autoFocus />
          </label>
          <label>
            Beside
            <select value={note.step ?? ""} onChange={(e) => setNote({ ...note, step: e.target.value || undefined })}>
              <option value="">What starts the workflow</option>
              {props.stepNames.map((s) => (
                <option key={s} value={s}>
                  {s}
                </option>
              ))}
            </select>
          </label>
          <ColourPick value={note.colour ?? "yellow"} onChange={(colour) => setNote({ ...note, colour })} />
        </div>
      ) : (
        <div className="note-form">
          <label>
            Name
            <input maxLength={80} value={group.name} onChange={(e) => setGroup({ ...group, name: e.target.value })} autoFocus />
          </label>
          <fieldset className="group-steps">
            <legend>Steps in it</legend>
            {props.stepNames.map((s) => (
              <label key={s}>
                <input
                  type="checkbox"
                  checked={group.steps.includes(s)}
                  onChange={(e) => setGroup({ ...group, steps: e.target.checked ? [...group.steps, s] : group.steps.filter((x) => x !== s) })}
                />
                {s}
              </label>
            ))}
          </fieldset>
          <ColourPick value={group.colour ?? "blue"} onChange={(colour) => setGroup({ ...group, colour })} />
        </div>
      )}
    </Popup>
  );
}
