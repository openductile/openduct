// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Settings, Installation: where this installation keeps its work - the workspace folder, each folder in it with its
// size - the changes to its files that could not be taken in, its backups and how the last restore drill went; and
// whether it is a restore's test copy.

import { useEffect, useState } from "react";
import { api, type InstallationFolder } from "./api";

/** Bytes in words: 512 B, 48.0 KiB, 1.4 GiB. */
export function sizeWords(bytes: number): string {
  const units = ["B", "KiB", "MiB", "GiB", "TiB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${bytes} B` : `${value.toFixed(1)} ${units[unit]}`;
}

function Line(props: { name: string; about?: string; children: React.ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-name">
        <span>{props.name}</span>
        {props.about && <span className="hint">{props.about}</span>}
      </div>
      <div className="set-control">{props.children}</div>
    </div>
  );
}

export function WorkspaceFolderSettings() {
  const [folder, setFolder] = useState<InstallationFolder | null | undefined>(undefined);
  useEffect(() => {
    api
      .installationFolder()
      .then(setFolder)
      .catch(() => setFolder(null));
  }, []);
  if (folder === undefined) return <Line name="Workspace folder">…</Line>;
  if (folder === null) return null;
  const last = folder.backups.last;
  const drill = folder.backups.drill;
  const copy = folder.test_copy;
  return (
    <>
      {copy && (
        <Line name="Restore test copy" about="Every trigger paused, steps reaching nothing outside">
          <span className="set-value">
            Of {copy.backup}, made {copy.made}. To make it live: stop it, then <code>{copy.go_live}</code>
          </span>
        </Line>
      )}
      <Line
        name="Workspace folder"
        about={folder.workspace ? "Everything this installation keeps" : "A data directory: no workspace folder"}
      >
        <code className="set-path" title={folder.workspace ?? folder.parts.find((p) => p.name === "data")?.path}>
          {folder.workspace ?? folder.parts.find((p) => p.name === "data")?.path}
        </code>
      </Line>
      <div className="set-row set-folders" role="table" aria-label="What is in it">
        {folder.parts.map((p) => (
          <div key={p.name} role="row" className="set-folder">
            <span role="cell" className="set-topic">
              {p.name}
            </span>
            <span role="cell" className="hint">
              {p.there ? `${p.files} ${p.files === 1 ? "file" : "files"}, ${sizeWords(p.bytes)}` : "not made yet"}
            </span>
            <span role="cell" className="hint">
              {p.what}
            </span>
          </div>
        ))}
      </div>
      {folder.not_taken.length > 0 && (
        <Line name="Changes not taken in" about="Each file is left as it is until it is put right">
          <ul className="set-problems">
            {folder.not_taken.map((n) => (
              <li key={n.file}>
                <code>{n.file}</code>: {n.problem}
              </li>
            ))}
          </ul>
        </Line>
      )}
      <Line name="Backups" about="The key that opens credentials is never in a backup: keep a copy apart">
        <span className="set-value">
          {folder.backups.schedule ? `Made ${folder.backups.schedule}` : "Made by hand: openduct backup"}
          {last?.ok === true && ` · last ${last.at}, ${sizeWords(last.bytes ?? 0)}`}
          {last?.ok === false && ` · the last one FAILED at ${last.at}: ${last.error}`}
        </span>
      </Line>
      {drill && (
        <Line name="Restore drill" about="A backup put back beside this installation, started and checked">
          <span className="set-value">
            {drill.ok === true && `Passed at ${drill.at}: ${drill.backup} put back and checked`}
            {drill.ok === false && `FAILED at ${drill.at}: ${drill.failed}`}
            {drill.report && (
              <>
                {" · report "}
                <code>{drill.report}</code>
              </>
            )}
          </span>
        </Line>
      )}
    </>
  );
}
