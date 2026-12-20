// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Devices on Device Connect in the builder: the device_connect step - one function called on one device, its
// parameters one field each, text with formulas in {{ }} from the run - and the device_connect trigger, a run for
// each event. Devices, functions and events are picked from the registry's list, asked with the nats credential as a
// run asks; or typed, where there is no registry.

import { useState } from "react";
import { api, type DeviceInfo } from "./api";
import { CredentialPicker, JsonField, Text } from "./Steps";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;

/** A new device step: the credential, the device and the function chosen next. */
export function freshDevice(name: string) {
  return { name, device_connect: { credential: "", device: "", function: "" } };
}

/** The registry's devices, asked on a click. */
function useRegistry(credential: string) {
  const [devices, setDevices] = useState<DeviceInfo[] | null>(null);
  const [asking, setAsking] = useState(false);
  const [trouble, setTrouble] = useState("");
  const ask = async () => {
    setAsking(true);
    setTrouble("");
    try {
      setDevices((await api.devices(credential)).devices);
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot list the devices");
    } finally {
      setAsking(false);
    }
  };
  return { devices, asking, trouble, ask };
}

/** The parameters a function's schema names: each with its type and whether it is needed. */
function parametersOf(schema: Record<string, unknown> | undefined) {
  const s = schema as { properties?: Record<string, { type?: string; description?: string }>; required?: string[] } | undefined;
  return Object.entries(s?.properties ?? {}).map(([name, p]) => ({
    name,
    type: String(p?.type ?? "string"),
    required: s?.required?.includes(name) ?? false,
    description: String(p?.description ?? ""),
  }));
}

function ListButton(props: { what: string; disabled: boolean; asking: boolean; ask: () => void }) {
  return (
    <button type="button" className="link" aria-label={`List the ${props.what}`} disabled={props.disabled || props.asking} onClick={props.ask}>
      {props.asking ? "asking…" : `list the ${props.what}`}
    </button>
  );
}

