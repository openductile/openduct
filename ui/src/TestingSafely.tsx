// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Settings, Testing safely: who a development or test workspace may reach (its test list), whether its test sends
// are marked [TEST], the hosts its HTTP steps may reach anyway, its test customers; the sends held lately, the daily
// check, and Try the guard. And, on the credentials page, a credential's production-account mark.

import { useEffect, useState } from "react";
import { api, type CredentialSummary, type WorkflowSummary } from "./api";
import { lines, testingApi, type GuardCheck, type Held, type Seen, type TestCustomer, type Testing } from "./testingApi";

/** A customer written as one line: `ZZ Test; +1 555 0142; zz.test@shop.example; crm-0042`. */
function customerOf(line: string): TestCustomer {
  const [name = "", ...rest] = line.split(";").map((t) => t.trim());
  const given = rest.filter((t) => t !== "");
  return {
    name,
    phones: given.filter((t) => /^(\+|00)[\d\s().-]+$/.test(t)),
    emails: given.filter((t) => t.includes("@")),
    ids: given.filter((t) => !t.includes("@") && !/^(\+|00)[\d\s().-]+$/.test(t)),
  };
}

function customerLine(c: TestCustomer): string {
  return [c.name, ...c.phones, ...c.emails, ...c.ids].join("; ");
}

export function TestingSafely(props: { workspace: string; admin: boolean; canEdit: boolean }) {
  const [t, setT] = useState<Testing | null>(null);
  const [draft, setDraft] = useState({ phones: "", emails: "", domains: "", chats: "", hosts: "", customers: "" });
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [held, setHeld] = useState<Held | null>(null);
  const [seen, setSeen] = useState<Seen | null>(null);
  const load = (got: Testing) => {
    setT(got);
    setDraft({
      phones: got.allow.phones.join("\n"),
      emails: got.allow.emails.join("\n"),
      domains: got.allow.domains.join("\n"),
      chats: got.allow.chats.join("\n"),
      hosts: got.allow_raw.join("\n"),
      customers: got.identities.map(customerLine).join("\n"),
    });
  };
  useEffect(() => {
    setT(null);
    testingApi
      .settings()
      .then(load)
      .catch((e: Error) => setNote({ ok: false, text: e.message }));
    testingApi.held().then(setHeld).catch(() => setHeld(null));
    testingApi.seen().then(setSeen).catch(() => setSeen(null));
  }, [props.workspace]);
  if (!t) return <p className="hint set-loading">{note?.text || "…"}</p>;
  const save = async (changes: Parameters<typeof testingApi.save>[0], said: string) => {
    setNote(null);
    try {
      load(await testingApi.save(changes));
      setNote({ ok: true, text: said });
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot save it" });
    }
  };
  const saveList = () =>
    save(
      {
        allow: { phones: lines(draft.phones), emails: lines(draft.emails), domains: lines(draft.domains), chats: lines(draft.chats) },
        allow_raw: lines(draft.hosts),
        identities: draft.customers.split("\n").filter((l) => l.trim() !== "").map(customerOf),
      },
      "Saved: the guard uses it from the next send",
    );
  const area = (key: keyof typeof draft, label: string, placeholder: string) => (
    <textarea aria-label={label} rows={3} placeholder={placeholder} value={draft[key]} disabled={!props.admin} onChange={(e) => setDraft({ ...draft, [key]: e.target.value })} />
  );
  return (
    <div className="testing-safely">
      <p className={t.holds ? "ok banner" : "hint"} role="status">
        {t.holds
          ? `This is a ${t.environment} workspace: its runs reach only the people below. Every other send is held, with what it would have sent.`
          : "This workspace's sends go as they always do: only a workspace marked development or test (Settings, Environment) holds them. Its test customers are known all the same."}
      </p>
      <h3>The test list</h3>
      <div className="set-row">
        <div className="set-name">
          <span>Phone numbers</span>
          <span className="hint">With the country code, one to a line</span>
        </div>
        <div className="set-control">{area("phones", "Phone numbers", "+1 555 0111")}</div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>E-mail addresses</span>
          <span className="hint">One to a line</span>
        </div>
        <div className="set-control">{area("emails", "E-mail addresses", "owner@shop.example")}</div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>Domains</span>
          <span className="hint">Any address there</span>
        </div>
        <div className="set-control">{area("domains", "Domains", "team.example")}</div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>Chats</span>
          <span className="hint">Chat ids, channels, rooms, as the service names them</span>
        </div>
        <div className="set-control">{area("chats", "Chats", "#bookings-test")}</div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>Mark test sends</span>
          <span className="hint">[TEST] at the start of the text, the subject, an event's title</span>
        </div>
        <div className="set-control">
          <label className={`on-off${t.mark ? " on" : ""}`}>
            <span className="switch small">
              <input type="checkbox" aria-label="Mark test sends" checked={t.mark} disabled={!props.admin} onChange={(e) => save({ mark: e.target.checked }, e.target.checked ? "Saved: test sends are marked" : "Saved: test sends are not marked")} />
              <span />
            </span>
            {t.mark ? "On" : "Off"}
          </label>
        </div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>Let these hosts through</span>
          <span className="hint">Messaging services an HTTP step may reach all the same; an app's action is still checked</span>
        </div>
        <div className="set-control">{area("hosts", "Let these hosts through", "api.twilio.com")}</div>
      </div>
      <h3>Test customers</h3>
      <div className="set-row">
        <div className="set-name">
          <span>Made-up people you test with</span>
          <span className="hint">One to a line: a name; then phone numbers, addresses, ids</span>
        </div>
        <div className="set-control">{area("customers", "Test customers", "ZZ Test; +1 555 0142; zz.test@shop.example; crm-0042")}</div>
      </div>
      {props.admin && (
        <div className="set-said">
          <button className="primary" onClick={saveList}>
            Save
          </button>
        </div>
      )}
      {note && (
        <div className="set-said">
          <span className={note.ok ? "ok set-note" : "error set-note"} role="status">
            {note.text}
          </span>
        </div>
      )}
      <HeldLately held={held} seen={seen} />
      {t.holds && props.canEdit && <TryTheGuard kept={t.checks.length} />}
    </div>
  );
}

