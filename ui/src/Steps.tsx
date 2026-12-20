// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The steps of a workflow, as cards: each kind with its own fields; branches and loops hold steps of their own.

import { StepCredential } from "./StepCredential"; // a credential made, connected and checked in the step's window
import { createContext, useContext, useEffect, useState, type ReactNode } from "react";
import { Grow, InStepWindow } from "./Grow";
import { MappingValue, withoutRow, type Kind } from "./MappingValue";
import { Sym } from "./Sym";
import { JsonEditor } from "./JsonEditor";
import { api, type CredentialSummary, type Step } from "./api";
import { Icon } from "./flow/Icon";
import { FAMILY } from "./flow/look";
import { MoveMenu, StepNav, type StepNavigation, type StepPlace } from "./flow/StepTools";
import { MORE_KINDS, MoreBody } from "./StepsMore";
import { AppBody, appStep, catalogApp, remember } from "./StepsApps";
import { AI_STEP_KINDS, AiStepBody, SchemaField, freshAi } from "./StepsAi"; // more AI steps
import { aiInnerLists } from "./flow/aiBranches"; // more AI steps
import { parallelBranches, withBranches } from "./flow/parallelBranches"; // steps that go at the same time
import { McpBody } from "./StepsMcp"; // MCP
import { DeviceBody, freshDevice } from "./StepsDevices"; // devices
import { RETRIEVAL_KINDS, RetrievalBody, retrievalStep } from "./StepsRetrieval"; // retrieval
import { TABLE_KINDS, TableStepBody } from "./StepsTables"; // data tables
import { FILE_KINDS, FilesBody, HttpFiles, freshFile } from "./StepsFiles"; // files
import { HttpBatch, HttpFromCurl, HttpPages, HttpWay } from "./StepsHttp";
import { STORAGE_KINDS, StorageBody, freshStorage } from "./StepsStorage"; // storage
import { BrowserBody, freshBrowser } from "./StepsBrowser"; // browser
import { WebBody, freshWeb } from "./StepsWeb"; // web
import { ComputerBody, freshComputer } from "./StepsComputer"; // computer use
import { MailboxBody, freshMailbox } from "./StepsMailbox"; // messaging
import { EmailBody, SuppressionBody, freshSuppression } from "./StepsEmail"; // e-mail sent once, suppressed
import { ScriptRuntime } from "./StepsScript"; // this machine's Python and Node.js
import { CommandBody, SshBody, freshCommand, freshSsh } from "./StepsCommands"; // command and SSH
import { DATA_KINDS, DataBody, freshData } from "./StepsData"; // data steps
import { CHAT_KINDS, ChatBody, freshChat } from "./StepsChat"; // chat during a run
import { OWN_API_KINDS, OwnApiBody, freshOwnApi } from "./StepsOwnApi"; // the studio's own API
import type { AppInfo } from "./api";
import { AgentBody, agentStep } from "./StepsAgent"; // AI agents
import { ModelFallback, ModelFiles } from "./StepsModelMore"; // files to the model, fallback models
import { MAKE_KINDS, MAKE_KIND_LIST, MakeBody, freshMake } from "./StepsAiMake"; // transcribe, make_image, speak, make_video
import { MEMORY_KIND, MemoryBody, freshMemory } from "./StepsMemory"; // the memory step
import { GUARD_KIND, GuardBody, freshGuard } from "./StepsGuard"; // guards
import { INTAKE_KIND, IntakeBody, freshIntake } from "./StepsIntake"; // a conversation that fills in fields
import { DATABASE_KINDS, DatabaseBody, DatabaseLimits, SqlValues, freshDatabase, placesHint } from "./StepsDatabases"; // sql databases
import { MONGO_KIND, MongoBody, freshMongo } from "./StepsMongo";
import { LDAP_KIND, LdapBody, freshLdap } from "./StepsLdap";
// forms-and-resume
import { FormStepBody, WaitBody } from "./FormBuilder";

/** The workspace's credentials, for the steps that name one. */
export const CredentialsContext = createContext<CredentialSummary[]>([]);

/** The credential kinds each kind of step takes. */
export const TAKES: Record<string, string[]> = {
  ai: ["ai"],
  embed: ["ai"],
  classify: ["ai"], // more AI steps
  sentiment: ["ai"],
  extract: ["ai"],
  summarise: ["ai"],
  agent: ["ai"], intake: ["ai"], // AI agents, a conversation that fills in fields
  ...Object.fromEntries(MAKE_KINDS.map((k) => [k, ["ai"]])),
  telegram: ["telegram"],
  slack: ["slack", "slack_webhook"],
  discord: ["discord_webhook"],
  teams: ["teams_webhook"],
  google_chat: ["google_chat_webhook"],
  whatsapp: ["whatsapp"],
  http: ["bearer", "header", "basic"],
  webhook: ["basic", "bearer", "header", "jwt"], // webhook sign-ins: what a webhook's callers sign in with
  postgres: ["postgres"],
  mysql: ["mysql"], // sql databases
  sqlserver: ["sqlserver"], // sql databases
  mongodb: ["mongodb"],
  ldap: ["ldap"],
  email: ["smtp"],
  computer: ["vnc"], // computer use
  mcp: ["bearer", "header", "basic"], // MCP
  device_connect: ["nats"], // devices: an agent's devices on Device Connect
  a2a_agent: ["bearer", "header", "basic"], // an agent elsewhere, over A2A
  storage: ["sftp", "ftp", "s3", "azure_blob", "gcs", "dropbox", "box", "box_token", "microsoft_365", "google_drive"], // storage, storage places
  redis: ["redis"], // storage
  mailbox: ["imap"], // messaging
  ssh: ["ssh", "sftp"], // command and SSH
  jwt: ["jwt"], // data steps
};

