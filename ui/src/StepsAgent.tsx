// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The AI agent step: its model, instructions and goal; its tools, each a name, what it does, the step it runs and the
// arguments the model fills, and whether it may run; its memory, the shape of its answer, and its limits. And what a
// run of it did: every turn and every tool call.

import { BrowseToolBody } from "./StepsBrowser"; // browser
import { Area, CredentialPicker, Expr, JsonField, KINDS, ModelPicker, Text } from "./Steps";
import { ModelFallback, ModelFiles } from "./StepsModelMore";
import { AgentKits, hasServer, isKit } from "./StepsAgentKits"; // the think tool, MCP servers' tools
import { catalogApp } from "./StepsApps";
import { WorkflowPicker } from "./StepsMore";
import { MemoryStoreFields } from "./memoryStores"; // vector stores
import { EmbedFields } from "./StepsRetrieval"; // memory by meaning
import { GuardFields } from "./StepsGuard"; // guards
import { TableToolBody, freshTableTool, isTableTool, namesOf, tableToolWrites } from "./StepsAgentTable"; // a data table as a tool
import type { StepRun } from "./api";

type Fields = Record<string, unknown>;
type Put = (name: string, value: unknown) => void;
type Tool = Record<string, unknown> & { name?: string; description?: string; parameters?: unknown };

/** What a tool may run, beside the apps' actions: each with the body a new one starts with. */
const TOOL_KINDS: { kind: string; label: string; body: () => unknown }[] = [
  { kind: "http", label: "HTTP request", body: () => ({ method: "GET", url: 'https://example.com/items/{{ args.id }}' }) },
  { kind: "run_workflow", label: "Another workflow", body: () => ({ workflow: "" }) },
  { kind: "javascript", label: "JavaScript", body: () => "return { answer: args };" },
  { kind: "python", label: "Python", body: () => "result = args" },
  { kind: "agent", label: "Another agent", body: () => ({ credential: "", instructions: "" }) },
  { kind: "browse", label: "A browser", body: () => ({ start: "" }) }, // browser
  { kind: "a2a_agent", label: "An agent elsewhere (A2A)", body: () => ({ url: "" }) },
  { kind: "table", label: "A data table", body: freshTableTool },
];
const NOT_KIND = ["name", "description", "parameters", "handoff"];

/** A new agent step. */
export function agentStep(name: string) {
  return {
    name,
    agent: {
      credential: "",
      instructions: "You are a helpful assistant. Use the tools when they help.",
      input: "{{ value.text }}",
      tools: [],
    },
  };
}

/** The kind of step a tool runs. */
export function toolKind(tool: Tool): string {
  return Object.keys(tool).find((k) => !NOT_KIND.includes(k)) ?? "http";
}

function kindLabel(kind: string, tool: Tool): string {
  if (kind === "table" && !isTableTool(tool)) return "A table step";
  return TOOL_KINDS.find((k) => k.kind === kind)?.label ?? catalogApp(kind)?.name ?? kind;
}

/** The apps whose actions a tool may run. */
function appKinds(): { kind: string; label: string }[] {
  return KINDS.filter((k) => catalogApp(k.kind)).map((k) => ({ kind: k.kind, label: k.label }));
}

function freshTool(kind: string, taken: string[]): Tool {
  let n = 1;
  while (taken.includes(`tool_${n}`)) n++;
  const app = catalogApp(kind);
  const body = app ? { credential: "", ...(app.default_action ? {} : { action: app.actions[0]?.name }) } : TOOL_KINDS.find((k) => k.kind === kind)?.body();
  if (kind === "table") return { name: `tool_${n}`, description: "", table: freshTableTool() };
  const parameters =
    kind === "http"
      ? { type: "object", properties: { id: { type: "string", description: "The item's id" } }, required: ["id"] }
      : kind === "javascript" || kind === "python" || kind === "run_workflow"
        ? { type: "object", properties: {} }
        : undefined;
  return { name: `tool_${n}`, description: "", ...(parameters ? { parameters } : {}), [kind]: body };
}

