// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The picture step's form: the picture, its actions one after another (resize, crop, pad, turn, convert, a logo, a
// platform's preset, compress), its new name, and whether its metadata - where and when it was taken - is kept.

import { Expr, Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;
type Action = Record<string, unknown> | string;

export function freshPicture(name: string): Record<string, unknown> {
  return { name, picture: { file: "{{ value.photo }}", actions: [{ resize: { width: 1080 } }, { convert: "jpeg" }] } };
}

/** Each action: its key, what a person calls it, and what a new one holds. */
export const PICTURE_ACTIONS: { kind: string; label: string; start: () => unknown }[] = [
  { kind: "resize", label: "Resize", start: () => ({ width: 1080 }) },
  { kind: "crop", label: "Crop", start: () => "1:1" },
  { kind: "pad", label: "Pad to a shape", start: () => ({ ratio: "1:1", fill: "white" }) },
  { kind: "rotate", label: "Turn", start: () => 90 },
  { kind: "convert", label: "Convert", start: () => "jpeg" },
  { kind: "overlay", label: "Add a logo", start: () => ({ picture: "{{ steps.logo }}", at: "bottom_right", size: "20%" }) },
  { kind: "preset", label: "Fit a platform", start: () => "instagram" },
  { kind: "compress", label: "Compress", start: () => "1 MB" },
  { kind: "info", label: "Its details only", start: () => null },
  { kind: "strip_metadata", label: "Leave out its metadata only", start: () => null },
];

const FORMATS = ["jpeg", "png", "webp", "gif"];
const PRESETS = ["instagram", "bluesky", "x", "facebook", "linkedin"];
const CORNERS = ["bottom_right", "bottom_left", "top_right", "top_left", "center"];

function kindOf(action: Action): string {
  return typeof action === "string" ? action : (Object.keys(action)[0] ?? "resize");
}

/** A number typed in stays a number; anything else (a size with "%", a ratio) stays as typed. */
function typed(v: string): unknown {
  if (v.trim() === "") return undefined;
  return /^\d+(\.\d+)?$/.test(v.trim()) ? Number(v) : v;
}

/** What a picture step says on the canvas. */
export function pictureSummary(f: Fields | string): string {
  if (typeof f === "string") return "its details";
  const actions = Array.isArray(f.actions) ? (f.actions as Action[]) : [];
  if (!actions.length || actions.every((a) => kindOf(a) === "info")) return "its details";
  const said = actions.map((a) => {
    const kind = kindOf(a);
    const body = typeof a === "string" ? undefined : a[kind];
    if (kind === "convert") return `to ${typeof body === "string" ? body : String((body as Fields)?.format ?? "")}`;
    if (kind === "preset") return String(body);
    if (kind === "compress") return `under ${typeof body === "object" && body ? String((body as Fields).under ?? "") : String(body)}`;
    if (kind === "overlay") return "logo";
    return kind === "strip_metadata" ? "no metadata" : kind;
  });
  const text = said.join(", ");
  return text.length > 48 ? `${text.slice(0, 47)}…` : text;
}

/** One setting of an action that is a record. */
function Part(props: { label: string; body: Fields; name: string; put: (b: unknown) => void; placeholder?: string }) {
  return (
    <Text
      label={props.label}
      value={String(props.body[props.name] ?? "")}
      placeholder={props.placeholder}
      onChange={(v) => {
        const next = { ...props.body, [props.name]: typed(v) };
        if (next[props.name] === undefined) delete next[props.name];
        props.put(next);
      }}
    />
  );
}

function Choice(props: { label: string; value: string; options: string[]; onChange: (v: string) => void }) {
  return (
    <label className="narrow">
      {props.label}
      <select aria-label={props.label} value={props.value} onChange={(e) => props.onChange(e.target.value)}>
        {props.options.map((o) => (
          <option key={o}>{o}</option>
        ))}
      </select>
    </label>
  );
}

function ActionRow(props: { action: Action; onChange: (a: Action) => void; onRemove: () => void }) {
  const kind = kindOf(props.action);
  const body = typeof props.action === "string" ? undefined : props.action[kind];
  const put = (b: unknown) => props.onChange({ [kind]: b });
  const record = (typeof body === "object" && body !== null ? body : {}) as Fields;
  const plain = typeof body === "object" && body !== null ? "" : String(body ?? "");
  const choose = (next: string) => {
    const start = PICTURE_ACTIONS.find((a) => a.kind === next)?.start();
    props.onChange(start === null ? next : { [next]: start });
  };
  return (
    <div className="row">
      <label className="narrow">
        Action
        <select aria-label="Action" value={kind} onChange={(e) => choose(e.target.value)}>
          {PICTURE_ACTIONS.map((a) => (
            <option key={a.kind} value={a.kind}>
              {a.label}
            </option>
          ))}
        </select>
      </label>
      {kind === "resize" && (
        <>
          <Part label="Width" body={record} name="width" put={put} placeholder="any" />
          <Part label="Height" body={record} name="height" put={put} placeholder="any" />
          <Choice label="Fit" value={String(record.fit ?? "within")} options={["within", "fill", "exact"]} onChange={(v) => put({ ...record, fit: v === "within" ? undefined : v })} />
          <label className="check">
            <input type="checkbox" checked={record.enlarge === true} onChange={(e) => put({ ...record, enlarge: e.target.checked || undefined })} />
            may enlarge
          </label>
        </>
      )}
      {kind === "crop" &&
        (typeof body === "object" && body !== null && !("ratio" in record) ? (
          <>
            <Part label="Left" body={record} name="x" put={put} placeholder="0" />
            <Part label="Top" body={record} name="y" put={put} placeholder="0" />
            <Part label="Width" body={record} name="width" put={put} />
            <Part label="Height" body={record} name="height" put={put} />
          </>
        ) : (
          <Text label="Shape" value={plain || String(record.ratio ?? "")} onChange={(v) => put(v)} placeholder="1:1, or 4:5 to 1.91:1" />
        ))}
      {kind === "pad" && (
        <>
          <Part label="Shape" body={record} name="ratio" put={put} placeholder="1:1" />
          <Part label="Fill" body={record} name="fill" put={put} placeholder="white, #rrggbb or blur" />
        </>
      )}
      {kind === "rotate" && <Choice label="Clockwise" value={plain || "90"} options={["90", "180", "270"]} onChange={(v) => put(Number(v))} />}
      {kind === "convert" && (
        <>
          <Choice
            label="Format"
            value={plain || String(record.format ?? "jpeg")}
            options={FORMATS}
            onChange={(v) => put(v === "jpeg" && record.quality !== undefined ? { ...record, format: v } : v)}
          />
          {(plain || record.format) === "jpeg" && (
            <Text
              label="Quality"
              value={String(record.quality ?? "")}
              onChange={(v) => put(v ? { ...record, format: "jpeg", quality: typed(v) } : "jpeg")}
              placeholder="90"
            />
          )}
        </>
      )}
      {kind === "overlay" && (
        <>
          <Part label="Logo" body={record} name="picture" put={put} placeholder="{{ steps.logo }}" />
          <Choice label="At" value={String(record.at ?? "bottom_right")} options={CORNERS} onChange={(v) => put({ ...record, at: v })} />
          <Part label="Size" body={record} name="size" put={put} placeholder="20%" />
          <Part label="Margin" body={record} name="margin" put={put} placeholder="3%" />
          <Part label="Opacity" body={record} name="opacity" put={put} placeholder="1" />
        </>
      )}
      {kind === "preset" && <Choice label="Platform" value={plain || "instagram"} options={PRESETS} onChange={put} />}
      {kind === "compress" && (
        <Text
          label="At most"
          value={plain || String(record.under ?? "")}
          onChange={(v) => put(typeof body === "object" && body !== null ? { ...record, under: v } : v)}
          placeholder="1 MB"
        />
      )}
      <button type="button" className="icon-button remove" title="Remove the action" aria-label="Remove the action" onClick={props.onRemove}>
        ✕
      </button>
    </div>
  );
}

export function PictureBody(props: { fields: Fields; set: Put }) {
  const { fields, set } = props;
  const actions = (Array.isArray(fields.actions) ? fields.actions : []) as Action[];
  const setActions = (next: Action[]) => set("actions", next.length ? next : undefined);
  return (
    <>
      <Expr label="Picture" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} />
      {actions.map((action, i) => (
        <ActionRow key={i} action={action} onChange={(a) => setActions(actions.map((x, j) => (j === i ? a : x)))} onRemove={() => setActions(actions.filter((_, j) => j !== i))} />
      ))}
      <button type="button" className="quiet" onClick={() => setActions([...actions, { resize: { width: 1080 } }])}>
        Add an action
      </button>
      <div className="row">
        <Text label="New name" value={String(fields.name ?? "")} onChange={(v) => set("name", v || undefined)} placeholder="the same, its extension the new format's" />
      </div>
      <label className="check">
        <input type="checkbox" checked={fields.keep_metadata === true} onChange={(e) => set("keep_metadata", e.target.checked || undefined)} />
        Keep its metadata (where and when it was taken, the camera)
      </label>
      <p className="hint">
        JPEG, PNG, WebP and GIF. The actions are done in order; compress comes last. A picture is turned upright, and its metadata left out unless kept.
        Its result is the new file, with its width, height and format - with no actions, the picture's details.
      </p>
    </>
  );
}