export const KINDS: { kind: string; label: string; hint: string }[] = [
  { kind: "set", label: "Set fields", hint: "Work out fields from what came in and from earlier steps" },
  { kind: "where", label: "Filter (only if)", hint: "Go on only when a condition is true" },
  { kind: "if", label: "Branch (if / else)", hint: "Take one branch or the other" },
  { kind: "switch", label: "Switch (several ways)", hint: "Take the first case whose condition holds, or the default" },
  { kind: "for_each", label: "Loop (for each)", hint: "Run steps for every item of a list" },
  { kind: "repeat", label: "Repeat until good", hint: "Try steps again until a condition holds, a few times at most" },
  { kind: "rounds", label: "Rounds of changes", hint: "Make something, ask a person about it, and again with the change they ask for" },
  { kind: "parallel", label: "Branches at once", hint: "Run branches of steps at the same time, each its own way" },
  { kind: "list", label: "List tools", hint: "Keep, sort, de-duplicate and limit a list's items" },
  { kind: "group", label: "Group and summarise", hint: "Count, sum, average, least and greatest per group" },
  { kind: "merge", label: "Merge", hint: "Make several lists, or records, one" },
  { kind: "datetime", label: "Date and time", hint: "Read, move and write a time, in a time zone" },
  { kind: "jwt", label: "JSON Web Token", hint: "Sign a token with your key, check one that came in, or read it" }, // data steps
  { kind: "markdown", label: "Markdown and HTML", hint: "Write Markdown as HTML, or HTML as Markdown" }, // data steps
  { kind: "compare", label: "Compare lists", hint: "Two lists, or one with itself last time: what is new, what changed field by field, what is gone" }, // data steps
  { kind: "only_new", label: "Only new items", hint: "Pass on only what no earlier run passed, remembered between runs" }, // data steps
  { kind: "run_data", label: "Save with the run", hint: "Keep a few values with the run - an order's number - to find its runs by" }, // a run's own data
  { kind: "ai", label: "Ask AI", hint: "A model's answer, the same form whatever the model" },
  { kind: "embed", label: "Embed text", hint: "Vectors for search and retrieval" },
  // more AI steps
  { kind: "classify", label: "Classify text", hint: "Sort a text into your categories; each category's steps run" },
  { kind: "sentiment", label: "Sentiment", hint: "Positive, neutral or negative (or your labels), with a score" },
  { kind: "extract", label: "Extract fields", hint: "Named fields with types pulled out of a text, checked" },
  { kind: "summarise", label: "Summarise", hint: "A text, or many, to a length and a style; long ones in pieces" },
  { kind: "agent", label: "AI agent", hint: "A model that uses tools over several turns to reach a goal, with memory" }, // AI agents
  MEMORY_KIND,
  GUARD_KIND,
  INTAKE_KIND,
  ...MAKE_KIND_LIST,
  { kind: "split_text", label: "Split text", hint: "Cut documents into pieces for search" }, // retrieval
  { kind: "vector_store", label: "Vector store", hint: "Keep pieces with their vectors in Postgres or a vector database; find the nearest" }, // retrieval, vector stores
  { kind: "ask_documents", label: "Ask your documents", hint: "An answer from your documents, with its sources" }, // retrieval
  { kind: "lookup", label: "Look up a file", hint: "Find rows in a lookup file" },
  { kind: "table", label: "Data table", hint: "Get, add, update or delete rows of a table" }, // data tables
  { kind: "state", label: "Keep between runs", hint: "Values this workflow keeps from one run to the next" }, // data tables
  { kind: "postgres", label: "Query a database", hint: "SQL on Postgres; with pgvector, the texts nearest a question" },
  { kind: "mysql", label: "MySQL", hint: "SQL on MySQL or MariaDB, its values beside it" }, // sql databases
  { kind: "sqlserver", label: "SQL Server", hint: "SQL on SQL Server or Azure SQL, its values beside it" }, // sql databases
  { kind: "mongodb", label: "MongoDB", hint: "Find, insert, update, delete or aggregate the documents of a collection, on MongoDB or Atlas" },
  { kind: "ldap", label: "LDAP directory", hint: "Search, add, change or delete people and groups in OpenLDAP, Active Directory or another LDAP directory" },
  { kind: "email", label: "Send an e-mail", hint: "Through your own mail server, or a provider you have an account with: once for a key, never to a suppressed address" },
  { kind: "suppression", label: "Suppression list", hint: "Keep bounced, complained and unsubscribed addresses off your sends: from a provider's delivery events, or by hand" },
  { kind: "javascript", label: "Code: JavaScript", hint: "A snippet of your own: return the result" },
  { kind: "python", label: "Code: Python", hint: "A snippet of your own: set result" },
  { kind: "http", label: "HTTP request", hint: "Call any API" },
  { kind: "mcp", label: "MCP tool", hint: "Call a tool of an MCP server, or list its tools" }, // MCP
  { kind: "device_connect", label: "Call a device", hint: "Call one function of a lab instrument, robot or sensor on Device Connect" }, // devices
  { kind: "telegram", label: "Telegram", hint: "Send a Telegram message" },
  { kind: "slack", label: "Slack", hint: "Post to a Slack channel" },
  { kind: "discord", label: "Discord", hint: "Post to a Discord channel" },
  { kind: "teams", label: "Teams", hint: "Post to a Microsoft Teams channel" },
  { kind: "google_chat", label: "Google Chat", hint: "Post to a Google Chat space" },
  { kind: "whatsapp", label: "WhatsApp", hint: "Send a WhatsApp message" },
  { kind: "topic", label: "Write to a topic", hint: "Keep a message for other workflows and apps" },
  { kind: "respond", label: "Respond to webhook", hint: "Answer the webhook's caller with a status and a body" },
  { kind: "run_workflow", label: "Run a workflow", hint: "Run another workflow of this workspace and use its result" },
  { kind: "openduct", label: "OpenDuct", hint: "This workspace's workflows, runs and AI tokens; start a run, turn a workflow on or off" }, // the studio's own API
  { kind: "wait", label: "Wait", hint: "Pause the run for a while, until a time, or for a call to its address" },
  // forms-and-resume
  { kind: "form", label: "Ask with a form", hint: "The run waits for a form to be filled in: its link goes out in a step before" },
  { kind: "approval", label: "Ask for approval", hint: "The run waits for someone to approve or reject" },
  { kind: "chat_message", label: "Chat message", hint: "In a chat's run: say something now, or ask and wait for the reply" }, // chat during a run
  { kind: "stop", label: "Stop", hint: "End the run, or fail it with a reason" },
  // files
  { kind: "extract_file", label: "Extract from a file", hint: "Rows, a value, text or events from CSV, JSON, a spreadsheet, a page, a PDF, a document or a calendar" },
  { kind: "convert", label: "Convert to a file", hint: "A CSV, spreadsheet, JSON, text, RTF, PDF or calendar file made of rows or fields" },
  // A convert step that makes a PDF, offered by its own name: document generation, found where it is looked for.
  { kind: "pdf", label: "Make a PDF", hint: "An invoice, a letter or a report: headings, bold, lists and tables from a template, or a table of rows" },
  { kind: "file_details", label: "File details", hint: "A file's name, type and size; rename it" },
  { kind: "share_file", label: "Share a file by link", hint: "A temporary address for a run's file, for a service that takes a file only by its URL" },
  { kind: "picture", label: "Change a picture", hint: "Resize, crop, convert or compress a photo, add a logo, fit it to a platform; leave out where it was taken" },
  { kind: "read_einvoice", label: "Read an e-invoice", hint: "XRechnung, ZUGFeRD, Factur-X, Peppol: the invoice's fields, lines and totals, checked" },
  { kind: "computer", label: "Use a computer", hint: "A model works a whole desktop from pictures of it: for programs with no API and no web page" }, // computer use
  // storage
  { kind: "storage", label: "Files on a server or a folder", hint: "List, read, write, move, copy or delete files: SFTP, FTP, S3, Azure, Google Cloud, Dropbox, Box, OneDrive, Google Drive, or a folder here" }, // storage places
  { kind: "compress", label: "Zip and unzip", hint: "Pack files into a ZIP, gzip or tar archive, or unpack one" },
  { kind: "redis", label: "Redis", hint: "Get and set values, count, use lists as queues, publish to a channel" },
  { kind: "browser", label: "Use a browser", hint: "Open a page in a real browser and act on it as a person would: sign in, click, read, fetch a file, take a picture or a PDF" }, // browser
  { kind: "web", label: "Read a web page", hint: "A page's text, fields picked by CSS selectors, a site crawled, a sitemap or a feed" }, // web
  { kind: "mailbox", label: "Mailbox (IMAP)", hint: "List, search and read emails of any mailbox, their attachments as files; mark, move or delete them" }, // messaging
  { kind: "command", label: "Run a command", hint: "A program on the machine OpenDuct runs on - one its admin allowed - with its exit code and output" }, // command and SSH
  { kind: "ssh", label: "Run a command over SSH", hint: "A command or a script on another server, with its exit code and output" }, // command and SSH
];

