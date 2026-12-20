// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What starts a workflow, in its own window: one trigger or several (./TriggerList.tsx, each with its name and its own
// address), the kinds as tiles with their symbols, then each one's few
// settings - a webhook's address and token (or the credential its callers sign in with), each copied with one click, and a ready `curl` to try it; a schedule's
// interval or set times (./Schedule.tsx); a topic and where to read it from; another workflow whose failures start
// this one.

import { useContext, useState } from "react";
import type { Definition, WorkflowRecord } from "./api";
import { CredentialPicker, CredentialsContext } from "./Steps"; // webhook sign-ins
import { WebhookAddresses, WebhookRefusals, addressesOf } from "./WebhookGuards"; // webhook guards
import { WebhookStream } from "./WebhookStream"; // a webhook's answer as it is written
import { RepeatsSeen, WebhookRepeats } from "./WebhookRepeats"; // a webhook's repeats taken as one
import { Icon } from "./flow/Icon";
import { Schedule } from "./Schedule"; // cron-schedules
import { WorkflowPicker } from "./StepsMore";
import { ToolOffer } from "./ToolOffer"; // MCP
import { ChatTrigger } from "./ChatTrigger"; // chat trigger
import { RunSettings } from "./RunSettings"; // where failed runs go, what runs keep and show, time saved

// forms-and-resume
import { FormTriggerSettings } from "./FormBuilder";

import { AppTrigger, newAppTrigger } from "./TriggerApps"; // app triggers
import { TriggerLanes } from "./TriggerLanes"; // messages that come in bursts
import { DATABASE_TRIGGERS, DatabaseTrigger, newDatabaseTrigger } from "./StepsDatabases"; // sql databases
import { StorageTrigger } from "./StepsStorage"; // storage
import { FeedTrigger } from "./StepsWeb"; // web
import { MailboxTrigger } from "./StepsMailbox"; // messaging
import { DeviceTrigger } from "./StepsDevices"; // devices
import { TriggerList } from "./TriggerList"; // several triggers
import { isSeveral, recordFor, triggersOf, withTrigger } from "./triggers";

export type TriggerKind = "webhook" | "schedule" | "topic" | "manual" | "failed" | "chat" | "form" | "app" | "database" | "storage" | "redis" | "feed" | "mailbox" | "device_connect"; // chat trigger, forms-and-resume, app triggers, sql databases, storage, web


const KINDS: { kind: TriggerKind; label: string; hint: string }[] = [
  { kind: "webhook", label: "Webhook", hint: "Another system calls its address" },
  { kind: "schedule", label: "Schedule", hint: "Every so often, or at set times" },
  { kind: "topic", label: "Topic", hint: "Each message of a topic" },
  { kind: "manual", label: "By hand", hint: "Someone presses Run" },
  { kind: "failed", label: "When one fails", hint: "Another workflow's failed runs" },
  { kind: "chat", label: "Chat", hint: "Someone writes in its chat" }, // chat trigger
  // forms-and-resume
  { kind: "form", label: "Form", hint: "Someone fills in a form" },
  { kind: "app", label: "An app", hint: "Something new in an app: an email, a row, an order" }, // app triggers
  { kind: "database", label: "A database", hint: "A new or changed row of a table" }, // sql databases
  { kind: "storage", label: "New files", hint: "A new file in a folder: on an SFTP or FTP server, in S3, Azure, Google Cloud, Dropbox, Box, OneDrive or Google Drive, or here" }, // storage, storage places
  { kind: "redis", label: "Redis", hint: "A message published on a Redis channel" }, // storage
  { kind: "feed", label: "A feed", hint: "A new item in an RSS, Atom or JSON feed: a blog's post, a site's news" }, // web
  { kind: "mailbox", label: "New email", hint: "A new message in a folder of any mailbox (IMAP)" }, // messaging
  { kind: "device_connect", label: "A device's event", hint: "An event a device on Device Connect sends: an alarm, a reading out of range" }, // devices
];

export function triggerOf(trigger: unknown): { kind: TriggerKind; settings: Record<string, unknown> } {
  if (typeof trigger === "string") return { kind: trigger as TriggerKind, settings: {} };
  if (trigger && typeof trigger === "object") {
    const [kind, settings] = Object.entries(trigger as Record<string, unknown>)[0] ?? ["manual", {}];
    return { kind: kind as TriggerKind, settings: (settings ?? {}) as Record<string, unknown> };
  }
  return { kind: "manual", settings: {} };
}

