// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The installation's hold, in plain words on every page while runs are held: what is kept, what is skipped, and why.
// Whoever runs the installation holds and releases runs (docs/studio/installation.md); the studio only says so.

import { useEffect, useState } from "react";
import { call } from "./api";

export type Hold = { held: boolean; since: string | null; reason: string | null; words: string | null };

/** How often the page asks again whether runs are held. */
const EVERY = 30000;

/** While runs are held: a line on every page saying so. Nothing otherwise. */
export function HoldNotice() {
  const [hold, setHold] = useState<Hold | null>(null);
  useEffect(() => {
    let live = true;
    const load = () =>
      call<Hold>("GET", "/api/installation/hold")
        .then((h) => live && setHold(h))
        .catch(() => undefined);
    void load();
    const every = setInterval(() => void load(), EVERY);
    return () => {
      live = false;
      clearInterval(every);
    };
  }, []);
  if (!hold?.held) return null;
  const since = hold.since ? new Date(hold.since) : null;
  return (
    <div className="hold-notice" role="status">
      {hold.words ?? "Runs are on hold."}
      {since && !Number.isNaN(since.getTime()) && <span className="since"> On hold since {since.toLocaleString()}.</span>}
    </div>
  );
}

/** A run's status in words: a scheduled time not run while runs were held says so. */
export function statusWords(status: string): string {
  return status === "held" ? "not run: on hold" : status;
}