/**
 * The apps OpenDuct has (`/api/apps`): those this page has no form of its own for get one made from their definitions,
 * and join the steps a workflow may add.
 */
export function registerApps(apps: AppInfo[]) {
  for (const app of apps) {
    const own = KINDS.some((k) => k.kind === app.id) && !catalogApp(app.id);
    if (own) continue;
    remember(app);
    if (!KINDS.some((k) => k.kind === app.id)) {
      KINDS.push({ kind: app.id, label: app.name, hint: app.description || app.actions.map((a) => a.label).join(", ") });
    }
    TAKES[app.id] = app.sign_ins.map((s) => s.id);
    if (!FAMILY[app.id]) FAMILY[app.id] = app.category === "messaging" ? "message" : "call";
  }
}

export function kindOf(step: Step): string {
  return Object.keys(step).find((k) => KINDS.some((x) => x.kind === k)) ?? "set";
}

/** A new step of `kind`, named so no other step has its name. */
/**
 * The kinds that reach a service, a model or a server: what can fail for a moment and work the next. Not a video:
 * tried again, it would ask for (and pay for) another one while the first may still be made.
 */
const REACHES_OUTSIDE = new Set([
  "http", "email", "ai", "embed", ...AI_STEP_KINDS, ...MAKE_KINDS.filter((k) => k !== "make_video"), "postgres", ...DATABASE_KINDS, MONGO_KIND, LDAP_KIND, "storage", "redis", "web", "mailbox", "mcp", "device_connect",
  "run_workflow", "telegram", "slack", "discord", "teams", "google_chat", "whatsapp", "vector_store", "ask_documents", "intake",
]);

/** What a new step that reaches outside starts with: three tries, five seconds apart. */
export const FIRST_RETRY = { attempts: 3, wait: "5s" };

/**
 * A new step of a kind, named so no other step has its name. One that reaches outside - a service, a model, an
 * app - starts with a few tries, because the commonest failure is a moment's: a person may take them away, and
 * no longer has to know to add them. An agent does not: tried again, it would do again what its tools already did.
 */
export function fresh(kind: string, taken: Set<string>): Step {
  let n = 1;
  while (taken.has(`${kind}_${n}`)) n++;
  const step = made(kind, `${kind}_${n}`);
  return REACHES_OUTSIDE.has(kind) || catalogApp(kind) ? { ...step, retry: { ...FIRST_RETRY } } : step;
}

