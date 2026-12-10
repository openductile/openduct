// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A code step that runs on this machine's own Python or Node.js: where it runs (built in, or this machine's
// interpreter and its version), the packages it uses - each at one version, added and removed here - and where they
// stand: installed (with what the lock holds), being installed, or why they could not be, in plain words.

import { useEffect, useState } from "react";
import { call } from "./api";

type Fields = Record<string, unknown>;

/** One interpreter as `GET /api/runtimes` gives it. */
export type Interpreter = {
  state: "ready" | "missing" | "off";
  version?: string;
  path?: string;
  message?: string;
  npm?: boolean;
  /** Whether a step is kept away from OpenDuct's files; when not (the admin allowed it), what that means. */
  confined?: boolean;
  warning?: string;
};
export type Interpreters = { python: Interpreter; node: Interpreter };

/** Where a step's packages stand (`POST /api/packages`). */
export type PackagesState = {
  state: "ready" | "installing" | "failed" | "not_installed";
  message?: string;
  size?: number;
  locked?: { name: string; version: string; hash: string }[];
};

/** The runtime a step of `kind` runs on, besides the built-in one. */
export const runtimeOf = (kind: string) => (kind === "javascript" ? "node" : "python");
const shownName = (runtime: string) => (runtime === "node" ? "Node.js" : "Python");
const pin = (runtime: string) => (runtime === "node" ? "@" : "==");

/** A package as written (`requests==2.32.3`, `@scope/x@1.0.0`), as a name and a version. */
export function splitPackage(runtime: string, written: string): { name: string; version: string } {
  if (runtime === "node") {
    const at = written.lastIndexOf("@");
    return at > 0 ? { name: written.slice(0, at), version: written.slice(at + 1) } : { name: written, version: "" };
  }
  const at = written.indexOf("==");
  return at >= 0 ? { name: written.slice(0, at), version: written.slice(at + 2) } : { name: written, version: "" };
}

export function joinPackage(runtime: string, name: string, version: string): string {
  return version ? `${name.trim()}${pin(runtime)}${version.trim()}` : name.trim();
}

