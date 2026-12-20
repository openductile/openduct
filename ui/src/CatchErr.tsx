// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workflow's CatchErr: each record whose run failed, with why and where it stands - to be tried again at its next
// try, or waiting for a person - how many there are and how long the oldest has waited; run them all again, or one
// at a time: run it again, from the start, or mark it resolved with a note of what was done.

import { useEffect, useState } from "react";
import { api, type CatchErrSummary, type SetAside } from "./api";
import { FailureKind, confirmTwice } from "./FailureKind"; // a failed step's request: not sent, answered, may have arrived
import { startedBy } from "./triggers"; // several triggers

/** How long, as a person reads it: 45s, 12m, 2h 10m, 3d 4h. */
export function waited(ms: number): string {
  const m = Math.floor(ms / 60_000);
  if (m < 1) return `${Math.max(0, Math.floor(ms / 1000))}s`;
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  if (h < 24) return m % 60 ? `${h}h ${m % 60}m` : `${h}h`;
  const d = Math.floor(h / 24);
  return h % 24 ? `${d}d ${h % 24}h` : `${d}d`;
}

/** "3 held, the oldest 2h 10m": what CatchErr holds, as the workflow's page says it. */
export function summaryLine(summary: CatchErrSummary | undefined, now: number): string {
  if (!summary) return "";
  const parts = [summary.held ? `${summary.held} to be tried again` : "", summary.review ? `${summary.review} for a person` : ""].filter(Boolean);
  if (!parts.length) return "";
  return `${parts.join(", ")}${summary.oldest_since ? `, the oldest ${waited(now - summary.oldest_since)}` : ""}`;
}

function where(e: SetAside, now: number): string {
  if (e.state === "held" && e.next_try) {
    const tries = e.tries ? ` - tried again ${e.tries} time${e.tries === 1 ? "" : "s"}` : "";
    return `To be tried again ${e.next_try > now ? `in ${waited(e.next_try - now)}` : "now"}${tries}`;
  }
  return e.why ? `For a person: ${e.why}` : "For a person";
}