export function AgentBody({ fields, set, setBody }: { fields: Fields; set: Put; setBody: (b: unknown) => void }) {
  const all = (Array.isArray(fields.tools) ? fields.tools : []) as unknown[];
  const tools = all.filter((t) => !isKit(t)) as Tool[];
  const kits = all.filter(isKit);
  const allow = Array.isArray(fields.allow) ? (fields.allow as string[]) : null;
  // The tools each of whose calls a person approves first: a list, or the list as `tools` beside how long a run waits
  // for the answer and the approval page's own words, kept as they are.
  const approveSet = fields.approve && typeof fields.approve === "object" && !Array.isArray(fields.approve) ? (fields.approve as Fields) : null;
  const approve = Array.isArray(fields.approve)
    ? (fields.approve as string[])
    : Array.isArray(approveSet?.tools)
      ? (approveSet.tools as string[])
      : [];
  const names = tools.map((t) => String(t.name ?? ""));
  // The tools, which may run and which ask a person first, in one change: every tool may run unless some may not.
  // An MCP server's tools are known when the run starts: names in allow and approve that are not a step's are kept
  // for them. A data table's tool is named by its own name or an action's; a person is asked first only before a
  // write.
  const writeTools = (next: Tool[], nextAllow: string[] | null = allow, nextKits: unknown[] = kits, nextApprove: string[] = approve) => {
    const served = hasServer(nextKits);
    const kept = nextAllow?.filter((n) => served || next.some((t) => namesOf(t).includes(n))) ?? null;
    const asked = nextApprove.filter((n) => served || next.some((t) => namesOf(t).includes(n) && (!isTableTool(t) || tableToolWrites(t))));
    const body: Fields = { ...fields, tools: [...next, ...nextKits] };
    // Every tool may run - a data table's each action - when allow leaves none out: then it is not written.
    const everyOne = kept !== null && next.every((t) => kept.includes(String(t.name ?? "")) || (isTableTool(t) && namesOf(t).slice(1).every((n) => kept.includes(n))));
    if (kept && (served || !everyOne)) body.allow = kept;
    else delete body.allow;
    if (asked.length > 0) body.approve = approveSet ? { ...approveSet, tools: asked } : asked;
    else delete body.approve;
    setBody(body);
  };
  const setAsksFirst = (name: string, on: boolean) =>
    writeTools(tools, allow, kits, on ? [...new Set([...approve, name])] : approve.filter((n) => n !== name));
  // How long a run waits for a person's answer: the default (7 days) leaves approve a list.
  const approvalWait = typeof approveSet?.timeout === "string" ? approveSet.timeout : "";
  const setApprovalWait = (wait: string) => {
    const rest: Fields = { ...(approveSet ?? {}), tools: approve };
    if (wait.trim()) rest.timeout = wait.trim();
    else delete rest.timeout;
    setBody({ ...fields, approve: Object.keys(rest).length > 1 ? rest : approve });
  };
  const guard = fields.guard && typeof fields.guard === "object" ? (fields.guard as Fields) : null; // guards
  const mayRun = (tool: Tool) => allow === null || namesOf(tool).some((n) => allow.includes(n));
  const setMayRun = (name: string, on: boolean) => {
    const now = allow ?? names;
    writeTools(tools, on ? [...new Set([...now, name])] : now.filter((n) => n !== name));
  };
  const memory = fields.memory && typeof fields.memory === "object" ? (fields.memory as Fields) : null;
  const schema = fields.output && typeof fields.output === "object" ? (fields.output as Fields).schema : undefined;
  const outputKind = schema !== undefined ? "schema" : fields.output === "json" ? "json" : "text";
  // Whether the model may think first: off (left out), its service's own way (true), or a way its service takes.
  const thinking = fields.thinking === true ? "true" : typeof fields.thinking === "string" && fields.thinking !== "false" ? fields.thinking : "";
  const number = (name: string) => (
    <label className="narrow" key={name}>
      {name.replace(/_/g, " ")}
      <input
        type="number"
        min={name === "max_tool_calls" ? 0 : 1}
        value={String(fields[name] ?? "")}
        onChange={(e) => set(name, e.target.value === "" ? undefined : Number(e.target.value))}
      />
    </label>
  );
  return (
    <>
      <div className="row top">
        <CredentialPicker kind="agent" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
        <ModelPicker credential={String(fields.credential ?? "")} value={String(fields.model ?? "")} onChange={(v) => set("model", v || undefined)} />
        <label className="narrow">
          Thinking
          <select value={thinking} onChange={(e) => set("thinking", e.target.value === "" ? undefined : e.target.value === "true" ? true : e.target.value)}>
            <option value="">off</option>
            <option value="true">as its service does</option>
            <option value="adaptive">adaptive</option>
            {!["", "true", "adaptive"].includes(thinking) && <option value={thinking}>{thinking}</option>}
          </select>
        </label>
      </div>
      <Area label="Instructions" hint="how the agent behaves and when to use which tool" value={String(fields.instructions ?? "")} onChange={(v) => set("instructions", v || undefined)} />
      <Area label="Input" hint="its goal in each run, text, with formulas in {{ }}" value={String(fields.input ?? "")} onChange={(v) => set("input", v)} />
      <ModelFiles fields={fields} set={set} />
      <p className="field-label">Tools</p>
      <p className="hint">Each turn the model chooses tools to call, or answers. A tool reads what the model gives it as args (args.id); untick one it may not run yet.</p>
      <ol className="tools-list">
        {tools.map((tool, i) => (
          <ToolCard
            key={i}
            tool={tool}
            mayRun={mayRun(tool)}
            onMayRun={(on) => setMayRun(String(tool.name ?? ""), on)}
            asksFirst={approve.includes(String(tool.name ?? ""))}
            onAsksFirst={(on) => setAsksFirst(String(tool.name ?? ""), on)}
            onChange={(next) => {
              const rename = (list: string[]) => list.map((n) => (n === tool.name ? String(next.name) : n));
              const renamed = next.name !== tool.name && allow ? rename(allow) : allow;
              writeTools(
                tools.map((t, j) => (j === i ? next : t)),
                renamed,
                kits,
                next.name !== tool.name ? rename(approve) : approve,
              );
            }}
            onRemove={() => writeTools(tools.filter((_, j) => j !== i))}
          />
        ))}
      </ol>
      {approve.length > 0 && (
        <label className="narrow">
          An approval waits up to
          <input placeholder="7d" value={approvalWait} onChange={(e) => setApprovalWait(e.target.value)} />
        </label>
      )}
      <label className="narrow">
        Add a tool
        <select
          aria-label="Add a tool"
          value=""
          onChange={(e) => {
            if (!e.target.value) return;
            // A new tool may run, until it is unticked.
            const added = freshTool(e.target.value, names);
            writeTools([...tools, added], allow && [...allow, String(added.name)]);
          }}
        >
          <option value="">choose what it runs</option>
          {TOOL_KINDS.map((k) => (
            <option key={k.kind} value={k.kind}>
              {k.label}
            </option>
          ))}
          {appKinds().map((k) => (
            <option key={k.kind} value={k.kind}>
              {k.label} (an action)
            </option>
          ))}
        </select>
      </label>
      <AgentKits kits={kits} onChange={(next) => writeTools(tools, allow, next)} />
      <PlanFirst plan={fields.plan} set={(p) => set("plan", p)} />
      <details className="more" open={memory !== null}>
        <summary>Memory</summary>
        <label className="check">
          <input
            type="checkbox"
            checked={memory !== null}
            onChange={(e) => set("memory", e.target.checked ? { key: "{{ value.chat_id }}", window: 10 } : undefined)}
          />
          Remember each conversation between runs
        </label>
        {memory && (
          <>
            <div className="row">
              <Text label="Whose conversation" value={String(memory.key ?? "")} onChange={(v) => set("memory", { ...memory, key: v })} placeholder="=value.chat_id" />
              <label className="narrow">
                Last turns kept
                <input type="number" min={1} max={50} value={String(memory.window ?? 10)} onChange={(e) => set("memory", { ...memory, window: Number(e.target.value) })} />
              </label>
              <Text label="Forget after" value={String(memory.forget_after ?? "")} onChange={(v) => set("memory", { ...memory, forget_after: v || undefined })} placeholder="30d" />
            </div>
            <Expr label="Start afresh when" value={String(memory.clear ?? "")} onChange={(v) => set("memory", { ...memory, clear: v || undefined })} />
            <label className="check">
              <input type="checkbox" checked={memory.masked === false} onChange={(e) => set("memory", { ...memory, masked: e.target.checked ? false : undefined })} />
              Keep it as said, personal data and secrets among it
            </label>
            <p className="hint">
              Unticked, it is kept as the model was shown it: e-mail addresses, phone numbers, cards and keys as placeholders, which a later run's tools cannot be given.
            </p>
            <MemoryStoreFields memory={memory} put={(m) => set("memory", m)} /> {/* vector stores */}
            <MemoryByMeaning memory={memory} put={(m) => set("memory", m)} />
          </>
        )}
      </details>
      <details className="more" open={guard !== null}>
        <summary>Guard</summary>
        <label className="check">
          <input type="checkbox" checked={guard !== null} onChange={(e) => set("guard", e.target.checked ? { mask: "personal" } : undefined)} />
          Check the input and the answer
        </label>
        {guard && (
          <>
            <GuardFields fields={guard} put={(g) => set("guard", g)} agent />
            <Text label="Answer when refused" value={String(guard.refusal ?? "")} onChange={(v) => set("guard", { ...guard, refusal: v || undefined })} placeholder="I can't help with that." />
            <label className="check">
              <input
                type="checkbox"
                checked={guard.tool_results !== undefined && guard.tool_results !== false}
                onChange={(e) => set("guard", { ...guard, tool_results: e.target.checked ? true : undefined })}
              />
              Check each tool's result too, before the model reads it
              {typeof guard.tool_results === "object" && guard.tool_results !== null ? " (with rules of its own, set in YAML)" : ""}
            </label>
            <p className="hint">
              Masked as the guard masks, and withheld - the model told why - when its refuse rules match. Topics are not judged on a result. A result is always given to the model as data, never
              instructions; this does not stop a model from following what it says: Allow and Approve are what limit an agent.
            </p>
          </>
        )}
      </details>
      <details className="more" open={outputKind !== "text"}>
        <summary>Answer</summary>
        <label className="narrow">
          Answer as
          <select
            value={outputKind}
            onChange={(e) =>
              set("output", e.target.value === "text" ? undefined : e.target.value === "json" ? "json" : { schema: { type: "object", properties: {} } })
            }
          >
            <option value="text">text</option>
            <option value="json">JSON</option>
            <option value="schema">JSON matching a schema</option>
          </select>
        </label>
        {outputKind === "schema" && <JsonField label="Schema" value={schema} onChange={(v) => set("output", { schema: v })} />}
        {outputKind !== "text" && <p className="hint">Checked when it answers; one more turn to put a wrong answer right.</p>}
      </details>
      <details className="more">
        <summary>Limits</summary>
        <div className="row">
          {["max_turns", "max_tool_calls", "max_tokens", "max_total_tokens"].map(number)}
          <Text label="Time" value={String(fields.timeout ?? "")} onChange={(v) => set("timeout", v || undefined)} placeholder="5m" />
          <label className="narrow">
            Most it may cost
            <input
              inputMode="decimal"
              placeholder="no most"
              value={String(fields.max_cost ?? "")}
              onChange={(e) => set("max_cost", e.target.value.trim() === "" ? undefined : Number.isNaN(Number(e.target.value)) ? e.target.value : Number(e.target.value))}
            />
          </label>
        </div>
        <p className="hint">
          Most it may cost (max_cost): in a run, in the currency of the installation&apos;s price list, checked before each turn. Its model needs a price in the list, or it is
          not asked.
        </p>
        <p className="hint">
          By default 10 turns, 20 tool calls, 1,024 tokens an answer (16,000 with thinking on, its thinking among them), 200,000 in all, and 5 minutes.
        </p>
        <label className="check">
          <input type="checkbox" checked={fields.cache !== "off" && fields.cache !== false} onChange={(e) => set("cache", e.target.checked ? undefined : "off")} />
          Mark where each turn's request begins the same, for the model's service to keep in its cache
        </label>
        <p className="hint">Where the service takes such marks: the instructions, and the conversation so far while the model may still call a tool. A service writes to its cache only what is long enough.</p>
      </details>
      <ModelFallback fields={fields} set={set} />
    </>
  );
}

