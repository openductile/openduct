// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The dashboard's chart over a period that ends now: a day's bar is the 24 hours up to its right edge, named by the
// day it ends on - today's runs are under today, not yesterday.

import { describe, expect, it } from "vitest";
import { barLabel } from "./Dashboard";

const DAY = 86_400_000;
const day = (ms: number) => new Date(ms).toLocaleDateString(undefined, { month: "short", day: "numeric" });

describe("the runs chart's days", () => {
  it("names the last bar of seven days today, and the first six days ago", () => {
    const now = Date.now();
    const board = { range: "7d" as const, from: now - 7 * DAY, bucket_ms: DAY };
    expect(barLabel(board, 6)).toBe(day(now));
    expect(barLabel(board, 0)).toBe(day(now - 6 * DAY));
  });

  it("names an hour's bar by the hour it starts in", () => {
    const from = new Date(2026, 11, 10, 9, 30).getTime();
    expect(barLabel({ range: "1d" as const, from, bucket_ms: 3_600_000 }, 2)).toBe("11:00");
  });
});
