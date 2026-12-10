// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What the Credentials page says of a key's age: the day a person last changed it, never a made-up one.

import { describe, expect, it } from "vitest";
import { keyAge } from "./Credentials";

const at = (year: number, month: number, day: number, hour = 0) => Date.UTC(year, month - 1, day, hour) / 1000;
const DAY = at(2026, 3, 2, 14);

describe("a credential's key age", () => {
  it("is counted from when a person last changed it, else from when it was made", () => {
    const base = { name: "crm", kind: "bearer", fields: ["token"], updated: DAY + 9_000_000 };
    expect(keyAge({ ...base, created: at(2026, 1, 12), changed: DAY })).toBe("changed 2026-03-02");
    expect(keyAge({ ...base, created: at(2026, 1, 12), changed: null })).toBe("changed 2026-01-12");
  });

  it("is not known for one made before the dates were kept, whatever its last write", () => {
    const old = { name: "mail", kind: "smtp", fields: ["password"], updated: DAY };
    expect(keyAge({ ...old, created: null, changed: null, first_seen: at(2026, 12, 1) })).toBe("age not known, first seen 2026-12-01");
    expect(keyAge(old)).toBe("age not known");
  });
});