export function DeviceBody({ fields, set }: { fields: Fields; set: Put }) {
  const credential = String(fields.credential ?? "");
  const device = String(fields.device ?? "");
  const fn = String(fields.function ?? "");
  const params = (fields.params && typeof fields.params === "object" ? fields.params : {}) as Record<string, unknown>;
  const { devices, asking, trouble, ask } = useRegistry(credential);
  const chosen = devices?.find((d) => d.device_id === device);
  const info = chosen?.functions.find((f) => f.name === fn);
  const named = parametersOf(info?.parameters);
  return (
    <>
      <div className="row top">
        <CredentialPicker kind="device_connect" value={credential} onChange={(v) => set("credential", v)} />
        <label>
          <span className="field-label">
            Device
            <ListButton what="devices" disabled={!credential} asking={asking} ask={ask} />
          </span>
          {devices && devices.length > 0 ? (
            <select aria-label="Device" value={device} onChange={(e) => set("device", e.target.value)}>
              <option value="">choose a device</option>
              {device && !chosen && <option value={device}>{device}</option>}
              {devices.map((d) => (
                <option key={d.device_id} value={d.device_id} title={d.description ?? undefined}>
                  {[d.device_id, d.device_type, d.location, d.online === false ? "offline" : null].filter(Boolean).join(" · ")}
                </option>
              ))}
            </select>
          ) : (
            <input aria-label="Device" className="code" value={device} placeholder="arm-1, or {{ item.device_id }}" onChange={(e) => set("device", e.target.value)} spellCheck={false} />
          )}
        </label>
        <label>
          Function
          {chosen ? (
            <select aria-label="Function" value={fn} onChange={(e) => set("function", e.target.value)}>
              <option value="">choose a function</option>
              {fn && !info && <option value={fn}>{fn}</option>}
              {chosen.functions.map((f) => (
                <option key={f.name} value={f.name} title={f.description}>
                  {f.only_reads ? `${f.name} (only reads)` : f.name}
                </option>
              ))}
            </select>
          ) : (
            <input aria-label="Function" className="code" value={fn} placeholder="read_temperature" onChange={(e) => set("function", e.target.value)} spellCheck={false} />
          )}
        </label>
      </div>
      {trouble && <p className="error">{trouble}</p>}
      {devices && devices.length === 0 && <p className="hint">The registry lists no devices: type the device&apos;s id.</p>}
      {info?.description && <p className="hint">{info.description}</p>}
      {info && !info.only_reads && (
        <p className="hint">
          {fn} changes the device: put an approval step before this one. A preview shows the call without making it.
        </p>
      )}
      {named.length > 0 ? (
        named.map((p) => (
          <Text
            key={p.name}
            label={`${p.name}${p.required ? "" : " (optional)"}${p.description ? ` - ${p.description}` : ""}`}
            value={typeof params[p.name] === "string" ? String(params[p.name]) : params[p.name] === undefined ? "" : JSON.stringify(params[p.name])}
            placeholder={p.type === "string" ? "text, with formulas in {{ }}" : `a ${p.type}, or a formula`}
            onChange={(v) => {
              const next = { ...params };
              if (v === "") delete next[p.name];
              else if (p.type !== "string" && /^-?\d+(\.\d+)?$|^(true|false)$/.test(v)) next[p.name] = JSON.parse(v);
              else next[p.name] = v;
              set("params", Object.keys(next).length ? next : undefined);
            }}
          />
        ))
      ) : fn && !info ? (
        <JsonField key={fn} label="Parameters" value={fields.params ?? {}} onChange={(v) => set("params", v)} />
      ) : null}
      <div className="row">
        <label className="narrow">
          Time limit
          <input className="code" placeholder="10s" value={String(fields.timeout ?? "")} onChange={(e) => set("timeout", e.target.value || undefined)} />
        </label>
      </div>
      <p className="hint">
        The device&apos;s answer is steps.&lt;this step&gt;.result. A function that does not only read is called only when it is written here, never from a
        formula. Limits on the parameters are written in the workflow&apos;s file; the studio keeps them as they are.
      </p>
    </>
  );
}

/** Names written with commas, as a list; none: left out. */
function listOf(text: string): string[] | undefined {
  const names = text
    .split(",")
    .map((n) => n.trim())
    .filter(Boolean);
  return names.length ? names : undefined;
}

export function DeviceTrigger(props: { settings: Fields; onChange: (s: Fields) => void }) {
  const s = props.settings;
  const set = (k: string, v: unknown) => props.onChange({ ...s, [k]: v });
  const credential = String(s.credential ?? "");
  const { devices, asking, trouble, ask } = useRegistry(credential);
  const written = (k: string) => (Array.isArray(s[k]) ? (s[k] as unknown[]).map(String).join(", ") : "");
  const events = [...new Set((devices ?? []).flatMap((d) => d.events))];
  return (
    <div className="tg-section">
      <div className="row">
        <CredentialPicker kind="device_connect" value={credential} onChange={(v) => set("credential", v)} />
        <ListButton what="devices" disabled={!credential} asking={asking} ask={ask} />
      </div>
      <div className="row">
        <Text label="Devices (empty: every device)" value={written("devices")} onChange={(v) => set("devices", listOf(v))} placeholder="incubator-*, freezer-1" />
        <Text label="Events (empty: every event)" value={written("events")} onChange={(v) => set("events", listOf(v))} placeholder="temperature_alarm" />
      </div>
      {trouble && <p className="error">{trouble}</p>}
      {devices && (
        <p className="hint">
          {devices.length ? `Devices: ${devices.map((d) => d.device_id).join(", ")}.` : "The registry lists no devices."}
          {events.length > 0 && ` Events they send: ${events.join(", ")}.`}
        </p>
      )}
      <p className="tg-note">
        A run for each event: <code>value</code> is what it carries, <code>trigger.device</code> and <code>trigger.event</code> which device sent which. Every
        node listens and each event runs once; an event sent while no node listens is not seen.
      </p>
    </div>
  );
}