function made(kind: string, name: string): Step {
  if (AI_STEP_KINDS.includes(kind)) return freshAi(kind, name); // more AI steps
  if (MAKE_KINDS.includes(kind)) return freshMake(kind, name);
  if (kind === "memory") return freshMemory(name);
  if (kind === "guard") return freshGuard(name);
  if (kind === "intake") return freshIntake(name);
  if (FILE_KINDS.includes(kind)) return freshFile(kind, name); // files
  if (DATABASE_KINDS.includes(kind)) return freshDatabase(kind, name); // sql databases
  if (kind === MONGO_KIND) return freshMongo(name);
  if (kind === LDAP_KIND) return freshLdap(name);
  if (kind === "computer") return freshComputer(name); // computer use
  if (STORAGE_KINDS.includes(kind)) return freshStorage(kind, name); // storage
  if (kind === "browser") return freshBrowser(name); // browser
  if (kind === "web") return freshWeb(name); // web
  if (kind === "mailbox") return freshMailbox(name); // messaging
  if (kind === "suppression") return freshSuppression(name);
  if (kind === "device_connect") return freshDevice(name); // devices
  if (kind === "command") return freshCommand(name); // command and SSH
  if (kind === "ssh") return freshSsh(name); // command and SSH
  if (DATA_KINDS.includes(kind)) return freshData(kind, name); // data steps
  if (CHAT_KINDS.includes(kind)) return freshChat(name); // chat during a run
  if (OWN_API_KINDS.includes(kind)) return freshOwnApi(name); // the studio's own API
  switch (kind) {
    case "set":
      return { name, set: { field: "{{ value.id }}" } };
    case "where":
      return { name, where: "{{ Not(IsBlank(value)) }}" };
    case "email":
      return { name, email: { credential: "", to: "{{ value.email }}", subject: 'Order {{ value.id }}', text: 'Hello {{ value.name }},' } };
    case "javascript":
      return { name, javascript: "// value: what came in; steps: earlier steps' results\nreturn { total: value.lines.reduce((t, l) => t + l.qty * l.price, 0) };" };
    case "python":
      return { name, python: "# value: what came in; steps: earlier steps' results\nresult = {\"total\": sum(l[\"qty\"] * l[\"price\"] for l in value[\"lines\"])}" };
    case "if":
      return { name, if: { when: "{{ value.total > 100 }}", then: [], else: [] } };
    case "for_each":
      return { name, for_each: { items: "{{ value.items }}", steps: [] } };
    case "repeat":
      return { name, repeat: { steps: [], until: "", max: 3 } };
    case "rounds": // its approval at the end of each round
      return { name, rounds: { max: 5, steps: [{ name: `${name}_ok`, approval: { title: "Is this right?", comment: true } }] } };
    case "parallel":
      return { name, parallel: { branches: { first: [], second: [] } } };
    case "switch":
      return {
        name,
        switch: {
          cases: [
            { label: "big", when: "{{ value.total > 500 }}", steps: [] },
            { label: "middling", when: "{{ value.total > 100 }}", steps: [] },
          ],
          default: [],
        },
      };
    case "list":
      return { name, list: { items: "{{ value.items }}", filter: "{{ item.total > 0 }}", sort: "{{ item.total }}", order: "desc", limit: 10 } };
    case "group":
      return { name, group: { items: "{{ value.items }}", by: "{{ item.category }}", sum: { total: "{{ item.total }}" } } };
    case "merge":
      return { name, merge: { of: ["{{ value.items }}", "{{ value.more }}"] } };
    case "datetime":
      return { name, datetime: { value: "{{ value.at }}", timezone: "UTC", format: "%Y-%m-%d %H:%M" } };
    case "respond":
      return { name, respond: { status: 200, body: { ok: true, id: "{{ value.id }}" } } };
    case "run_workflow":
      return { name, run_workflow: { workflow: "" } };
    case "http":
      return { name, http: { method: "POST", url: "https://example.com/hook", json: { text: "{{ value }}" } } };
    case "ai":
      return { name, ai: { credential: "", model: "", system: "You are a helpful assistant.", prompt: "{{ value.text }}" } };
    case "embed":
      return { name, embed: { credential: "", model: "", input: "{{ value.text }}" } };
    case "agent": // AI agents
      return agentStep(name);
    case "lookup":
      return { name, lookup: { file: "/rates.csv", where: { currency: "{{ value.currency }}" } } };
    case "table": // data tables
      return { name, table: { name: "", action: "get", where: { email: "{{ value.email }}" }, limit: 10 } };
    case "state": // data tables
      return { name, state: { set: { last_seen: "{{ value.id }}" } } };
    case "postgres":
      return { name, postgres: { credential: "", sql: "SELECT * FROM orders WHERE id = :id", params: { id: "{{ value.id }}" } } };
    case "telegram":
      return { name, telegram: { credential: "", chat_id: "", text: "{{ value.text }}" } };
    case "slack":
      return { name, slack: { credential: "", channel: "#general", text: "{{ value.text }}" } };
    case "discord":
    case "teams":
    case "google_chat":
      return { name, [kind]: { credential: "", text: "{{ value.text }}" } };
    case "whatsapp":
      return { name, whatsapp: { credential: "", to: "", text: "{{ value.text }}" } };
    case "topic":
      return { name, topic: { name: "results", value: "{{ value }}" } };
    case "wait":
      return { name, wait: "10s" };
    case "mcp": // MCP
      return { name, mcp: { url: "https://tools.example.com/mcp" } };
    case "split_text": // retrieval
    case "vector_store": // retrieval
    case "ask_documents": // retrieval
      return retrievalStep(kind, name);
    // forms-and-resume
    case "form":
      return { name, form: { title: "A few details", fields: [{ name: "answer", label: "Your answer", type: "text", required: true }], timeout: "7d" } };
    case "approval":
      return { name, approval: { title: 'Approve {{ value.id }}?', comment: true, timeout: "3d", on_timeout: "continue" } };
    default: {
      const app = catalogApp(kind);
      return app ? appStep(app, name) : { name, stop: {} };
    }
  }
}

/** The lists of steps a step holds: a branch's two, a switch's cases and default, a loop's own. */
export function innerLists(step: Step): Step[][] {
  const branch = step.if as { then?: Step[]; else?: Step[] } | undefined;
  const loop = (step.for_each ?? step.repeat ?? step.rounds) as { steps?: Step[] } | undefined; // a loop's, a repeat's, rounds'
  const choice = step.switch as { cases?: { steps?: Step[] }[]; default?: Step[] } | undefined;
  const together = parallelBranches(step).map((b) => b.steps); // steps that go at the same time
  return [branch?.then, branch?.else, ...(choice?.cases ?? []).map((c) => c.steps), choice?.default, loop?.steps, ...aiInnerLists(step), ...together].filter(
    (l): l is Step[] => Array.isArray(l),
  );
}

/** Every step name in a list, branches and loops included. */
export function names(steps: Step[], into = new Set<string>()): Set<string> {
  for (const step of steps) {
    if (typeof step.name === "string") into.add(step.name);
    for (const inner of innerLists(step)) names(inner, into);
  }
  return into;
}

type CardProps = {
  step: Step;
  taken: Set<string>;
  onChange: (s: Step) => void;
  onRemove: () => void;
  /** Moves it a place earlier in its own list (Move earlier). */
  onUp: () => void;
  /** Moves it a place later in its own list (Move later). */
  onDown: () => void;
  /** In a step's window: the steps before and after it on the canvas, which its arrows go to. */
  nav?: StepNavigation;
  /** Where it stands in its own list: what Move may do, and why not. */
  place?: StepPlace;
  /** In its window: its own tools (StepTools), and what stands in for its settings while it is seen as text. */
  tools?: ReactNode;
  instead?: ReactNode;
};

export function StepCard(props: CardProps) {
  const kind = kindOf(props.step);
  const label = KINDS.find((k) => k.kind === kind)?.label ?? kind;
  const body = props.step[kind];
  const setBody = (value: unknown) => props.onChange({ ...props.step, [kind]: value });
  const retry = (props.step.retry as { attempts?: number; wait?: string; after_may_have_arrived?: boolean } | undefined) ?? {};
  // In a step's window, its settings are the window's middle part, labelled as Input and Output are.
  const inWindow = useContext(InStepWindow);
  return (
    <section className={`card step family-${FAMILY[kind] ?? "data"}`}>
      <header>
        {inWindow && <span className="pane-tag pane-set">Set</span>}
        <span className="kind-chip" title={label}>
          <span className="icon">
            <Icon kind={kind} />
          </span>
          <span className="kind-label">{label}</span>
        </span>
        <input
          className="name"
          aria-label="Step name"
          data-plain
          // Room for the whole name (up to 12rem) before anything else in the bar gives way.
          style={{ minWidth: `min(12rem, calc(${(props.step.name ?? "").length + 1}ch + 1.5rem))` }}
          value={props.step.name ?? ""}
          onChange={(e) => props.onChange({ ...props.step, name: e.target.value.replace(/[^A-Za-z0-9_]/g, "_") })}
        />
        <span className="tools">
          {props.tools}
          {props.nav && <StepNav nav={props.nav} />}
          <MoveMenu place={props.place} onEarlier={props.onUp} onLater={props.onDown} />
          {/* A trash can, not a ✕: a ✕ closes the window, and this takes the step out of the workflow. */}
          <button className="icon-button remove step-delete" title="Remove the step" aria-label="Remove the step" onClick={props.onRemove}>
            <Sym name="trash" />
          </button>
        </span>
      </header>
      {props.instead}
      {!props.instead && <div className="step-body">
        <Body kind={kind} body={body} setBody={setBody} />
      </div>}
      {!props.instead && <details className="more">
        <summary>When it fails</summary>
        <div className="row">
          <label>
            Tries
            <input
              type="number"
              min={1}
              max={10}
              value={retry.attempts ?? 1}
              onChange={(e) => props.onChange({ ...props.step, retry: { ...retry, attempts: Number(e.target.value) } })}
            />
          </label>
          <label>
            Wait between
            <input
              value={retry.wait ?? "1s"}
              onChange={(e) => props.onChange({ ...props.step, retry: { ...retry, wait: e.target.value } })}
            />
          </label>
          <label>
            Then
            <select
              value={props.step.on_error === "continue" ? "continue" : "stop"}
              onChange={(e) => props.onChange({ ...props.step, on_error: e.target.value })}
            >
              <option value="stop">stop - to CatchErr</option>
              <option value="continue">go on to the next step</option>
            </select>
          </label>
          {(retry.attempts ?? 1) > 1 && (
            <label title="A request that changes something and was sent, with no answer that settles it, is not sent again unless this is on: it may be done twice">
              <input
                type="checkbox"
                checked={retry.after_may_have_arrived === true}
                onChange={(e) => props.onChange({ ...props.step, retry: { ...retry, after_may_have_arrived: e.target.checked || undefined } })}
              />{" "}
              Try again even if it may have arrived
            </label>
          )}
        </div>
      </details>}
    </section>
  );
}