function HeldLately(props: { held: Held | null; seen: Seen | null }) {
  return (
    <>
      <h3>The last day</h3>
      {props.held && (
        <p className="hint">
          {props.held.held === 0 ? "No send held." : `${props.held.held} send${props.held.held === 1 ? "" : "s"} held: `}
          {props.held.workflows.map((w) => `${w.name} (${w.held})`).join(", ")}
        </p>
      )}
      {props.seen && props.seen.workflows.length > 0 && (
        <ul className="hint" aria-label="Test customers met">
          {props.seen.workflows.map((w) => (
            <li key={w.id} className={w.drift ? "error" : ""}>
              {w.name}: {w.runs} run{w.runs === 1 ? "" : "s"} for a test customer, {w.sends} send{w.sends === 1 ? "" : "s"} to one
              {w.drift ? " - not tagged test" : ""}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

function TryTheGuard(props: { kept: number }) {
  const [workflows, setWorkflows] = useState<WorkflowSummary[]>([]);
  const [chosen, setChosen] = useState("");
  const [input, setInput] = useState("{}");
  const [label, setLabel] = useState("");
  const [result, setResult] = useState<{ passed: boolean; checks: GuardCheck[] } | null>(null);
  const [trouble, setTrouble] = useState("");
  useEffect(() => {
    api
      .workflows()
      .then((w) => {
        setWorkflows(w);
        setChosen((c) => c || w[0]?.id || "");
      })
      .catch(() => setWorkflows([]));
  }, []);
  const run = async (asked: Parameters<typeof testingApi.tryGuard>[0]) => {
    setTrouble("");
    setResult(null);
    try {
      setResult(await testingApi.tryGuard(asked));
    } catch (err) {
      setTrouble(err instanceof Error ? err.message : "cannot try it");
    }
  };
  const tryIt = (keep: boolean) => {
    let given: unknown;
    try {
      given = JSON.parse(input || "{}");
    } catch {
      setTrouble("The record is not JSON");
      return;
    }
    void run({ workflow: chosen, input: given, label, keep });
  };
  return (
    <>
      <h3>Try the guard</h3>
      <p className="hint">The workflow runs for real here, its phone numbers and addresses made ones not on the list (+1 555 0100): every send should be held.</p>
      <div className="set-row">
        <div className="set-name">
          <span>Workflow</span>
        </div>
        <div className="set-control">
          <select aria-label="Workflow to try" value={chosen} onChange={(e) => setChosen(e.target.value)}>
            {workflows.map((w) => (
              <option key={w.id} value={w.id}>
                {w.name}
              </option>
            ))}
          </select>
        </div>
      </div>
      <div className="set-row">
        <div className="set-name">
          <span>The record it runs on</span>
          <span className="hint">JSON: a new customer's, or a returning one's</span>
        </div>
        <div className="set-control">
          <textarea aria-label="The record it runs on" rows={3} value={input} onChange={(e) => setInput(e.target.value)} />
          <input aria-label="What the check is of" placeholder="new customer" value={label} onChange={(e) => setLabel(e.target.value)} />
        </div>
      </div>
      <div className="set-said">
        <button disabled={!chosen} onClick={() => tryIt(false)}>
          Try the guard
        </button>
        <button className="quiet" disabled={!chosen} onClick={() => tryIt(true)}>
          Try and keep
        </button>
        {props.kept > 0 && (
          <button className="quiet" onClick={() => void run({ kept: true })}>
            Run the {props.kept} kept check{props.kept === 1 ? "" : "s"}
          </button>
        )}
      </div>
      {trouble && (
        <p className="error" role="alert">
          {trouble}
        </p>
      )}
      {result && (
        <ul aria-label="Guard checks">
          {result.checks.map((c, i) => (
            <li key={i} className={c.passed ? "ok" : "error"}>
              {c.workflow.name}
              {c.label ? ` (${c.label})` : ""}: {c.said}
            </li>
          ))}
        </ul>
      )}
    </>
  );
}

/** A credential's production-account badge, and for those who may change it, its mark. */
export function ProductionMark(props: { credential: CredentialSummary; canEdit: boolean; onChanged: () => void; setTrouble: (t: string) => void }) {
  const c = props.credential;
  const live = c.production || c.recognised?.live === true;
  const mark = async () => {
    try {
      await testingApi.markProduction(c.name, !c.production);
      props.onChanged();
    } catch (err) {
      props.setTrouble(err instanceof Error ? err.message : "cannot mark it");
    }
  };
  return (
    <>
      {live && (
        <span className="badge" title={c.recognised?.live ? `Recognised: ${c.recognised.words}` : "Marked by an admin"}>
          Production account
        </span>
      )}
      {!live && c.recognised && (
        <span className="badge" title={`Recognised: ${c.recognised.words}`}>
          Test account
        </span>
      )}
      {props.canEdit && (
        <button className="quiet" onClick={mark} title="A development or test workspace refuses to run a step with a production account">
          {c.production ? "Not a production account" : "Mark production account"}
        </button>
      )}
    </>
  );
}