/** plan, then run it: the whole plan first - every call, in order - its calls made without the model. */
function PlanFirst(props: { plan: unknown; set: (p: unknown) => void }) {
  const on = props.plan === true || (typeof props.plan === "object" && props.plan !== null);
  const plan = (typeof props.plan === "object" && props.plan !== null ? props.plan : {}) as Record<string, unknown>;
  const put = (key: string, value: string) => {
    const next: Record<string, unknown> = { ...plan };
    if (value.trim() === "") delete next[key];
    else next[key] = Number(value);
    props.set(Object.keys(next).length ? next : true);
  };
  return (
    <details className="more" open={on}>
      <summary>Plan first</summary>
      <label className="check">
        <input type="checkbox" checked={on} onChange={(e) => props.set(e.target.checked ? true : undefined)} />
        Make the whole plan first, then have its calls made in order
      </label>
      {on && (
        <div className="row">
          <label className="narrow">
            Most calls in a plan
            <input type="number" min={1} max={20} placeholder="8" value={String(plan.max_steps ?? "")} onChange={(e) => put("max_steps", e.target.value)} />
          </label>
          <label className="narrow">
            New plans after a failure
            <input type="number" min={0} max={3} placeholder="1" value={String(plan.replans ?? "")} onChange={(e) => put("replans", e.target.value)} />
          </label>
        </div>
      )}
      <p className="hint">
        The model calls every tool its plan needs in one answer; the calls are made in that order without it, and it answers from what they gave, with no more calls. A call that fails stops the ones after
        it, and the model may make a new plan for what is left. Allow and Approve hold for each call as ever.
      </p>
    </details>
  );
}