type BodyProps = { kind: string; body: unknown; setBody: (v: unknown) => void };

function Body({ kind, body, setBody }: BodyProps) {
  const fields = (body ?? {}) as Record<string, unknown>;
  const set = (name: string, value: unknown) => setBody({ ...fields, [name]: value });
  if (MORE_KINDS.includes(kind)) return <MoreBody kind={kind} fields={fields} set={set} setBody={setBody} />;
  if (AI_STEP_KINDS.includes(kind)) return <AiStepBody kind={kind} fields={fields} set={set} setBody={setBody} />; // more AI steps
  if (MAKE_KINDS.includes(kind)) return <MakeBody kind={kind} fields={fields} set={set} />;
  if (kind === "memory") return <MemoryBody fields={fields} setBody={setBody} />;
  if (kind === "guard") return <GuardBody fields={fields} setBody={setBody} />;
  if (kind === "intake") return <IntakeBody fields={fields} setBody={setBody} />;
  if (RETRIEVAL_KINDS.includes(kind)) return <RetrievalBody kind={kind} fields={fields} set={set} setBody={setBody} />; // retrieval
  if (TABLE_KINDS.includes(kind)) return <TableStepBody kind={kind} fields={fields} set={set} setBody={setBody} />; // data tables
  if (FILE_KINDS.includes(kind)) return <FilesBody kind={kind} fields={fields} set={set} setBody={setBody} />; // files
  if (DATABASE_KINDS.includes(kind)) return <DatabaseBody kind={kind} fields={fields} set={set} setBody={setBody} />; // sql databases
  if (kind === MONGO_KIND) return <MongoBody fields={fields} set={set} setBody={setBody} />;
  if (kind === LDAP_KIND) return <LdapBody fields={fields} set={set} setBody={setBody} />;
  if (kind === "computer") return <ComputerBody fields={fields} set={set} />; // computer use
  if (STORAGE_KINDS.includes(kind)) return <StorageBody kind={kind} fields={fields} set={set} setBody={setBody} />; // storage
  if (kind === "browser") return <BrowserBody fields={fields} set={set} />; // browser
  if (kind === "web") return <WebBody fields={fields} set={set} setBody={setBody} />; // web
  if (kind === "mailbox") return <MailboxBody fields={fields} set={set} setBody={setBody} />; // messaging
  if (kind === "email") return <EmailBody fields={fields} set={set} setBody={setBody} />;
  if (kind === "suppression") return <SuppressionBody fields={fields} setBody={setBody} />;
  if (kind === "device_connect") return <DeviceBody fields={fields} set={set} />; // devices
  if (kind === "command") return <CommandBody fields={fields} set={set} setBody={setBody} />; // command and SSH
  if (kind === "ssh") return <SshBody fields={fields} set={set} setBody={setBody} />; // command and SSH
  if (DATA_KINDS.includes(kind)) return <DataBody kind={kind} fields={fields} set={set} setBody={setBody} />; // data steps
  if (CHAT_KINDS.includes(kind)) return <ChatBody fields={fields} setBody={setBody} />; // chat during a run
  if (OWN_API_KINDS.includes(kind)) return <OwnApiBody fields={fields} set={set} setBody={setBody} />; // the studio's own API
  const app = catalogApp(kind);
  if (app) return <AppBody app={app} fields={fields} set={set} setBody={setBody} />;
  switch (kind) {
    case "set":
      return <Pairs value={fields as Record<string, string>} onChange={setBody} keyLabel="Field" valueLabel="Value" expressions />;
    case "where":
      return <Expr label="Go on only when" value={String(body ?? "")} onChange={setBody} />;
    case "javascript":
    case "python":
      return <ScriptBody kind={kind} body={body} setBody={setBody} />;
    case "if":
      return (
        <>
          <Expr label="When" value={String(fields.when ?? "")} onChange={(v) => set("when", v)} />
          <p className="hint">Its then and else steps are on the canvas: the + on each branch adds one.</p>
        </>
      );
    case "for_each":
      return (
        <>
          <Expr label="For each item of" value={String(fields.items ?? "")} onChange={(v) => set("items", v)} />
          <Text
            label="Items at once (1 to 10; empty: one after another)"
            value={fields.at_once === undefined ? "" : String(fields.at_once)}
            onChange={(v) => set("at_once", v.trim() === "" ? undefined : Number(v) || v)}
            placeholder="1"
          />
          <p className="hint">Inside, the item is item and its place is index. Its steps are in its box on the canvas.</p>
        </>
      );
    case "repeat":
      return (
        <>
          <Expr label="Until (after each try: steps.<name> is what that try gave)" value={String(fields.until ?? "")} onChange={(v) => set("until", v)} />
          <Text
            label="Tries at most (1 to 20; empty: 3)"
            value={fields.max === undefined ? "" : String(fields.max)}
            onChange={(v) => set("max", v.trim() === "" ? undefined : Number(v) || v)}
            placeholder="3"
          />
          <Text label="Wait between tries (as 10s or 5m; at most 1h)" value={String(fields.wait ?? "")} onChange={(v) => set("wait", v.trim() || undefined)} placeholder="none" />
          <Text label="No try starts after (as 2m or 1h; at most 3h)" value={String(fields.within ?? "")} onChange={(v) => set("within", v.trim() || undefined)} placeholder="no limit" />
          <p className="hint">Inside, attempt is the try (1, 2, ...) and previous what the try before gave. Its steps are in its box on the canvas; its result says met, tries, results and last.</p>
        </>
      );
    case "parallel":
      return <ParallelBody body={body} setBody={setBody} />;
    case "http":
      return (
        <>
          <CredentialPicker kind="http" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v || undefined)} optional />
          <HttpFromCurl fields={fields} setBody={setBody} />
          <HttpBody fields={fields} setBody={setBody} />
          <HttpPages fields={fields} set={set} />
          <HttpBatch fields={fields} set={set} />
          <HttpWay fields={fields} set={set} />
        </>
      );
    case "ai":
      return <AiBody fields={fields} set={set} />;
    case "agent": // AI agents
      return <AgentBody fields={fields} set={set} setBody={setBody} />;
    case "embed":
      return (
        <>
          <CredentialPicker kind="embed" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
          <ModelPicker credential={String(fields.credential ?? "")} value={String(fields.model ?? "")} onChange={(v) => set("model", v)} />
          <Text label="Text" value={String(fields.input ?? "")} onChange={(v) => set("input", v)} />
          <Text label="Numbers in the vector (empty: the model's own)" value={String(fields.dimensions ?? "")} onChange={(v) => set("dimensions", v.trim() === "" ? undefined : Number(v) || v)} placeholder="512" />
        </>
      );
    case "lookup":
      return (
        <>
          <Text label="File" value={String(fields.file ?? "")} onChange={(v) => set("file", v)} placeholder="/rates.csv" />
          <p className="hint">Rows whose columns hold this text:</p>
          <Pairs value={(fields.where ?? {}) as Record<string, string>} onChange={(v) => set("where", v)} keyLabel="Column" valueLabel="Text" />
          <label className="check">
            <input type="checkbox" checked={fields.all === true} onChange={(e) => set("all", e.target.checked || undefined)} />
            Every matching row (not only the first)
          </label>
        </>
      );
    case "postgres":
      return <PostgresBody fields={fields} set={set} />;
    case "telegram":
    case "slack":
    case "discord":
    case "teams":
    case "google_chat":
    case "whatsapp":
      return <MessengerBody kind={kind} fields={fields} set={set} />;
    case "topic":
      return (
        <>
          <div className="row">
            <Text label="Topic" value={String(fields.name ?? "")} onChange={(v) => set("name", v)} />
            <Text label="Key" value={String(fields.key ?? "")} onChange={(v) => set("key", v || undefined)} />
          </div>
          <JsonField label="Message" value={fields.value ?? "{{ value }}"} onChange={(v) => set("value", v)} />
        </>
      );
    // forms-and-resume: a wait for a while, until a time, or for a call; a form; an approval.
    case "wait":
      return <Text label="Wait for" value={String(body ?? "")} onChange={setBody} placeholder="10s, 5m, 1h" />;
    case "mcp": // MCP
      return <McpBody fields={fields} set={set} setBody={setBody} />;
      return <WaitBody body={body} setBody={setBody} />;
    case "form":
    case "approval":
      return <FormStepBody kind={kind === "form" ? "form" : "approval"} fields={fields} setBody={setBody} />;
    default:
      return (
        <Text
          label="Fail with (empty: end well)"
          value={String(fields.error ?? "")}
          onChange={(v) => setBody(v ? { error: v } : {})}
        />
      );
  }
}

