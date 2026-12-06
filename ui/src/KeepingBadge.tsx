// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Keep nothing: what the installation keeps of its runs' values, said at the top of every page.

import type { Keeping } from "./api";

/** What each mode keeps, in a sentence: the badge's tooltip. */
export function keepingDetail(mode: Keeping["mode"]): string {
  return mode === "none"
    ? "Runs keep their outline only - when they ran, how they ended, their steps' names - never inputs, results, error words or data. A failed record is sent on, not set aside; data tables and agents' memories are off; a chat is held in memory for 30 minutes."
    : "Runs, set-aside failures, data tables and agents' memories are kept, as each workflow says.";
}

export function KeepingBadge(props: { keeping?: Keeping }) {
  const keeping = props.keeping;
  if (!keeping) return null;
  return (
    <span className={`keeping-badge keeping-${keeping.mode}`} title={keepingDetail(keeping.mode)} role="status">
      {keeping.words}
    </span>
  );
}
