// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A webhook's repeats taken as one, in the trigger's window ("Treat repeats as one"): each call's key - a header, or
// a sender's own id for the event in its body - and how long it is kept; a repeat of a call starts no run and gets
// the first call's answer. And what this node's repeats came to.

import { useEffect, useState } from "react";
import { api, type HookRepeats } from "./api";

/** The senders whose own documentation says what their repeats keep: the key each is told apart by, and how long. */
export const REPEAT_PRESETS: { id: string; label: string; key: string; keep?: string }[] = [
  // The Idempotency-Key HTTP header (IETF httpapi draft): a client's own key for a request it may send again.
  { id: "header", label: "by its Idempotency-Key header", key: '{{ trigger.headers["idempotency-key"] }}' },
  // Stripe: the same event, with its id, retried for up to three days.
  { id: "stripe", label: "Stripe events: by the event's id", key: "{{ value.id }}", keep: "4d" },
  // Shopify: X-Shopify-Webhook-Id, the same on each retry of a delivery (retried over four hours).
  { id: "shopify", label: "Shopify: by the X-Shopify-Webhook-Id header", key: '{{ trigger.headers["x-shopify-webhook-id"] }}' },
  // Standard Webhooks: webhook-id, the same on each retry (retried over about three days).
  { id: "standard", label: "Standard Webhooks senders: by the webhook-id header", key: '{{ trigger.headers["webhook-id"] }}', keep: "4d" },
];

const OWN = { id: "own", key: "{{ value.id }}" };

/** The trigger's `idempotency` as the window shows it; none when repeats are not taken as one. */
export function repeatsOf(value: unknown): { key: string; keep?: string; required: boolean; failed: "answer" | "run_again" } | null {
  if (!value || typeof value !== "object") return null;
  const s = value as Record<string, unknown>;
  return {
    key: typeof s.key === "string" ? s.key : "",
    ...(typeof s.keep === "string" && s.keep ? { keep: s.keep } : {}),
    required: s.required !== false,
    failed: s.failed === "run_again" ? "run_again" : "answer",
  };
}

/** The setting as written: what is the default left out. */
function written(r: NonNullable<ReturnType<typeof repeatsOf>>): Record<string, unknown> {
  return { key: r.key, ...(r.keep ? { keep: r.keep } : {}), ...(r.required ? {} : { required: false }), ...(r.failed === "run_again" ? { failed: "run_again" } : {}) };
}

export function WebhookRepeats(props: { value: unknown; streams: boolean; onChange: (idempotency: unknown) => void }) {
  const now = repeatsOf(props.value);
  const preset = now ? (REPEAT_PRESETS.find((p) => p.key === now.key && (p.keep ?? "") === (now.keep ?? ""))?.id ?? "own") : "";
  const change = (changes: Partial<NonNullable<ReturnType<typeof repeatsOf>>>) => now && props.onChange(written({ ...now, ...changes }));
  const choose = (id: string) => {
    if (!id) return props.onChange(undefined);
    const p = REPEAT_PRESETS.find((x) => x.id === id) ?? { ...OWN, keep: now?.keep };
    props.onChange(written({ required: now?.required ?? true, failed: now?.failed ?? "answer", key: id === "own" && now ? now.key : p.key, ...(p.keep ? { keep: p.keep } : {}) }));
  };
  return (
    <>
      <div className="tg-field">
        <span className="tg-name">
          Treat repeats as one <span className="tg-optional">optional</span>
        </span>
        <select aria-label="Treat repeats as one" value={preset} disabled={props.streams && !now} onChange={(e) => choose(e.target.value)}>
          <option value="">no: every call runs</option>
          {REPEAT_PRESETS.map((p) => (
            <option key={p.id} value={p.id}>
              {p.label}
            </option>
          ))}
          <option value="own">by a key of my own</option>
        </select>
        <p className="tg-hint">
          {props.streams && !now
            ? "Not with an answer as it is written: a streamed answer is not given again."
            : "A call whose key came before, within the time it is kept, starts no run: its caller gets the first call's answer again. While the first still runs, it is asked to try again (409). The same key with another body is refused (422) - unless the key is read from the body: then it names the event."}
        </p>
      </div>
      {now && (
        <>
          <label className="tg-field">
            <span className="tg-name">Key</span>
            <input className="code" aria-label="Key" value={now.key} spellCheck={false} onChange={(e) => change({ key: e.target.value })} />
          </label>
          <label className="tg-field">
            <span className="tg-name">Kept for</span>
            <input className="code" aria-label="Kept for" value={now.keep ?? ""} placeholder="24h" spellCheck={false} onChange={(e) => change({ keep: e.target.value.trim() || undefined })} />
            <span className="tg-hint">1m to 7d; never longer than the workflow keeps its runs.</span>
          </label>
          <label className="tg-field">
            <span className="tg-name">A call with no key</span>
            <select aria-label="A call with no key" value={now.required ? "refused" : "runs"} onChange={(e) => change({ required: e.target.value === "refused" })}>
              <option value="refused">is refused (400)</option>
              <option value="runs">runs as any call</option>
            </select>
          </label>
          <label className="tg-field">
            <span className="tg-name">A repeat of a failed run</span>
            <select aria-label="A repeat of a failed run" value={now.failed} onChange={(e) => change({ failed: e.target.value === "run_again" ? "run_again" : "answer" })}>
              <option value="answer">gets its failure again (500): nothing runs twice</option>
              <option value="run_again">runs it again from the step it failed at</option>
            </select>
          </label>
        </>
      )}
    </>
  );
}

/** What repeats came to on this node, and the keys kept now. */
export function RepeatsSeen(props: { workflow: string }) {
  const [seen, setSeen] = useState<HookRepeats | null>(null);
  useEffect(() => {
    let live = true;
    api.hookRefusals(props.workflow).then(
      (r) => live && setSeen(r.repeats ?? null),
      () => undefined,
    );
    return () => {
      live = false;
    };
  }, [props.workflow]);
  if (!seen) return null;
  return (
    <div className="tg-field">
      <span className="tg-name">Repeats on this node</span>
      <p className="tg-hint">
        Since {new Date(seen.since).toLocaleString()}: {seen.answered_again} answered again, {seen.in_flight} while the first still ran, {seen.other_call} with another call, {seen.without_key}{" "}
        without a key, {seen.ran_again} failed runs run again. Keys kept now: {seen.keys}. Each node of a cluster counts its own.
      </p>
    </div>
  );
}