function ToolCard(props: {
  tool: Tool;
  mayRun: boolean;
  onMayRun: (on: boolean) => void;
  asksFirst: boolean;
  onAsksFirst: (on: boolean) => void;
  onChange: (t: Tool) => void;
  onRemove: () => void;
}) {
  const { tool } = props;
  const kind = toolKind(tool);
  // A data table the model uses itself: its arguments are made from the table's columns, and it is not tried again.
  const tableTool = kind === "table" && isTableTool(tool);
  // A command's or a server's calls are approved by a person already; a browser says what it approves itself; a data
  // table that only reads changes nothing.
  const approves = !["command", "ssh", "browse"].includes(kind) && (!tableTool || tableToolWrites(tool));
  // An agent's tool may be handed the conversation; an A2A agent's arguments are its own (the message).
  const handsOff = kind === "agent" || kind === "a2a_agent";
  const ownArguments = kind === "browse" || kind === "a2a_agent" || tableTool;
  const retry = (tool.retry && typeof tool.retry === "object" ? tool.retry : {}) as { attempts?: number; wait?: string };
  const body = tool[kind];
  const fields = (body && typeof body === "object" ? body : {}) as Fields;
  const setBody = (value: unknown) => props.onChange({ ...tool, [kind]: value });
  const setField = (name: string, value: unknown) => {
    const next: Fields = { ...fields, [name]: value };
    if (value === undefined) delete next[name];
    setBody(next);
  };
  const app = catalogApp(kind);
  return (
    <li className="tool">
      <div className="row">
        <input
          className="name"
          aria-label="Tool name"
          data-plain
          value={String(tool.name ?? "")}
          onChange={(e) => props.onChange({ ...tool, name: e.target.value.replace(/[^A-Za-z0-9_-]/g, "_") })}
        />
        <span className="kind-chip">{kindLabel(kind, tool)}</span>
        <label className="check">
          <input type="checkbox" checked={props.mayRun} onChange={(e) => props.onMayRun(e.target.checked)} />
          may run
        </label>
        {approves && (
          <label className="check" title="Each call waits for a person to approve it: the run waits on an approval page, or - where it cannot wait - asks in the studio">
            <input type="checkbox" checked={props.asksFirst} onChange={(e) => props.onAsksFirst(e.target.checked)} />
            {tableTool ? "asks a person before each change" : "asks a person first"}
          </label>
        )}
        <button className="icon-button remove" title="Remove the tool" aria-label="Remove the tool" onClick={props.onRemove}>
          ✕
        </button>
      </div>
      <Text label="What it does" value={String(tool.description ?? "")} onChange={(v) => props.onChange({ ...tool, description: v })} placeholder="for the model to choose it by" wide />
      {kind === "http" && (
        <div className="row">
          <label className="narrow">
            Method
            <select value={String(fields.method ?? "GET")} onChange={(e) => setField("method", e.target.value)}>
              {["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => (
                <option key={m}>{m}</option>
              ))}
            </select>
          </label>
          <Text label="URL" value={String(fields.url ?? "")} onChange={(v) => setField("url", v)} wide />
        </div>
      )}
      {kind === "browse" && <BrowseToolBody fields={fields} setField={setField} />} {/* browser */}
      {tableTool && <TableToolBody fields={fields} setBody={setBody} />}
      {kind === "run_workflow" && <WorkflowPicker label="Workflow" value={String(fields.workflow ?? "")} onChange={(v) => setField("workflow", v)} />}
      {(kind === "javascript" || kind === "python") && (
        <Area label="Code" hint={kind === "javascript" ? "given args; return the result" : "given args; set result"} value={typeof body === "string" ? body : String(fields.code ?? "")} onChange={setBody} />
      )}
      {kind === "agent" && (
        <>
          <CredentialPicker kind="agent" value={String(fields.credential ?? "")} onChange={(v) => setField("credential", v)} />
          <Area label="Its instructions" value={String(fields.instructions ?? "")} onChange={(v) => setField("instructions", v || undefined)} />
          <p className="hint">
            {tool.handoff === true
              ? "It goes on with the conversation: the person's message and the turns remembered before it."
              : "The model gives it its task as args.input."}
          </p>
        </>
      )}
      {kind === "a2a_agent" && (
        <>
          <div className="row">
            <Text label="Its A2A address" value={String(fields.url ?? "")} onChange={(v) => setField("url", v)} placeholder="https://agents.example.com/a2a or its /.well-known/agent-card.json" wide />
            <CredentialPicker kind="a2a_agent" optional value={String(fields.credential ?? "")} onChange={(v) => setField("credential", v || undefined)} />
          </div>
          <p className="hint">The model writes it a message; its answer comes back as text. Spoken as A2A 1.0, over JSON-RPC.</p>
        </>
      )}
      {handsOff && (
        <label className="check">
          <input type="checkbox" checked={tool.handoff === true} onChange={(e) => props.onChange({ ...tool, handoff: e.target.checked ? true : undefined })} />
          Hand the conversation over: its answer is the step&apos;s
        </label>
      )}
      {app && (
        <>
          <div className="row">
            <CredentialPicker kind={kind} value={String(fields.credential ?? "")} onChange={(v) => setField("credential", v)} />
            {app.actions.length > 1 && (
              <label>
                Action
                <select value={String(fields.action ?? app.default_action ?? "")} onChange={(e) => setField("action", e.target.value)}>
                  {app.actions.map((a) => (
                    <option key={a.name} value={a.name}>
                      {a.label}
                      {a.write ? "" : " (reads)"}
                    </option>
                  ))}
                </select>
              </label>
            )}
          </div>
          <p className="hint">The model fills the action's inputs this step does not give.</p>
        </>
      )}
      <details hidden={ownArguments}>
        <summary>Arguments the model fills</summary>
        <JsonField
          label="JSON schema"
          value={tool.parameters ?? { type: "object", properties: {} }}
          onChange={(v) => props.onChange({ ...tool, parameters: v })}
        />
      </details>
      {!ownArguments && (
        <details className="more">
          <summary>When it fails</summary>
          <p className="hint">Tried again after a wait before the model is told: a service busy for a moment.</p>
          <div className="row">
            <label className="narrow">
              Tries
              <input
                type="number"
                min={1}
                max={10}
                value={retry.attempts ?? 1}
                onChange={(e) => props.onChange({ ...tool, retry: { ...retry, attempts: Number(e.target.value) } })}
              />
            </label>
            <label className="narrow">
              Wait between
              <input value={retry.wait ?? "1s"} onChange={(e) => props.onChange({ ...tool, retry: { ...retry, wait: e.target.value } })} />
            </label>
          </div>
        </details>
      )}
    </li>
  );
}