/** A parallel step's branches, by name: renamed, added and taken away here; each one's steps are on the canvas. */
function ParallelBody({ body, setBody }: { body: unknown; setBody: (v: unknown) => void }) {
  const branches = Object.keys(((body ?? {}) as { branches?: Record<string, unknown> }).branches ?? {});
  const change = (to: (b: [string, Step[]][]) => [string, Step[]][]) => setBody(withBranches(body, to));
  const free = () => {
    for (let n = branches.length + 1; ; n++) if (!branches.includes(`branch${n}`)) return `branch${n}`;
  };
  return (
    <>
      {branches.map((name, i) => (
        <div className="row" key={i}>
          <Text label={`Branch ${i + 1}`} value={name} onChange={(v) => change((b) => b.map((x, j) => (j === i ? [v, x[1]] : x)))} />
          <button type="button" className="quiet danger-quiet" disabled={branches.length <= 2} onClick={() => change((b) => b.filter((_, j) => j !== i))}>
            Remove
          </button>
        </div>
      ))}
      <button type="button" disabled={branches.length >= 10} onClick={() => change((b) => [...b, [free(), []]])}>
        Add a branch
      </button>
      <p className="hint">
        2 to 10 branches go at the same time. Each one's steps are on the canvas; steps.{"<name>"} holds what each branch's steps gave,
        by branch. When one fails, the others start no other step. A step that waits cannot be in a branch.
      </p>
    </>
  );
}

/** Kinds of credential that are not for calling an API over HTTP: every other kind - an app's own sign-in among them -
 * an HTTP step may name, and is then signed in as the app signs in, to the app's hosts only. */
const NOT_HTTP = ["ai", "jwt", "postgres", "mysql", "sqlserver", "smtp", "vnc", "sftp", "ftp", "ssh", "s3", "azure_blob", "gcs", "box_token", "redis", "imap", "weaviate", "milvus", "chroma", "pinecone", "mongodb"];

/** Whether a step of `kind` may name a credential of `credential` kind. */
export function takes(kind: string, credential: string): boolean {
  if (kind === "http") return !NOT_HTTP.includes(credential);
  return TAKES[kind]?.includes(credential) ?? false;
}

/** The credentials a step of `kind` may name. */
export function CredentialPicker(props: { kind: string; value: string; onChange: (v: string) => void; optional?: boolean }) {
  // Made, connected and checked here too (StepCredential).
  return <StepCredential {...props} all={useContext(CredentialsContext)} takes={(k) => takes(props.kind, k)} />;
}

