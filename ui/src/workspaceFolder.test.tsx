// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Settings, Installation, against a stand-in API: where the installation keeps its work, each folder's size, the
// changes not taken in, and its backups.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { WorkspaceFolderSettings, sizeWords } from "./WorkspaceFolder";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

function stand_in(status: number, body: unknown) {
  vi.stubGlobal("fetch", async () => new Response(JSON.stringify(body), { status }));
}

const FOLDER = {
  workspace: "/opt/openduct/workspace",
  parts: [
    { name: "workflows", path: "/opt/openduct/workspace/workflows", what: "one file a workflow", files: 3, bytes: 2048, there: true },
    { name: "backups", path: "/opt/openduct/workspace/backups", what: "what openduct backup writes here", files: 0, bytes: 0, there: false },
  ],
  not_taken: [{ file: "workflows/sales/orders.yaml", problem: "name: the workflow's name" }],
  backups: { schedule: "every 1d to /opt/openduct/workspace/backups, the newest 7 kept", last: { ok: true, at: "2026-12-13T21:35:01Z", bytes: 1_572_864 } },
};

describe("the workspace folder in Settings", () => {
  it("says where everything is, how big, what could not be taken in, and the backups", async () => {
    stand_in(200, FOLDER);
    render(<WorkspaceFolderSettings />);
    expect(await screen.findByText("/opt/openduct/workspace")).toBeTruthy();
    expect(screen.getByText("3 files, 2.0 KiB")).toBeTruthy();
    expect(screen.getByText("not made yet")).toBeTruthy();
    expect(screen.getByText("workflows/sales/orders.yaml")).toBeTruthy();
    const backups = screen.getByText(/Made every 1d/);
    expect(backups.textContent).toContain("last 2026-12-13T21:35:01Z, 1.5 MiB");
  });

  it("says how the last restore drill went, and when this is a restore's test copy", async () => {
    stand_in(200, {
      ...FOLDER,
      backups: {
        ...FOLDER.backups,
        drill: { ok: false, at: "2026-12-14T08:00:03Z", failed: "key: not the key", report: "/opt/openduct/workspace/backups/openduct-drill-20261214-080003Z.json" },
      },
      test_copy: { backup: "openduct-backup-20261213-213501Z.tar.gz", made: "2026-12-13T21:35:01Z", restored: "2026-12-14T09:00:00Z", go_live: "openduct go-live --workspace /opt/openduct/workspace-test-copy" },
    });
    render(<WorkspaceFolderSettings />);
    expect((await screen.findByText(/FAILED at 2026-12-14T08:00:03Z/)).textContent).toContain("key: not the key");
    expect(screen.getByText("/opt/openduct/workspace/backups/openduct-drill-20261214-080003Z.json")).toBeTruthy();
    expect(screen.getByText("Restore test copy")).toBeTruthy();
    expect(screen.getByText("openduct go-live --workspace /opt/openduct/workspace-test-copy")).toBeTruthy();
  });

  it("shows nothing when the studio cannot say", async () => {
    stand_in(403, { error: "this is the installation's admin's to do" });
    const { container } = render(<WorkspaceFolderSettings />);
    await vi.waitFor(() => expect(container.textContent).toBe(""));
  });

  it("says sizes in words", () => {
    expect(sizeWords(512)).toBe("512 B");
    expect(sizeWords(49_152)).toBe("48.0 KiB");
  });
});