export function Aside({ id }: { id: string }) {
  const [events, setEvents] = useState<SetAside[] | null>(null);
  const [summary, setSummary] = useState<CatchErrSummary | undefined>(undefined);
  const [note, setNote] = useState("");
  const [resolving, setResolving] = useState<number | null>(null);
  const [said, setSaid] = useState("");
  const load = () =>
    api
      .catchErr(id)
      .then((c) => {
        setEvents(c.failed);
        setSummary(c.summary);
      })
      .catch((e: Error) => setNote(e.message));
  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);
  const again = async (from: "failed_step" | "start") => {
    // A record whose failed step's request may have arrived may send it twice: asked first.
    const twice = (events ?? []).filter((e) => e.may_send_twice).length;
    if (!confirmTwice(twice)) return;
    const { queued } = await api.runFailed(id, from, twice > 0).catch((e: Error) => {
      setNote(e.message);
      return { queued: 0 };
    });
    setNote(`${queued} queued to run again${from === "start" ? " from the start" : " from the step each failed at"}: see Runs.`);
    load();
  };
  const againOne = async (e: SetAside, from: "failed_step" | "start") => {
    if (e.id === undefined || !confirmTwice(e.may_send_twice ? 1 : 0)) return;
    await api
      .runOneFailed(id, e.id, from, Boolean(e.may_send_twice))
      .then(() => setNote(`Queued to run again${from === "start" ? " from the start" : ""}: see Runs.`))
      .catch((err: Error) => setNote(err.message));
    load();
  };
  const resolve = async (e: SetAside) => {
    if (e.id === undefined) return;
    await api
      .resolveFailed(id, e.id, said)
      .then(() => setNote("Marked resolved: it leaves CatchErr."))
      .catch((err: Error) => setNote(err.message));
    setResolving(null);
    setSaid("");
    load();
  };
  if (!events) return <p className="hint">{note}</p>;
  const now = Date.now();
  const line = summaryLine(summary, now);
  return (
    <div>
      <p className="hint">
        CatchErr holds each record whose run failed, with the reason. Fix the cause - the workflow, or what it calls - then run them again. Run again goes on from the step each run
        failed at: the steps that had ended are not done twice. From the start runs every step again. A workflow can try its records again later by itself: see Runs in the window of
        what starts it.
      </p>
      {line && <p className="catcherr-summary">{line}</p>}
      {note && <p className="ok">{note}</p>}
      {events.length === 0 ? (
        <div className="empty">Nothing in CatchErr: no run has failed.</div>
      ) : (
        <>
          <button onClick={() => again("failed_step")}>Run all {events.length} again</button>{" "}
          <button className="link" onClick={() => again("start")}>
            Run all {events.length} again from the start
          </button>
          <ul className="aside">
            {events.map((e, i) => (
              <li key={e.id ?? i}>
                <p className="error">
                  {e.error}
                  <FailureKind failure={e} />
                </p>
                {e.state && <p className={e.state === "review" ? "warn" : "hint"}>{where(e, now)}</p>}
                {e.since !== undefined && <p className="hint">First failed {waited(now - e.since)} ago.</p>}
                {e.trigger !== undefined && e.trigger !== null && <p className="hint">Started by {startedBy(e.trigger)}: run again, it keeps that trigger.</p>}
                <pre>{JSON.stringify(e.event, null, 2)}</pre>
                {e.id !== undefined && (
                  <div className="aside-one">
                    <button onClick={() => againOne(e, "failed_step")}>Run this one again</button>{" "}
                    <button className="link" onClick={() => againOne(e, "start")}>
                      From the start
                    </button>{" "}
                    {resolving === e.id ? (
                      <span>
                        <input aria-label="What was done" placeholder="What was done, for whoever looks next" value={said} maxLength={1000} onChange={(x) => setSaid(x.target.value)} />{" "}
                        <button onClick={() => resolve(e)}>Mark resolved</button>{" "}
                        <button className="link" onClick={() => setResolving(null)}>
                          Cancel
                        </button>
                      </span>
                    ) : (
                      <button className="link" onClick={() => setResolving(e.id ?? null)}>
                        Mark resolved
                      </button>
                    )}
                  </div>
                )}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

type Setting = NonNullable<import("./api").Definition["catcherr"]>;

const FIRST: [string, string][] = [
  ["1m", "1 min"],
  ["5m", "5 min"],
  ["15m", "15 min"],
  ["1h", "1 hour"],
];
const MOST: [string, string][] = [
  ["30m", "30 min"],
  ["2h", "2 hours"],
  ["6h", "6 hours"],
  ["1d", "1 day"],
];
const ALERT: [string, string][] = [
  ["", "No alert"],
  ["30m", "30 min"],
  ["1h", "1 hour"],
  ["4h", "4 hours"],
  ["1d", "1 day"],
];

/** `run_again` as the window shows it: tries, the first wait and the longest; a list written by hand, as it is. */
export function triesOf(run: Setting["run_again"]): { times: number; first: string; most: string } | string[] | null {
  if (!run) return null;
  if (Array.isArray(run)) return run;
  if (run === true) return { times: 3, first: "5m", most: "2h" };
  return { times: run.times ?? 3, first: run.first ?? "5m", most: run.most ?? "2h" };
}

/** Tries as written: what is the default left out, `true` for all of them. */
function writtenTries(t: { times: number; first: string; most: string }): Setting["run_again"] {
  const own = {
    ...(t.times !== 3 ? { times: t.times } : {}),
    ...(t.first !== "5m" ? { first: t.first } : {}),
    ...(t.most !== "2h" ? { most: t.most } : {}),
  };
  return Object.keys(own).length ? own : true;
}

function Choice(props: { label: string; now: string; choices: [string, string][]; set: (v: string) => void }) {
  const choices = props.choices.some(([v]) => v === props.now) ? props.choices : [...props.choices, [props.now, props.now] as [string, string]];
  return (
    <div className="tg-field">
      <span className="tg-name">{props.label}</span>
      <div className="tg-chips" role="radiogroup" aria-label={props.label}>
        {choices.map(([v, label]) => (
          <button key={v} type="button" role="radio" aria-checked={props.now === v} className={props.now === v ? "here" : ""} onClick={() => props.set(v)}>
            {label}
          </button>
        ))}
      </div>
    </div>
  );
}

/** What CatchErr does with the workflow's failed records, in the window of what starts it. */
export function CatchErrSettings(props: { setting: Setting | undefined; put: (s: Setting | undefined) => void }) {
  const s = props.setting ?? {};
  const tries = triesOf(s.run_again);
  const change = (next: Setting) => props.put(next.run_again || next.alert ? next : undefined);
  const setTries = (t: { times: number; first: string; most: string }) => change({ ...s, run_again: writtenTries(t) });
  const over = s.alert?.oldest_over ?? "";
  return (
    <div className="tg-section">
      <label className="tg-check">
        <input
          type="checkbox"
          aria-label="Try failed records again later"
          checked={Boolean(tries)}
          onChange={(e) => change({ ...s, run_again: e.target.checked ? true : undefined })}
        />{" "}
        Try failed records again later, by itself
      </label>
      {tries && !Array.isArray(tries) && (
        <>
          <label className="tg-field">
            <span className="tg-name">Tries</span>
            <input
              type="number"
              min={1}
              max={20}
              aria-label="Tries"
              value={tries.times}
              onChange={(e) => setTries({ ...tries, times: Math.min(20, Math.max(1, Number(e.target.value) || 3)) })}
            />
          </label>
          <Choice label="The first after" now={tries.first} choices={FIRST} set={(v) => setTries({ ...tries, first: v })} />
          <Choice label="Waits no longer than" now={tries.most} choices={MOST} set={(v) => setTries({ ...tries, most: v })} />
        </>
      )}
      {Array.isArray(tries) && <p className="tg-note">Tried again after {tries.join(", then ")}, as the file says.</p>}
      <Choice
        label="Alert when a record has waited longer than"
        now={over}
        choices={ALERT}
        set={(v) => change({ ...s, alert: v ? { oldest_over: v } : undefined })}
      />
      <p className="tg-note">
        Each try waits twice as long as the one before and runs from the step it failed at, with the same keys. A record goes to a person at once when no try can mend it: a
        credential not connected or refused, an answer the service would give again, a failure in the workflow itself, or a write that may have arrived. The alert goes where the
        workspace&apos;s alerts go, by the oldest record&apos;s age - one stuck long matters more than many that clear.
      </p>
    </div>
  );
}