/** The models the credential's service offers, asked of it; or a name typed, when it lists none. */
export function ModelPicker(props: { credential: string; value: string; onChange: (v: string) => void; named?: boolean }) {
  const [models, setModels] = useState<{ id: string; name: string | null }[] | null>(null);
  const [trouble, setTrouble] = useState("");
  const [typing, setTyping] = useState(false);
  const [asked, setAsked] = useState(0);
  useEffect(() => {
    setModels(null);
    setTrouble("");
    if (!props.credential) return;
    let current = true;
    api
      .models(props.credential)
      .then((m) => current && setModels(m))
      .catch((e: Error) => current && setTrouble(e.message));
    return () => {
      current = false;
    };
  }, [props.credential, asked]);
  const listed = models && models.length > 0 && !typing;
  return (
    <label>
      <span className="field-label">
        {props.named !== false && "Model"}
        {props.credential && (
          <button type="button" className="link" onClick={() => setAsked((n) => n + 1)} title="Ask the service again">
            refresh
          </button>
        )}
        {listed && (
          <button type="button" className="link" onClick={() => setTyping(true)}>
            type another
          </button>
        )}
      </span>
      {listed ? (
        <select value={props.value} onChange={(e) => props.onChange(e.target.value)}>
          <option value="">the credential's model</option>
          {props.value && !models!.some((m) => m.id === props.value) && <option value={props.value}>{props.value}</option>}
          {models!.map((m) => (
            <option key={m.id} value={m.id}>
              {m.name && m.name !== m.id ? `${m.name} (${m.id})` : m.id}
            </option>
          ))}
        </select>
      ) : (
        <input className="code" value={props.value} onChange={(e) => props.onChange(e.target.value)} placeholder={props.credential ? "the model's name (the credential's when empty)" : "choose a credential first"} spellCheck={false} />
      )}
      {trouble && <span className="hint">{trouble}: type its name</span>}
      {props.credential && !models && !trouble && <span className="hint">asking the service for its models...</span>}
    </label>
  );
}

function AiBody({ fields, set }: { fields: Record<string, unknown>; set: (name: string, value: unknown) => void }) {
  const json = fields.response_format === "json" || fields.json === true;
  return (
    <>
      <div className="row top">
        <CredentialPicker kind="ai" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
        <ModelPicker credential={String(fields.credential ?? "")} value={String(fields.model ?? "")} onChange={(v) => set("model", v)} />
      </div>
      <Area label="System prompt" hint="how the model should behave; a formula can use another step's answer: {{ steps.writer.text }}" value={String(fields.system ?? "")} onChange={(v) => set("system", v || undefined)} />
      <Area label="Prompt" hint="what to ask, text, with formulas in {{ }}" value={String(fields.prompt ?? "")} onChange={(v) => set("prompt", v)} />
      <div className="row">
        <label className="narrow">
          Temperature
          <input type="number" step="0.1" min={0} max={2} value={String(fields.temperature ?? "")} onChange={(e) => set("temperature", e.target.value === "" ? undefined : Number(e.target.value))} />
        </label>
        <label className="narrow">
          Max tokens
          <input type="number" min={1} value={String(fields.max_tokens ?? "")} onChange={(e) => set("max_tokens", e.target.value === "" ? undefined : Number(e.target.value))} />
        </label>
        <label className="check">
          <input type="checkbox" checked={json} onChange={(e) => set("response_format", e.target.checked ? "json" : undefined)} />
          Answer as JSON
        </label>
      </div>
      <SchemaField fields={fields} set={set} /> {/* more AI steps */}
      <ModelFiles fields={fields} set={set} />
      <ModelFallback fields={fields} set={set} />
    </>
  );
}

const MESSENGER_FIELDS: Record<string, { name: string; label: string }[]> = {
  telegram: [{ name: "chat_id", label: "Chat id" }],
  slack: [{ name: "channel", label: "Channel (for a bot token)" }],
  discord: [],
  teams: [],
  google_chat: [],
  whatsapp: [{ name: "to", label: "To (phone number)" }],
};

function MessengerBody(props: { kind: string; fields: Record<string, unknown>; set: (name: string, value: unknown) => void }) {
  return (
    <>
      <CredentialPicker kind={props.kind} value={String(props.fields.credential ?? "")} onChange={(v) => props.set("credential", v)} />
      {(MESSENGER_FIELDS[props.kind] ?? []).map((f) => (
        <Text key={f.name} label={f.label} value={String(props.fields[f.name] ?? "")} onChange={(v) => props.set(f.name, v)} />
      ))}
      <Area label="Message" hint="text, with formulas in {{ }}" value={String(props.fields.text ?? "")} onChange={(v) => props.set("text", v)} />
    </>
  );
}

/** A script: its code, kept as the step's body - or with settings (a time limit, state, where it runs), as {code, ...}. */
function ScriptBody(props: { kind: string; body: unknown; setBody: (b: unknown) => void }) {
  const fields = typeof props.body === "object" && props.body !== null ? (props.body as Record<string, unknown>) : { code: props.body };
  const code = String(fields.code ?? "");
  const timeout = String(fields.timeout ?? "");
  const state = fields.state === true; // data tables
  const onMachine = typeof fields.runtime === "string" && fields.runtime !== "built-in"; // this machine's interpreter
  const change = (changes: Record<string, unknown>) => {
    const next: Record<string, unknown> = { ...fields, code: fields.code ?? "", ...changes };
    for (const k of Object.keys(next)) if (next[k] === undefined || (k === "state" && next[k] === false) || (k === "timeout" && next[k] === "")) delete next[k];
    props.setBody(Object.keys(next).length === 1 ? next.code : next);
  };
  const put = (name: string, value: unknown) => change({ [name]: value });
  return (
    <>
      <label>
        Code{" "}
        <span className="hint">
          {props.kind === "javascript"
            ? "given value, steps and trigger; return the result; console.log for the logs"
            : "given value, steps and trigger; set result; print for the logs"}
          {onMachine && (props.kind === "javascript" ? "; import or require its packages" : "; import its packages")}
        </span>
        <Grow className="code script" rows={6} max={560} value={code} onChange={(v) => put("code", v)} />
      </label>
      <ScriptRuntime kind={props.kind} fields={fields} change={change} />
      <div className="row">
        <label className="narrow">
          Time limit <span className="hint">{onMachine ? "up to 10m" : "up to 60s"}</span>
          <input className="code" placeholder={onMachine ? "30s" : "10s"} value={timeout} onChange={(e) => put("timeout", e.target.value)} />
        </label>
        <p className="hint">
          {onMachine
            ? "It runs on this machine with its packages, and may reach other systems."
            : "It runs on its own, with no files, network or programs: it only works out its answer."}
        </p>
      </div>
      {/* data tables */}
      {!onMachine && (
        <label className="check">
          <input type="checkbox" checked={state} onChange={(e) => put("state", e.target.checked)} />
          Give it the workflow's state (state): what it leaves there is kept for the next run
        </label>
      )}
    </>
  );
}

function PostgresBody({ fields, set }: { fields: Record<string, unknown>; set: (name: string, value: unknown) => void }) {
  return (
    <>
      <CredentialPicker kind="postgres" value={String(fields.credential ?? "")} onChange={(v) => set("credential", v)} />
      <DatabaseLimits fields={fields} set={set} /> {/* sql databases */}
      <Area label="SQL" hint={placesHint("postgres", fields.params)} value={String(fields.sql ?? "")} onChange={(v) => set("sql", v)} />
      <SqlValues kind="postgres" params={fields.params} onChange={(v) => set("params", v)} />
    </>
  );
}

