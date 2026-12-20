// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Testing safely's calls: a workspace's test list and test customers, the sends held, the daily check, Try the guard,
// and a credential marked a production account.

import { call } from "./api";

export type TestList = { phones: string[]; emails: string[]; domains: string[]; chats: string[] };
export type TestCustomer = { name: string; phones: string[]; emails: string[]; ids: string[] };
export type KeptCheck = { workflow: string; label: string; input: unknown; by: string; at: number };
export type Testing = {
  environment: "development" | "test" | "production" | null;
  /** Whether the workspace's sends are held: a development or test one. */
  holds: boolean;
  allow: TestList;
  mark: boolean;
  allow_raw: string[];
  identities: TestCustomer[];
  checks: KeptCheck[];
  updated: number;
  by: string;
};
export type Held = { hours: number; held: number; workflows: { id: string; name: string; held: number; last_at: number | null; steps: { step: string; why: string; held: number }[] }[] };
export type Seen = { days: number; drift: number; workflows: { id: string; name: string; runs: number; sends: number; tagged_test: boolean; drift: boolean }[] };
export type GuardCheck = {
  passed: boolean;
  said: string;
  held: { step: string; why: string }[];
  went: string[];
  workflow: { id: string; name: string };
  label: string;
};

export const testingApi = {
  settings: () => call<Testing>("GET", "/api/testing/settings"),
  save: (changes: Partial<Pick<Testing, "allow" | "mark" | "allow_raw" | "identities">> & { checks?: { workflow: string }[] }) =>
    call<Testing>("PUT", "/api/testing/settings", changes),
  held: (hours = 24) => call<Held>("GET", `/api/testing/held?hours=${hours}`),
  seen: (days = 1) => call<Seen>("GET", `/api/testing/seen?days=${days}`),
  tryGuard: (asked: { workflow: string; input?: unknown; label?: string; keep?: boolean } | { kept: true }) =>
    call<{ passed: boolean; checks: GuardCheck[] }>("POST", "/api/testing/try", asked),
  markProduction: (name: string, production: boolean) =>
    call<{ name: string; production: boolean }>("POST", `/api/credentials/${encodeURIComponent(name)}/production`, { production }),
};

/** A list written one to a line (or separated by commas), as the settings take it. */
export function lines(text: string): string[] {
  return text
    .split(/[\n,]/)
    .map((t) => t.trim())
    .filter((t) => t !== "");
}