/** A random token, as callers send it: 32 letters and digits. */
function newToken(): string {
  const bytes = new Uint8Array(24);
  crypto.getRandomValues(bytes);
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, "x").replace(/\//g, "y").replace(/=+$/, "");
}

function Symbol({ d }: { d: string }) {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

const SYMBOLS = {
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  done: "M5 12l5 5L20 7",
  key: "M15 7a4 4 0 1 1-3.9 4.9L4 19v-3h2v-2h2l1.1-1.1A4 4 0 0 1 15 7zM16 10h.01",
  shuffle: "M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5",
  eye: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
  hide: "M3 3l18 18M10.6 5.1A10.5 10.5 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-3.2 4M6.6 6.6C3.8 8.4 2 12 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6",
  info: "M12 22a10 10 0 1 0 0-20 10 10 0 0 0 0 20zM12 16v-4M12 8h.01",
};

/** A button that copies `text`, and says so for a moment. */
export function Copy(props: { text: string; label: string }) {
  const [done, setDone] = useState(false);
  return (
    <button
      type="button"
      className="tg-icon"
      aria-label={props.label}
      title={done ? "Copied" : props.label}
      onClick={() => {
        navigator.clipboard?.writeText(props.text).then(
          () => {
            setDone(true);
            setTimeout(() => setDone(false), 1500);
          },
          () => undefined,
        );
      }}
    >
      <Symbol d={done ? SYMBOLS.done : SYMBOLS.copy} />
    </button>
  );
}

export function TriggerSettings(props: {
  definition: Definition;
  record: WorkflowRecord;
  onChange: (d: Definition) => void;
  /** Of several triggers, the one changed here (the first unless it says), and another picked. */
  index?: number;
  onPick?: (index: number) => void;
}) {
  const all = triggersOf(props.definition);
  const at = Math.min(Math.max(props.index ?? 0, 0), all.length - 1);
  const current = all[at] ?? { trigger: undefined };
  // Its own address, of several: /hooks/<hook>/<its name>.
  const record = recordFor(props.record, current.name);
  const put = (trigger: unknown) => props.onChange(withTrigger(props.definition, at, trigger));
  const { kind: written, settings } = triggerOf(current.trigger);
  // app triggers: a trigger named after an app is that app's own.
  const kind: TriggerKind = DATABASE_TRIGGERS.includes(written) ? "database" : KINDS.some((k) => k.kind === written && k.kind !== "app") ? written : "app"; // sql databases
  const set = (k: TriggerKind, s: Record<string, unknown>) => put({ [k]: s });
  const choose = (k: TriggerKind) =>
    k !== kind &&
    // forms-and-resume: a form starts with one field. app triggers: an app's trigger starts from its first.
    (k === "app"
      ? put(newAppTrigger())
      : k === "database" // sql databases
      ? put(newDatabaseTrigger())
      : set(k, k === "schedule" ? { every: "1h" } : k === "form" ? { title: "Contact us", fields: [{ name: "email", label: "E-mail", type: "email", required: true }] } : k === "storage" ? { credential: "", folder: "in", every: "5m" } : k === "device_connect" ? { credential: "" } : {}));
  return (
    <div className="trigger-settings">
      <TriggerList definition={props.definition} at={at} onPick={(i) => props.onPick?.(i)} onChange={props.onChange} /> {/* several triggers */}
      <div className="tg-kinds" role="radiogroup" aria-label="What starts it">
        {KINDS.map((k) => (
          <button key={k.kind} type="button" role="radio" aria-checked={k.kind === kind} className={k.kind === kind ? "here" : ""} title={k.hint} onClick={() => choose(k.kind)}>
            <span className="tg-symbol">
              <Icon kind={k.kind} />
            </span>
            <span className="tg-label">{k.label}</span>
          </button>
        ))}
      </div>
      <p className="tg-lead">{KINDS.find((k) => k.kind === kind)?.hint}.</p>
      {kind === "webhook" && (
        <Webhook
          record={record}
          token={typeof settings.token === "string" ? settings.token : ""}
          credential={typeof settings.credential === "string" ? settings.credential : undefined}
          sample={current.sample ?? props.definition.sample}
          allowFrom={Array.isArray(settings.allow_from) ? settings.allow_from.map(String) : typeof settings.allow_from === "string" ? addressesOf(settings.allow_from) : []}
          onToken={(t) => set("webhook", webhookSettings(settings, { token: t || undefined, credential: undefined }))}
          onCredential={(c) => set("webhook", webhookSettings(settings, { credential: c, token: undefined }))}
          onAllowFrom={(list) => set("webhook", webhookSettings(settings, { allow_from: list.length ? list : undefined }))} // webhook guards
          steps={props.definition.steps}
          stream={settings.stream}
          onStream={(stream) => set("webhook", webhookSettings(settings, { stream }))} // a webhook's answer as it is written
          idempotency={settings.idempotency}
          onIdempotency={(idempotency) => set("webhook", webhookSettings(settings, { idempotency }))} // a webhook's repeats taken as one
        />
      )}
      {/* cron-schedules: every so often, or at set times in a time zone */}
      {kind === "schedule" && <Schedule settings={settings} workflow={props.record.id} onChange={(s) => set("schedule", s)} />}
      {kind === "topic" && (
        <div className="tg-section">
          <label className="tg-field">
            <span className="tg-name">Topic</span>
            <input className="code" value={String(settings.name ?? "")} placeholder="orders" onChange={(e) => set("topic", { ...settings, name: e.target.value })} />
          </label>
          <div className="tg-field">
            <span className="tg-name">Read</span>
            <div className="tg-segments" role="radiogroup" aria-label="Read">
              {[
                ["latest", "New messages"],
                ["earliest", "Every message kept"],
              ].map(([value, label]) => (
                <button
                  key={value}
                  type="button"
                  role="radio"
                  aria-checked={String(settings.start ?? "latest") === value}
                  className={String(settings.start ?? "latest") === value ? "here" : ""}
                  onClick={() => set("topic", { ...settings, start: value })}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>
          <MayWait settings={settings} onChange={(s) => set("topic", s)} />
        </div>
      )}
      {/* forms-and-resume */}
      {kind === "form" && <FormTriggerSettings settings={settings} address={record.form} onChange={(s) => set("form", s)} />}
      {kind === "manual" && (
        <p className="tg-note">
          <Symbol d={SYMBOLS.info} /> Make it live, then press Run - or call <code>POST /api/workflows/{props.record.id}/run</code>.
          {isSeveral(props.definition) && " A workflow has one Run button, whatever its triggers: it starts from this one."}
        </p>
      )}
      {kind === "app" && <AppTrigger app={written} settings={settings} record={record} onChange={put} />}
      {(kind === "webhook" || kind === "app") && <TriggerLanes settings={settings} app={kind === "app"} onChange={(s) => put({ [written]: s })} />}
      {kind === "database" && <DatabaseTrigger kind={written} settings={settings} onChange={put} />} {/* sql databases */}
      {kind === "failed" && (
        <div className="tg-section">
          <div className="tg-segments" role="radiogroup" aria-label="Whose failed runs">
            {[
              ["sent", "Those sent here"],
              ["one", "One workflow's"],
            ].map(([value, label]) => {
              const here = (settings.workflow === undefined) === (value === "sent");
              return (
                <button key={value} type="button" role="radio" aria-checked={here} className={here ? "here" : ""} onClick={() => set("failed", value === "sent" ? {} : { workflow: "" })}>
                  {label}
                </button>
              );
            })}
          </div>
          {settings.workflow !== undefined && (
            <WorkflowPicker label="Workflow" value={String(settings.workflow ?? "")} except={props.record.id} onChange={(v) => set("failed", { ...settings, workflow: v })} />
          )}
          {settings.workflow !== undefined && <MayWait settings={settings} onChange={(s) => set("failed", s)} />}
          <p className="tg-note">
            <Symbol d={SYMBOLS.info} />{" "}
            {settings.workflow === undefined
              ? "It runs for each failed run of every workflow that sends its failed runs here (When a run fails, in that workflow's settings). "
              : "It runs for each record that workflow sends to CatchErr, from when this one is live. "}
            <code>value</code> is the record, <code>trigger.error</code> why its run failed, <code>trigger.step</code> where,{" "}
            {/* several triggers: trigger.name is this trigger's own */}
            {isSeveral(props.definition) ? (
              <>
                <code>{settings.workflow === undefined ? "trigger.workflow_name" : "trigger.workflow"}</code> in which workflow (<code>trigger.name</code> is this trigger&apos;s),{" "}
              </>
            ) : (
              <>
                <code>trigger.name</code> in which workflow,{" "}
              </>
            )}
            <code>trigger.run</code> which run.
          </p>
        </div>
      )}
      {/* storage */}
      {(kind === "storage" || kind === "redis") && <StorageTrigger kind={kind} settings={settings} onChange={(s) => set(kind, s)} />}
      {kind === "feed" && <FeedTrigger settings={settings} onChange={(s) => set("feed", s)} />} {/* web */}
      {/* messaging */}
      {kind === "mailbox" && <MailboxTrigger settings={settings} onChange={(s) => set("mailbox", s)} />}
      {kind === "device_connect" && <DeviceTrigger settings={settings} onChange={(s) => set("device_connect", s)} />} {/* devices */}
      {kind === "chat" && <ChatTrigger definition={props.definition} record={record} settings={settings} onChange={(s) => set("chat", s)} />}
      <RunsAtOnce definition={props.definition} onChange={props.onChange} />
      <ExpectedRuns definition={props.definition} scheduled={kind === "schedule"} onChange={props.onChange} />
      <Timeout definition={props.definition} onChange={props.onChange} />
      <RunSettings definition={props.definition} record={props.record} onChange={props.onChange} /> {/* what its runs keep, show and save */}
      <ToolOffer definition={props.definition} onChange={props.onChange} /> {/* MCP */}
    </div>
  );
}

const AT_ONCE = [1, 5, 10, 25, 50];

/** How many of its runs go at once on each node: 10 unless it says. */
function RunsAtOnce(props: { definition: Definition; onChange: (d: Definition) => void }) {
  const now = props.definition.runs_at_once ?? 10;
  const set = (n: number) => {
    const next = { ...props.definition };
    if (n === 10) delete next.runs_at_once;
    else next.runs_at_once = n;
    props.onChange(next);
  };
  return (
    <div className="tg-section">
      <div className="tg-field">
        <span className="tg-name">Runs at once</span>
        <div className="tg-chips" role="radiogroup" aria-label="Runs at once">
          {AT_ONCE.map((n) => (
            <button key={n} type="button" role="radio" aria-checked={now === n} className={now === n ? "here" : ""} onClick={() => set(n)}>
              {n}
            </button>
          ))}
        </div>
      </div>
      <p className="tg-note">
        <Symbol d={SYMBOLS.info} /> {now === 1 ? "One at a time: each record runs after the one before." : `Up to ${now} runs go at once on each node, so a slow step does not hold up the rest.`} Records with the same key always
        run in order.
      </p>
    </div>
  );
}

const EXPECTED: [string, string][] = [
  ["", "Off"],
  ["1h", "1 hour"],
  ["6h", "6 hours"],
  ["1d", "1 day"],
  ["7d", "7 days"],
];

/** A topic's or another workflow's failures' `may_wait`: its runs may stop to wait for an answer, and the messages after
 * one that waits then run without waiting for it. */
function MayWait(props: { settings: Record<string, unknown>; onChange: (s: Record<string, unknown>) => void }) {
  const on = props.settings.may_wait === true;
  return (
    <>
      <label className="tg-check">
        <input
          type="checkbox"
          checked={on}
          onChange={(e) => {
            const { may_wait: _, ...rest } = props.settings;
            props.onChange(e.target.checked ? { ...rest, may_wait: true } : rest);
          }}
        />{" "}
        Its runs may wait for an answer
      </label>
      <p className="tg-note">
        <Symbol d={SYMBOLS.info} /> A form, an approval, or an agent&apos;s call a person approves first. Messages run in order only up to a wait: one after a run that
        waits - with the same key too - runs without waiting for it, and the waiting run goes on when its answer comes.
      </p>
    </>
  );
}

/** The longest a workflow goes between runs: a longer silence is told, as a failed run is. */
function ExpectedRuns(props: { definition: Definition; scheduled: boolean; onChange: (d: Definition) => void }) {
  const now = props.definition.expect_run_every ?? "";
  const set = (every: string) => {
    const next = { ...props.definition };
    if (every === "") delete next.expect_run_every;
    else next.expect_run_every = every;
    props.onChange(next);
  };
  // One written by hand in the workflow's file (`12h`) is shown beside the usual ones.
  const choices = EXPECTED.some(([every]) => every === now) ? EXPECTED : [...EXPECTED, [now, now] as [string, string]];
  return (
    <div className="tg-section">
      <div className="tg-field">
        <span className="tg-name">Tell me if it has not run for</span>
        <div className="tg-chips" role="radiogroup" aria-label="Tell me if it has not run for">
          {choices.map(([every, label]) => (
            <button key={every} type="button" role="radio" aria-checked={now === every} className={now === every ? "here" : ""} onClick={() => set(every)}>
              {label}
            </button>
          ))}
        </div>
      </div>
      <p className="tg-note">
        <Symbol d={SYMBOLS.info} />{" "}
        {props.scheduled
          ? "A scheduled run that does not start is told already. Choose a time to be told of a longer silence too."
          : now === ""
            ? "A run that fails says so. A workflow that stops being started says nothing - choose how long a silence is too long, and the workspace's alerts will say."
            : "A silence longer than this is an alert on the dashboard and in the workspace's messengers."}
      </p>
    </div>
  );
}

const TIMEOUTS: [string, string][] = [
  ["", "3 hours"],
  ["1m", "1 minute"],
  ["10m", "10 minutes"],
  ["1h", "1 hour"],
];

/** How long a run may take before it is stopped and fails: 3 hours, the most any run takes, unless it says. */
function Timeout(props: { definition: Definition; onChange: (d: Definition) => void }) {
  const now = props.definition.timeout ?? "";
  const set = (timeout: string) => {
    const next = { ...props.definition };
    if (timeout === "") delete next.timeout;
    else next.timeout = timeout;
    props.onChange(next);
  };
  // One written by hand in the workflow's file (`90s`) is shown beside the usual ones.
  const choices = TIMEOUTS.some(([t]) => t === now) ? TIMEOUTS : [...TIMEOUTS, [now, now] as [string, string]];
  return (
    <div className="tg-section">
      <div className="tg-field">
        <span className="tg-name">Stop a run after</span>
        <div className="tg-chips" role="radiogroup" aria-label="Stop a run after">
          {choices.map(([t, label]) => (
            <button key={t} type="button" role="radio" aria-checked={now === t} className={now === t ? "here" : ""} onClick={() => set(t)}>
              {label}
            </button>
          ))}
        </div>
      </div>
      <p className="tg-note">
        <Symbol d={SYMBOLS.info} /> A run that takes longer is stopped where it is and fails, as any failed run does. Time spent waiting for a form, an approval or a time
        is not counted.
      </p>
    </div>
  );
}

/** A webhook's settings with `changes` made: what is undefined left out. */
function webhookSettings(settings: Record<string, unknown>, changes: Record<string, unknown>): Record<string, unknown> {
  return Object.fromEntries(Object.entries({ ...settings, ...changes }).filter(([, v]) => v !== undefined));
}

/** How a caller signs in with each kind of credential, as curl sends it. */
const SIGN_IN_CURL: Record<string, string> = {
  basic: "-u '<user name>:<password>'",
  bearer: "-H 'authorization: Bearer <token>'",
  jwt: "-H 'authorization: Bearer <JWT>'",
};

function Webhook(props: {
  record: WorkflowRecord;
  token: string;
  /** The credential callers sign in with; undefined when they send a token. */
  credential?: string;
  sample?: unknown;
  /** The addresses and ranges it takes calls from; none: anywhere. */
  allowFrom: string[];
  onToken: (t: string) => void;
  onCredential: (c: string | undefined) => void;
  onAllowFrom: (list: string[]) => void;
  /** The workflow's steps, and the trigger's `stream`: an AI or agent step's words sent as they are written. */
  steps: unknown;
  stream: unknown;
  onStream: (stream: unknown) => void;
  /** The trigger's `idempotency`: a repeat of a call, by its key, answered as the first was. */
  idempotency: unknown;
  onIdempotency: (idempotency: unknown) => void;
}) {
  const [shown, setShown] = useState(false);
  const signIn = props.credential !== undefined;
  const kind = useContext(CredentialsContext).find((c) => c.name === props.credential)?.kind ?? "";
  const header = kind === "header" ? "-H '<its header>: <its value>'" : (SIGN_IN_CURL[kind] ?? "");
  // A webhook's own address, made at random - not the workflow's id. A new webhook gets one when it is saved.
  const address = props.record.hook ? `${location.origin}${props.record.hook}` : "";
  // The workflow's own sample, as the shell takes it inside single quotes.
  const body = JSON.stringify(props.sample ?? { id: "A-100", total: 120 }).replace(/'/g, "'\\''");
  const curl = address
    ? `curl -X POST ${address} \\\n  -H 'content-type: application/json'${signIn ? (header ? ` \\\n  ${header}` : "") : props.token ? ` \\\n  -H 'x-openduct-token: ${props.token}'` : ""} \\\n  -d '${body}'`
    : "";
  return (
    <div className="tg-section">
      <div className="tg-field">
        <span className="tg-name">Address</span>
        {address ? (
          <div className="tg-copyable">
            <span className="tg-method">POST</span>
            <code title={address}>{address}</code>
            <Copy text={address} label="Copy the address" />
          </div>
        ) : (
          <p className="tg-note">
            <Symbol d={SYMBOLS.info} /> Save the workflow to get its webhook's address.
          </p>
        )}
      </div>
      <div className="tg-field">
        <span className="tg-name">Callers</span>
        <select aria-label="Callers sign in with" value={signIn ? "credential" : "token"} onChange={(e) => props.onCredential(e.target.value === "credential" ? "" : undefined)}>
          <option value="token">send a token</option>
          <option value="credential">sign in: a user name and password, a JWT, a key in a header</option>
        </select>
      </div>
      {signIn ? (
        <div className="tg-field">
          <CredentialPicker kind="webhook" value={props.credential ?? ""} onChange={(v) => props.onCredential(v)} />
          <p className="tg-hint">
            User and password: HTTP basic. Bearer token: Authorization: Bearer. Secret header: its header and value. JWT: Authorization: Bearer, checked with its secret or its issuer's key; its
            claims are the run's trigger.jwt.
          </p>
        </div>
      ) : (
      <div className="tg-field">
        <span className="tg-name">
          Token <span className="tg-optional">optional</span>
        </span>
        <div className="tg-copyable tg-token">
          <Symbol d={SYMBOLS.key} />
          <input
            className="code"
            type={shown || !props.token ? "text" : "password"}
            value={props.token}
            placeholder="none: anyone with the address may call it"
            aria-label="Token"
            autoComplete="off"
            spellCheck={false}
            onChange={(e) => props.onToken(e.target.value)}
          />
          {props.token && (
            <button type="button" className="tg-icon" aria-label={shown ? "Hide the token" : "Show the token"} title={shown ? "Hide" : "Show"} onClick={() => setShown(!shown)}>
              <Symbol d={shown ? SYMBOLS.hide : SYMBOLS.eye} />
            </button>
          )}
          {props.token && <Copy text={props.token} label="Copy the token" />}
          <button type="button" className="tg-icon" aria-label="Make a new token" title="Make a new token" onClick={() => props.onToken(newToken())}>
            <Symbol d={SYMBOLS.shuffle} />
          </button>
        </div>
        <p className="tg-hint">Callers send it as the x-openduct-token header, a bearer token, or ?token=.</p>
      </div>
      )}
      <WebhookAddresses value={props.allowFrom} onChange={props.onAllowFrom} /> {/* webhook guards */}
      <WebhookStream steps={props.steps} value={props.stream} onChange={props.onStream} />
      <WebhookRepeats value={props.idempotency} streams={Boolean(props.stream)} onChange={props.onIdempotency} />
      {props.record.hook && <WebhookRefusals workflow={props.record.id} />}
      {props.record.hook && Boolean(props.idempotency) && <RepeatsSeen workflow={props.record.id} />}
      {curl && (
        <div className="tg-field">
          <span className="tg-name">Try it from a terminal</span>
          <div className="tg-curl">
            <pre>{curl}</pre>
            <Copy text={curl.replace(/\\\n\s+/g, "")} label="Copy the command" />
          </div>
        </div>
      )}
    </div>
  );
}