export function Area(props: { label: string; hint?: string; value: string; onChange: (v: string) => void }) {
  return (
    <label>
      {props.label} {props.hint && <span className="hint">{props.hint}</span>}
      <Grow className="code" value={props.value} onChange={props.onChange} />
    </label>
  );
}

function HttpBody({ fields, setBody }: { fields: Record<string, unknown>; setBody: (v: unknown) => void }) {
  const set = (name: string, value: unknown) => {
    const next: Record<string, unknown> = { ...fields, [name]: value };
    if (value === undefined) delete next[name];
    setBody(next);
  };
  const bodyKind = "json" in fields ? "json" : "body" in fields ? "text" : "form" in fields ? "form" : "none";
  // files: a file, or a form with files, as the body.
  const kind = "file" in fields ? "file" : "multipart" in fields ? "multipart" : bodyKind;
  const setBodyKind = (k: string) => {
    const next: Record<string, unknown> = { ...fields };
    delete next.json;
    delete next.body;
    delete next.form;
    delete next.file; // files
    delete next.multipart; // files
    if (k === "json") next.json = {};
    if (k === "text") next.body = "";
    if (k === "form") next.form = {};
    if (k === "file") next.file = ""; // files
    if (k === "multipart") next.multipart = {}; // files
    setBody(next);
  };
  return (
    <>
      <div className="row">
        <label className="narrow">
          Method
          <select value={String(fields.method ?? "GET")} onChange={(e) => set("method", e.target.value)}>
            {["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD"].map((m) => (
              <option key={m}>{m}</option>
            ))}
          </select>
        </label>
        <Text label="URL" value={String(fields.url ?? "")} onChange={(v) => set("url", v)} wide />
      </div>
      <details>
        <summary>Headers and query</summary>
        <Pairs value={(fields.headers ?? {}) as Record<string, string>} onChange={(v) => set("headers", v)} keyLabel="Header" valueLabel="Text" />
        <Pairs value={(fields.query ?? {}) as Record<string, string>} onChange={(v) => set("query", v)} keyLabel="Query" valueLabel="Text" />
      </details>
      <label>
        Body
        <select value={kind} onChange={(e) => setBodyKind(e.target.value)}>
          <option value="none">none</option>
          <option value="json">JSON</option>
          <option value="text">text</option>
          <option value="form">form</option>
          <option value="file">a file</option> {/* files */}
          <option value="multipart">a form with files</option> {/* files */}
        </select>
      </label>
      <HttpFiles fields={fields} set={set} bodyKind={kind} /> {/* files */}
      {bodyKind === "json" && <JsonField label="JSON" value={fields.json} onChange={(v) => set("json", v)} />}
      {bodyKind === "text" && <Area label="Text" value={String(fields.body ?? "")} onChange={(v) => set("body", v)} />}
      {bodyKind === "form" && (
        <Pairs value={(fields.form ?? {}) as Record<string, string>} onChange={(v) => set("form", v)} keyLabel="Field" valueLabel="Text" />
      )}
    </>
  );
}

export function Expr(props: { label: string; value: string; onChange: (v: string) => void }) {
  return (
    <label>
      {props.label} <span className="hint">{"a formula, as {{ value.total > 100 }}"}</span>
      <Grow className="code" oneLine data-expr="" value={props.value} onChange={props.onChange} />
    </label>
  );
}

export function Text(props: { label: string; value: string; onChange: (v: string) => void; placeholder?: string; wide?: boolean }) {
  return (
    <label className={props.wide ? "wide" : undefined}>
      {props.label}
      <Grow className="code" oneLine value={props.value} placeholder={props.placeholder} onChange={props.onChange} />
    </label>
  );
}

/** Names and their values, kept in the order written. */
export function Pairs(props: {
  value: Record<string, string>;
  onChange: (v: Record<string, string>) => void;
  keyLabel: string;
  valueLabel: string;
  /** A mapping whose values are all formulas (a Set step's): each seen as a formula or as text (MappingValue). */
  expressions?: boolean;
  /** A mapping whose values are text, a formula in braces (a token's claims): each seen the same two ways. */
  marked?: boolean;
}) {
  const rows = Object.entries(props.value ?? {});
  const write = (next: [string, string][]) => props.onChange(Object.fromEntries(next));
  const [kinds, setKinds] = useState<Record<number, Kind>>({});
  return (
    <div className="pairs">
      {rows.length > 0 && (
        <div className="pair pair-head" aria-hidden="true">
          <span>{props.keyLabel}</span>
          <span>{props.valueLabel}</span>
          <span />
        </div>
      )}
      {rows.map(([k, v], i) => (
        <div className="pair" key={i}>
          <input
            aria-label={props.keyLabel}
            placeholder={props.keyLabel}
            data-plain
            value={k}
            onChange={(e) => write(rows.map((r, j) => (j === i ? [e.target.value, r[1]] : r)))}
          />
          {props.expressions || props.marked ? (
            <MappingValue
              label={props.valueLabel}
              value={String(v)}
              saved={props.expressions ? "formulas" : "text"}
              kind={kinds[i]}
              onKind={(kind) => kinds[i] !== kind && setKinds({ ...kinds, [i]: kind })}
              onChange={(next) => write(rows.map((r, j) => (j === i ? [r[0], next] : r)))}
            />
          ) : (
            <Grow aria-label={props.valueLabel} className="code" oneLine placeholder={props.valueLabel} value={String(v)} onChange={(next) => write(rows.map((r, j) => (j === i ? [r[0], next] : r)))} />
          )}
          <button
            className="quiet x-remove"
            title="Remove"
            aria-label="Remove"
            onClick={() => {
              setKinds(withoutRow(kinds, i));
              write(rows.filter((_, j) => j !== i));
            }}
          >
            ✕
          </button>
        </div>
      ))}
      <button className="quiet" onClick={() => write([...rows, [`${props.keyLabel.toLowerCase()}${rows.length + 1}`, ""]])}>
        + {props.keyLabel}
      </button>
    </div>
  );
}

/** JSON written as text, a string in it text with formulas in {{ }}; kept as it is written until it reads as JSON. */
export function JsonField(props: { label: string; value: unknown; onChange: (v: unknown) => void }) {
  const [text, setText] = useState(() => JSON.stringify(props.value ?? null, null, 2));
  return (
    <JsonEditor
      label={props.label}
      value={text}
      onChange={(v) => {
        setText(v);
        try {
          props.onChange(JSON.parse(v));
        } catch {
          // Kept as written until it reads as JSON; the editor says where it does not.
        }
      }}
    />
  );
}
