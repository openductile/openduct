// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What a failed step's request came to, shown plainly beside its error: not sent, answered, or sent and perhaps
// arrived though no answer settled it - and whether running it again may send it twice.
import type { Failure } from "./api";

/** The kind's word, as a history keeps it: a word, or in a history that keeps no record values `{kind, status}`. */
function kindOf(f: Failure): { kind: string; status?: number } | null {
  const k = f.error_kind;
  if (!k) return null;
  if (typeof k === "string") return { kind: k, status: f.error_status };
  return { kind: k.kind.replace(/ /g, "_"), status: k.status };
}

const SAID: Record<string, string> = {
  not_sent: "not sent",
  answered: "answered",
  may_have_arrived: "sent - may have arrived",
};

export function FailureKind({ failure }: { failure: Failure }) {
  const k = kindOf(failure);
  if (!k || !SAID[k.kind]) return null;
  const arrived = k.kind === "may_have_arrived";
  return (
    <span
      className={arrived ? "warn" : "hint"}
      title={
        arrived
          ? "The request was sent whole and no answer settled it: the service may have done it. Check there before sending it again."
          : undefined
      }
    >
      {" "}
      [{SAID[k.kind]}
      {k.status ? ` ${k.status}` : ""}
      {failure.may_send_twice ? ": running it again may send it twice" : ""}]
    </span>
  );
}

/** Asks before running records again whose failed step's request may have arrived; true when none did, or when the
 * person says go on. */
export function confirmTwice(count: number): boolean {
  if (count === 0) return true;
  return window.confirm(
    `${count} of these failed at a step whose request may have arrived: the service may have done it already, and running ` +
      `them again may do it twice. Check the service first. Run them again anyway?`,
  );
}
