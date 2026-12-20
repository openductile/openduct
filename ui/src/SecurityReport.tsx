// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The security report, for a workspace's admins (and the installation's, for every workspace and its settings):
// what is weaker than it could be, the worst first, each with what to do.

import { useState } from "react";
import { api, type SecurityReportResult } from "./api";
import "./securityReport.css";

export function SecurityReport(props: { workspace: string; installation: boolean }) {
  const [report, setReport] = useState<SecurityReportResult | null>(null);
  const [whole, setWhole] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const make = async () => {
    setBusy(true);
    setError("");
    try {
      setReport(await api.securityReport(whole));
    } catch (e) {
      setError(e instanceof Error ? e.message : "cannot make it");
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="security-report" key={props.workspace}>
      <span className="set-inline">
        <button type="button" disabled={busy} onClick={() => void make()}>
          {busy ? "Looking…" : report ? "Look again" : "Make the report"}
        </button>
        {props.installation && (
          <label className="switch-line">
            <input type="checkbox" checked={whole} onChange={(e) => setWhole(e.target.checked)} />
            Every workspace, and the installation&apos;s settings
          </label>
        )}
      </span>
      {error && <p className="error">{error}</p>}
      {report && (
        <>
          <p className="set-value">
            {report.findings.length === 0 ? "Nothing found." : `${report.high} high · ${report.medium} medium · ${report.low} low`}
          </p>
          <ul className="findings">
            {report.findings.map((f, i) => (
              <li key={`${f.code}:${f.workspace ?? ""}:${f.target.id ?? f.target.name ?? i}`} className={`finding finding-${f.severity}`}>
                <span className="finding-severity">{f.severity}</span>
                <span>
                  {f.text} <span className="hint">{f.fix}</span>
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}