function sizeShown(bytes?: number): string {
  if (!bytes) return "";
  return bytes >= 1024 * 1024 ? `${Math.round(bytes / (1024 * 1024))} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;
}

function Status(props: { runtime: string; packages: string[] }) {
  const [state, setState] = useState<PackagesState | null>(null);
  const [error, setError] = useState("");
  const key = JSON.stringify(props.packages);
  const ask = (install: boolean) =>
    call<PackagesState>("POST", "/api/packages", { runtime: props.runtime, packages: props.packages, install })
      .then((s) => {
        setState(s);
        setError("");
      })
      .catch((e: Error) => setError(e.message));
  useEffect(() => {
    if (props.packages.length === 0) return;
    void ask(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.runtime, key]);
  useEffect(() => {
    if (state?.state !== "installing") return;
    const again = setTimeout(() => void ask(false), 2000);
    return () => clearTimeout(again);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [state]);
  if (props.packages.length === 0) return null;
  if (error) return <p className="error">{error}</p>;
  if (!state) return null;
  const again = (
    <button type="button" className="link" onClick={() => void ask(true)}>
      {state.state === "ready" ? "Install again" : "Install now"}
    </button>
  );
  switch (state.state) {
    case "ready":
      return (
        <div className="packages-state">
          <p className="ok">
            Installed on this machine{state.size ? ` (${sizeShown(state.size)})` : ""}. {again}
          </p>
          <details>
            <summary>What the lock holds ({state.locked?.length ?? 0} packages, each with its file's hash)</summary>
            <ul className="locked">
              {(state.locked ?? []).map((l) => (
                <li key={`${l.name}@${l.version}`}>
                  <code>{l.name}</code> {l.version}
                </li>
              ))}
            </ul>
          </details>
        </div>
      );
    case "installing":
      return <p className="hint">Installing the packages on this machine…</p>;
    case "failed":
      return (
        <p className="error">
          Could not install: {state.message} {again}
        </p>
      );
    default:
      return (
        <p className="hint">
          Not installed yet: they are installed when the workflow is saved. {again}
        </p>
      );
  }
}

function Packages(props: { runtime: string; packages: string[]; set: (packages: string[] | undefined) => void }) {
  const rows = props.packages.map((p) => splitPackage(props.runtime, p));
  const put = (next: { name: string; version: string }[]) => {
    const written = next.map((r) => joinPackage(props.runtime, r.name, r.version));
    props.set(written.length ? written : undefined);
  };
  const example = props.runtime === "node" ? { name: "dayjs", version: "1.11.13" } : { name: "requests", version: "2.32.3" };
  return (
    <fieldset className="packages">
      <legend>
        Packages <span className="hint">each at one exact version, from {props.runtime === "node" ? "npm" : "PyPI"} (or the index the admin set)</span>
      </legend>
      {rows.map((row, i) => (
        <div className="row" key={i}>
          <label>
            Package
            <input
              className="code"
              aria-label={`Package ${i + 1}`}
              placeholder={example.name}
              value={row.name}
              onChange={(e) => put(rows.map((r, j) => (j === i ? { ...r, name: e.target.value } : r)))}
            />
          </label>
          <label className="narrow">
            Version
            <input
              className="code"
              aria-label={`Version ${i + 1}`}
              placeholder={example.version}
              value={row.version}
              onChange={(e) => put(rows.map((r, j) => (j === i ? { ...r, version: e.target.value } : r)))}
            />
          </label>
          <button type="button" className="quiet danger-quiet" aria-label={`Remove package ${i + 1}`} onClick={() => put(rows.filter((_, j) => j !== i))}>
            Remove
          </button>
        </div>
      ))}
      <button type="button" className="link" onClick={() => put([...rows, { name: "", version: "" }])}>
        Add a package
      </button>
      <Status runtime={props.runtime} packages={props.packages.filter((p) => splitPackage(props.runtime, p).version)} />
    </fieldset>
  );
}

/** Where a code step runs, and - on this machine's interpreter - its packages, memory and test-run sample. */
export function ScriptRuntime(props: { kind: string; fields: Fields; change: (changes: Fields) => void }) {
  const put = (name: string, value: unknown) => props.change({ [name]: value });
  const [found, setFound] = useState<Interpreters | null>(null);
  useEffect(() => {
    call<Interpreters>("GET", "/api/runtimes")
      .then(setFound)
      .catch(() => undefined);
  }, []);
  const runtime = runtimeOf(props.kind);
  const on = props.fields.runtime === runtime;
  const here = found?.[runtime as "python" | "node"];
  const name = shownName(runtime);
  const packages = Array.isArray(props.fields.packages) ? props.fields.packages.map(String) : [];
  const choose = (value: string) =>
    props.change(value === runtime ? { runtime, state: undefined } : { runtime: undefined, packages: undefined, memory: undefined, sample: undefined });
  const sample = props.fields.sample === undefined ? "" : JSON.stringify(props.fields.sample, null, 2);
  return (
    <>
      <label className="narrow">
        Runs on
        <select value={on ? runtime : "built-in"} onChange={(e) => choose(e.target.value)}>
          <option value="built-in">Built in: no files, network or packages</option>
          <option value={runtime} disabled={!on && here?.state !== "ready"}>
            This machine's {name}
            {here?.state === "ready" && here.version ? ` ${here.version}` : ""}: any package, and the network
          </option>
        </select>
      </label>
      {here && here.state !== "ready" && (
        <p className="tg-note">
          This machine's {name} cannot be chosen: {here.message}
        </p>
      )}
      {on && here?.state === "ready" && here.warning && (
        <p className="tg-note warn" role="alert">
          Warning: {here.warning}.
        </p>
      )}
      {on && runtime === "node" && here?.state === "ready" && here.npm === false && (
        <p className="tg-note">This machine has Node.js but no npm: packages cannot be installed until npm is.</p>
      )}
      {on && (
        <>
          <Packages runtime={runtime} packages={packages} set={(p) => put("packages", p)} />
          <div className="row">
            <label className="narrow">
              Memory <span className="hint">Linux; 1GB unless set</span>
              <input className="code" placeholder="1GB" value={String(props.fields.memory ?? "")} onChange={(e) => put("memory", e.target.value || undefined)} />
            </label>
          </div>
          <label>
            Sample result <span className="hint">what a test run gives instead of running it (JSON)</span>
            <textarea
              className="code"
              rows={3}
              defaultValue={sample}
              onBlur={(e) => {
                const text = e.target.value.trim();
                if (!text) return put("sample", undefined);
                try {
                  put("sample", JSON.parse(text));
                } catch {
                  put("sample", text);
                }
              }}
            />
          </label>
        </>
      )}
    </>
  );
}