type Turn = { turn: number; ms: number; prompt_tokens?: number | null; completion_tokens?: number | null; tool_calls?: string[] };
type Call = { turn: number; tool: string; arguments: unknown; result: unknown; ms: number; error?: string };

/** An agent's run: each tool call - what it was given, what came back, how long it took - and each turn's tokens. */
export function AgentCalls({ step }: { step: StepRun }) {
  const r = (step.result ?? {}) as { turns?: Turn[]; calls?: Call[]; memory?: { recalled?: number; kept?: number; cleared?: boolean; error?: string }; exchange?: Exchange; test?: string };
  const calls = r.calls ?? [];
  const turns = r.turns ?? [];
  return (
    <div className="agent-calls">
      {calls.length > 0 && (
        <table className="runs">
          <thead>
            <tr>
              <th>Turn</th>
              <th>Tool</th>
              <th>Given</th>
              <th>Gave back</th>
              <th>Time</th>
            </tr>
          </thead>
          <tbody>
            {calls.map((c, i) => (
              <tr key={i} className={c.error ? "bad" : undefined}>
                <td>{c.turn}</td>
                <td>{c.tool}</td>
                <td>
                  <code>{JSON.stringify(c.arguments)}</code>
                </td>
                <td>{c.error ? <span className="error">{c.error}</span> : <code>{typeof c.result === "string" ? c.result : JSON.stringify(c.result)}</code>}</td>
                <td>{c.ms} ms</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <p className="chips">
        <span>
          {turns.length} turn{turns.length === 1 ? "" : "s"}
        </span>
        <span>
          {calls.length} tool call{calls.length === 1 ? "" : "s"}
        </span>
        {r.memory && (
          <span>
            {r.memory.cleared ? "memory cleared" : `remembered ${r.memory.recalled ?? 0}`}, kept {r.memory.kept ?? 0}
          </span>
        )}
        {r.memory?.error && <span className="warn">memory not kept: {r.memory.error}</span>}
        {r.test && <span>{r.test}</span>}
      </p>
      <WholeExchange exchange={r.exchange} />
    </div>
  );
}

/** The whole exchange of an agent's run, kept where the installation keeps run data: every message, uncut. */
type Exchange = { messages: { role: string; content?: unknown; tool_calls?: unknown }[]; masked: boolean; limit_bytes: number; left_out?: number };

function WholeExchange({ exchange }: { exchange?: Exchange }) {
  if (!exchange?.messages?.length) return null;
  const text = (v: unknown) => (typeof v === "string" ? v : JSON.stringify(v, null, 2));
  return (
    <details className="agent-exchange">
      <summary>
        The whole exchange: {exchange.messages.length} messages
        {exchange.masked ? ", masked as the requests to the model were" : ", as it was sent (masking of model calls is off)"}
        {exchange.left_out ? `, ${exchange.left_out} left out to stay within ${Math.round(exchange.limit_bytes / 1024)} KiB` : ""}
      </summary>
      {exchange.messages.map((m, i) => (
        <div key={i} className="agent-message">
          <strong>{m.role}</strong>
          {m.content != null && m.content !== "" && <pre>{text(m.content)}</pre>}
          {m.tool_calls != null && <pre>{text(m.tool_calls)}</pre>}
        </div>
      ))}
    </details>
  );
}

/** A memory looked through by meaning: more turns kept, each with its message's vector, and the older ones nearest a
 * run's message given back before the last ones. */
function MemoryByMeaning(props: { memory: Record<string, unknown>; put: (m: Record<string, unknown>) => void }) {
  const written = props.memory.by_meaning;
  const by = written && typeof written === "object" ? (written as Record<string, unknown>) : null;
  const put = (b: Record<string, unknown> | undefined) => props.put({ ...props.memory, by_meaning: b });
  return (
    <>
      <label className="check">
        <input type="checkbox" checked={by !== null} onChange={(e) => put(e.target.checked ? { embed_with: "", top_k: 3, keep: 100 } : undefined)} />
        Also give back the older turns nearest each message, by meaning
      </label>
      {by && (
        <>
          <EmbedFields fields={by} set={(name, value) => put({ ...by, [name]: value })} what="Vectors from" />
          <div className="row">
            <label className="narrow">
              Older turns given back
              <input type="number" min={1} max={20} value={String(by.top_k ?? 3)} onChange={(e) => put({ ...by, top_k: Number(e.target.value) })} />
            </label>
            <label className="narrow">
              Turns kept to look through
              <input type="number" min={2} max={1000} value={String(by.keep ?? 100)} onChange={(e) => put({ ...by, keep: Number(e.target.value) })} />
            </label>
          </div>
          <p className="hint">
            Each run&apos;s message is made a vector by the credential&apos;s embedding model, masked as every request is, and kept with its turn: in the same place, under the same
            key, forgotten with it. The model is never sent the vectors.
          </p>
        </>
      )}
    </>
  );
}
