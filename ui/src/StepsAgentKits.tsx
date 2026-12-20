// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// An agent's tools beside its steps: a place to think (a notepad, its notes kept in the record), the tools of MCP
// servers, each server's listed when the run starts - all of them, or only those included, or all but those excluded -
// and devices on Device Connect, listed and called (the functions that only read, and those named).

import { CredentialPicker, Text } from "./Steps";

type Fields = Record<string, unknown>;

/** Whether one of an agent's tools is one of these, not a step's. */
export function isKit(tool: unknown): boolean {
  if (tool === "think") return true;
  return !!tool && typeof tool === "object" && ("think" in tool || "mcp_server" in tool || "device_connect" in tool);
}

/** Whether the agent has tools that are not its steps' yet are named in allow and approve: an MCP server's (known when
 * the run starts), or the device tools (list_devices, call_device). */
export function hasServer(tools: unknown[]): boolean {
  return tools.some((t) => !!t && typeof t === "object" && ("mcp_server" in t || "device_connect" in t));
}

const names = (v: unknown) => (Array.isArray(v) ? v.map(String).join(", ") : "");
const list = (text: string) =>
  text
    .split(",")
    .map((n) => n.trim())
    .filter(Boolean);

export function AgentKits({ kits, onChange }: { kits: unknown[]; onChange: (next: unknown[]) => void }) {
  // The think tool as it is written - named otherwise, perhaps - or as a word.
  const thought = kits.find((k) => k === "think" || (!!k && typeof k === "object" && "think" in k));
  const thinks = thought !== undefined;
  const servers = kits.filter((k) => !!k && typeof k === "object" && "mcp_server" in k) as { mcp_server: Fields }[];
  const devices = kits.filter((k) => !!k && typeof k === "object" && "device_connect" in k) as { device_connect: Fields }[];
  const write = (think: boolean, next: { mcp_server: Fields }[], nextDevices = devices) =>
    onChange([...(think ? [thought ?? "think"] : []), ...next, ...nextDevices]);
  const setDevices = (i: number, name: string, value: unknown) => {
    const next: Fields = { ...devices[i]!.device_connect, [name]: value };
    if (value === undefined) delete next[name];
    write(thinks, servers, devices.map((d, j) => (j === i ? { device_connect: next } : d)));
  };
  const setServer = (i: number, server: Fields) => write(thinks, servers.map((s, j) => (j === i ? { mcp_server: server } : s)));
  return (
    <>
      <label className="check">
        <input type="checkbox" checked={thinks} onChange={(e) => write(e.target.checked, servers)} />
        A place to think: a notepad the model writes notes in before it acts, kept in the record
      </label>
      <p className="field-label">MCP servers</p>
      <ol className="tools-list">
        {servers.map(({ mcp_server: s }, i) => {
          const only = Array.isArray(s.include);
          const set = (name: string, value: unknown) => {
            const next: Fields = { ...s, [name]: value };
            if (value === undefined) delete next[name];
            setServer(i, next);
          };
          return (
            <li className="tool" key={i}>
              <div className="row">
                <Text label="Server address" value={String(s.url ?? "")} onChange={(v) => set("url", v)} placeholder="https://tools.example.com/mcp" wide />
                <button className="icon-button remove" title="Remove the server" aria-label="Remove the server" onClick={() => write(thinks, servers.filter((_, j) => j !== i))}>
                  ✕
                </button>
              </div>
              <div className="row">
                <CredentialPicker kind="mcp" value={String(s.credential ?? "")} onChange={(v) => set("credential", v || undefined)} optional />
                <label className="narrow">
                  Its tools
                  <select
                    aria-label="Which of its tools"
                    value={only ? "include" : "exclude"}
                    onChange={(e) => {
                      const kept = list(names(s.include ?? s.exclude));
                      const next: Fields = { ...s };
                      delete next.include;
                      delete next.exclude;
                      if (kept.length || e.target.value === "include") next[e.target.value] = kept;
                      setServer(i, next);
                    }}
                  >
                    <option value="exclude">all, but those named</option>
                    <option value="include">only those named</option>
                  </select>
                </label>
                <Text
                  label={only ? "Only these" : "All but these"}
                  value={names(only ? s.include : s.exclude)}
                  onChange={(v) => set(only ? "include" : "exclude", list(v).length || only ? list(v) : undefined)}
                  placeholder="the server's names, with commas"
                  wide
                />
              </div>
            </li>
          );
        })}
      </ol>
      <button className="quiet add-row" onClick={() => write(thinks, [...servers, { mcp_server: { url: "" } }])}>
        + An MCP server's tools
      </button>
      <p className="field-label">Devices on Device Connect</p>
      <ol className="tools-list">
        {devices.map(({ device_connect: d }, i) => (
          <li className="tool" key={i}>
            <div className="row">
              <CredentialPicker kind="device_connect" value={String(d.credential ?? "")} onChange={(v) => setDevices(i, "credential", v)} />
              <button className="icon-button remove" title="Remove the devices" aria-label="Remove the devices" onClick={() => write(thinks, servers, devices.filter((_, j) => j !== i))}>
                ✕
              </button>
            </div>
            <div className="row">
              <Text label="Devices" value={names(d.devices)} onChange={(v) => setDevices(i, "devices", list(v).length ? list(v) : undefined)} placeholder="every device; or ids, and the start of ids then * (arm-*)" wide />
            </div>
            <div className="row">
              <Text label="Functions it may call beyond reading" value={names(d.functions)} onChange={(v) => setDevices(i, "functions", list(v).length ? list(v) : undefined)} placeholder="move_to, home" wide />
            </div>
            {d.limits !== undefined && <p className="hint">Limits: as the workflow's file writes them, kept as they are.</p>}
          </li>
        ))}
      </ol>
      {devices.length === 0 && (
        <button className="quiet add-row" onClick={() => write(thinks, servers, [{ device_connect: { credential: "" } }])}>
          + Devices on Device Connect
        </button>
      )}
    </>
  );
}
