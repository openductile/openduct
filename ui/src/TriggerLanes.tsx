// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Messages that come in bursts, in the trigger's window (a webhook's or an app's): who sent each event (`key`), a
// sender's quick messages gathered into one run (`gather`), and one run at a time for each sender (`one_at_a_time`).

/** The defaults the engine takes when `gather` leaves them out. */
const WAIT = "4s";
const MOST = "30s";
const MAX_EVENTS = 20;

/** The trigger's `gather` as the window shows it; none when it does not gather. */
export function gatherOf(value: unknown): { wait: string; most: string; max_events: number } | null {
  if (value === true) return { wait: WAIT, most: MOST, max_events: MAX_EVENTS };
  if (!value || typeof value !== "object") return null;
  const g = value as Record<string, unknown>;
  return {
    wait: typeof g.wait === "string" && g.wait ? g.wait : WAIT,
    most: typeof g.most === "string" && g.most ? g.most : MOST,
    max_events: typeof g.max_events === "number" ? g.max_events : MAX_EVENTS,
  };
}

/** `gather` as written: what is the default left out, `true` for all of them. */
function writtenGather(g: NonNullable<ReturnType<typeof gatherOf>>, text: unknown): unknown {
  const own = {
    ...(g.wait !== WAIT ? { wait: g.wait } : {}),
    ...(g.most !== MOST ? { most: g.most } : {}),
    ...(g.max_events !== MAX_EVENTS ? { max_events: g.max_events } : {}),
    ...(typeof text === "string" && text ? { text } : {}),
  };
  return Object.keys(own).length ? own : true;
}

export function TriggerLanes(props: {
  settings: Record<string, unknown>;
  /** An app's trigger: the app may know its sender (a messaging app's). */
  app: boolean;
  onChange: (settings: Record<string, unknown>) => void;
}) {
  const key = typeof props.settings.key === "string" ? props.settings.key : "";
  const gather = gatherOf(props.settings.gather);
  const text = props.settings.gather && typeof props.settings.gather === "object" ? (props.settings.gather as Record<string, unknown>).text : undefined;
  const one = props.settings.one_at_a_time === true;
  const change = (changes: Record<string, unknown>) =>
    props.onChange(Object.fromEntries(Object.entries({ ...props.settings, ...changes }).filter(([, v]) => v !== undefined && v !== false && v !== "")));
  const setGather = (changes: Partial<NonNullable<ReturnType<typeof gatherOf>>>) => gather && change({ gather: writtenGather({ ...gather, ...changes }, text) });
  const needsKey = !props.app && (gather || one) && !key;
  return (
    <div className="tg-section">
      <span className="tg-name">Messages that come in bursts</span>
      <label className="tg-field">
        <span className="tg-name">
          Who sent it <span className="tg-optional">{props.app ? "the app's own sender unless you say" : "optional"}</span>
        </span>
        <input className="code" aria-label="Who sent it" value={key} placeholder="{{ value.from }}" spellCheck={false} onChange={(e) => change({ key: e.target.value.trim() || undefined })} />
        <span className="tg-hint">{needsKey ? "Needed to gather or to run one at a time: a formula that gives who sent each event." : "One sender's runs go one after another, in the order their messages came; other senders' go at the same time."}</span>
      </label>
      <label className="tg-check">
        <input type="checkbox" aria-label="Gather quick messages" checked={Boolean(gather)} onChange={(e) => change({ gather: e.target.checked ? true : undefined })} /> Gather a sender&apos;s quick messages into one run
      </label>
      {gather && (
        <>
          <label className="tg-field">
            <span className="tg-name">Wait for the next one</span>
            <input className="code" aria-label="Wait for the next one" value={gather.wait} spellCheck={false} onChange={(e) => setGather({ wait: e.target.value.trim() || WAIT })} />
            <span className="tg-hint">1s to 1m. Each message within it holds the window open longer.</span>
          </label>
          <label className="tg-field">
            <span className="tg-name">At most</span>
            <input className="code" aria-label="At most" value={gather.most} spellCheck={false} onChange={(e) => setGather({ most: e.target.value.trim() || MOST })} />
            <span className="tg-hint">From the first message, up to 10m.</span>
          </label>
          <label className="tg-field">
            <span className="tg-name">Messages in one run</span>
            <input type="number" min={2} max={100} aria-label="Messages in one run" value={gather.max_events} onChange={(e) => setGather({ max_events: Number(e.target.value) || MAX_EVENTS })} />
          </label>
          <p className="tg-hint">
            The run gets the last message, all of them in <code>value.gathered</code> and their words in <code>value.gathered_text</code>. Not for orders or payments: each of those is a thing of its own.
          </p>
        </>
      )}
      <label className="tg-check">
        <input type="checkbox" aria-label="One at a time for each sender" checked={one} onChange={(e) => change({ one_at_a_time: e.target.checked || undefined })} /> One at a time for each sender, waits too
      </label>
      {one && <p className="tg-hint">A run that waits for a person still holds its sender: what they send meanwhile runs after it, in order.</p>}
    </div>
  );
}
