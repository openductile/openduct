// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A webhook's guards in the trigger's window: the addresses it takes calls from, and what this node refused - calls
// from other addresses, failed sign-ins, calls from an address in a cool-off - with the addresses shut out now.

import { useEffect, useState } from "react";
import { api, type HookRefusals } from "./api";

/** The addresses and ranges a list given as text holds: separated by commas, spaces or lines. */
export function addressesOf(text: string): string[] {
  return text.split(/[\s,]+/).filter(Boolean);
}

export function WebhookAddresses(props: { value: string[]; onChange: (list: string[]) => void }) {
  // The text as typed (a comma before the next address), written as a list each time.
  const [text, setText] = useState(props.value.join(", "));
  return (
    <div className="tg-field">
      <span className="tg-name">
        Calls only from <span className="tg-optional">optional</span>
      </span>
      <input
        className="code"
        aria-label="Calls only from"
        value={text}
        placeholder="anywhere"
        spellCheck={false}
        onChange={(e) => {
          setText(e.target.value);
          props.onChange(addressesOf(e.target.value));
        }}
      />
      <p className="tg-hint">
        Addresses and ranges, separated by commas: 203.0.113.7, 198.51.100.0/24, 2001:db8::/32 - at most 100. A call from anywhere else is refused (403) and starts nothing. Behind a proxy or
        a load balancer, the installation names it (--trusted-proxy), or every call comes from the proxy's address.
      </p>
    </div>
  );
}

const WHY: Record<string, string> = { not_allowed: "not an address it takes", sign_in: "signed in wrong", cooling_off: "in a cool-off" };

export function WebhookRefusals(props: { workflow: string }) {
  const [seen, setSeen] = useState<HookRefusals | null>(null);
  useEffect(() => {
    let live = true;
    api.hookRefusals(props.workflow).then(
      (r) => live && setSeen(r),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [props.workflow]);
  if (!seen || (!seen.not_allowed && !seen.sign_in && !seen.cooling_off && !seen.shut_out.length)) return null;
  return (
    <div className="tg-field">
      <span className="tg-name">Refused on this node</span>
      <p className="tg-hint">
        Since {new Date(seen.since).toLocaleString()}: {seen.not_allowed} from addresses it does not take, {seen.sign_in} failed sign-ins, {seen.cooling_off} during a cool-off. Each node of a
        cluster counts its own; none of these is in a run's record.
      </p>
      {seen.shut_out.length > 0 && (
        <p className="tg-note">
          Shut out now: {seen.shut_out.map((s) => `${s.address} (${s.seconds} s more)`).join(", ")}
        </p>
      )}
      {seen.recent.length > 0 && (
        <details>
          <summary>The last refused</summary>
          <ul>
            {seen.recent.map((r, i) => (
              <li key={i}>
                {new Date(r.at).toLocaleTimeString()} {r.address}: {WHY[r.why] ?? r.why}
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}
