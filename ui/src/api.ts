// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The studio's API, as the page calls it. A change carries the session's token; the server refuses one without.

import type { VersionSource } from "./deliveryApi"; // developer CI/CD

export type Account = { id: string; email: string; name: string; admin: boolean };
export type Role = "admin" | "editor" | "viewer";
export type WorkspaceSummary = { id: string; name: string; role: Role };
/** What the installation keeps of its runs' values: nothing (`none`) or run data and tables (`all`). */
export type Keeping = { mode: "none" | "all"; words: string };
export type Session = { account: Account; workspaces: WorkspaceSummary[]; csrf: string; keeping?: Keeping };
export type Status = { setup: boolean; setup_token?: boolean; version: string; keeping?: Keeping };

/** A workflow as the studio keeps it: `definition` is what the editor edits. */
export type Definition = {
  /** 2: what is between {{ and }} is a formula. None: an expression, as in every workflow made before formulas. */
  format?: number;
  name: string;
  description?: string;
  category?: string;
  trigger?: unknown;
  steps?: Step[];
  runs_at_once?: number;
  /** The longest it goes between runs (`6h`, `1d`): a longer silence is an alert. */
  expect_run_every?: string;
  /** How long a run may take (`10m`, at most `3h`): a longer one is stopped and fails. */
  timeout?: string;
  /** The event a test or a preview runs on, kept with the workflow. */
  sample?: unknown;
  /** MCP: offered as a tool to AI assistants (the workspace's MCP server) and agents. */
  tool?: ToolOffer;
  /** The workflow its failed runs go to: one started by "When one fails" with no workflow named. */
  on_failure?: string;
  /** What its history keeps, where the installation's settings are not enough. */
  keep_runs?: { for?: string; most?: number; successful?: "all" | "steps"; failed?: "all" | "steps"; by_hand?: "all" | "steps" };
  /** Its runs are shown without their values. */
  hide_values?: boolean;
  /** What one run saves a person (`5m`). */
  time_saved?: string | number;
};
/** MCP: a workflow offered as a tool - what a model reads to choose it, and the arguments it takes. */
export type ToolOffer = {
  name?: string;
  description: string;
  timeout?: string;
  input?: Record<string, { type?: string; description?: string; required?: boolean; choices?: unknown[] } | string>;
};
/** MCP: the workspace's MCP server, as its page shows it. */
export type McpServerInfo = {
  path: string;
  versions: string[];
  tools: { workflow: string; workflow_name: string; name: string; description: string; inputs: number; active: boolean; taken_by: string | null }[];
  tokens: McpToken[];
  manage: boolean;
};
export type McpToken = { id: string; name: string; hint: string; tools: string[] | null; per_minute: number; created: number; by: string; token?: string };
export type McpToolInfo = { name: string; title: string | null; description: string; input_schema: Record<string, unknown> };
export type Step = Record<string, unknown> & { name?: string };
export type WorkflowRecord = {
  id: string;
  name: string;
  active: boolean;
  version: number;
  /** What to look at before it goes live: reminders, never refusals. */
  look?: { code: string; step: string | null; text: string }[];
  definition: Definition;
  created: number;
  updated: number;
  hook?: string | null;
  /** A chat trigger's address: /chat/<hook>. */
  chat?: string | null; // chat trigger
  // forms-and-resume: a form trigger's page.
  form?: string | null;
};
export type VersionRecord = { number: number; hash: string; created: number; by: string; definition: Definition; source?: VersionSource }; // developer CI/CD: source
/** What a node refused a workflow's webhook since it started, and the addresses shut out now. // webhook guards */
export type HookRefusals = {
  since: number;
  not_allowed: number;
  sign_in: number;
  cooling_off: number;
  recent: { address: string; why: string; at: number }[];
  shut_out: { address: string; seconds: number }[];
};

export type Metrics = {
  runs: number;
  by_status: Record<string, number>;
  success_percent: number | null;
  duration_ms: { median: number; p95: number; max: number };
  tokens: { prompt_tokens: number; completion_tokens: number; total_tokens: number };
  steps: { name: string; runs: number; average_ms: number; failures: number; tokens: number }[];
};
export type CredentialSummary = { name: string; kind: string; fields: string[]; updated: number };
export type CredentialKind = {
  kind: string;
  label: string;
  fields: { name: string; optional: boolean; secret: boolean }[];
  /** The app it is a sign-in of, and whether it is connected by signing in at the vendor (and the install is registered). */
  app?: string | null;
  connect?: boolean;
  registered?: boolean;
};
export type AppInput = { name: string; label: string; required: boolean; description: string; kind: string };
export type AppAction = { name: string; label: string; description: string; write: boolean; list: boolean; inputs: AppInput[] };
/** A trigger of an app's: what it asks for, and whether it asks the app (a poll) or the app calls it (a webhook). */
export type AppTriggerInfo = { name: string; label: string; description: string; inputs: AppInput[]; kind: "poll" | "webhook"; every_ms: number | null; registers: boolean; setup: string }; // app triggers
/** An app workflows may use, as its definition says (apps/<id>/app.yaml). */
export type AppInfo = {
  id: string;
  name: string;
  category: string;
  description: string;
  docs: string | null;
  default_action: string | null;
  sign_ins: { id: string; label: string; connect: boolean }[];
  actions: AppAction[];
  registered: boolean;
  triggers?: AppTriggerInfo[]; // app triggers
};
/** An app a person signs in to at the vendor, and the install's registration with it. */
export type OauthApp = {
  app: string;
  name: string;
  sign_in: string;
  sign_ins?: string[];
  docs: string | null;
  registered: boolean;
  client_id: string | null;
  /** What else the registration holds (a developer token): whether each is set, never its value. */
  fields?: { name: string; label: string; secret: boolean; set: boolean }[];
};
export type FileSummary = { path: string; content_type: string; size: number; sha256: string; updated: number };
export type FilePreview = { rows: number; columns: string[]; first: Record<string, unknown>[] };
export type Member = { user: string; email: string; name: string; role: Role };
export type TriggerSummary = { workflow: string; name: string | null; kind: string; hook: string | null; every_ms: number | null; topic: string | null };
export type WorkflowSummary = { id: string; name: string; active: boolean; trigger: string; updated: number };
/** A schedule's settings as the studio reads them: in plain words, and its next times in UTC and on its own clock. */
export type ScheduleTimes = { says: string; timezone: string; next: string[]; local: string[] }; // cron-schedules
export type StepRun = {
  name: string;
  kind: string;
  attempts: number;
  ms: number;
  result: unknown;
  error: string | null;
  /** What a script step logged. */
  logs?: string[];
  /** test runs: an answer given in place of sending ("sample answer, nothing sent"), the request it would have
   * sent, or that a table is not made yet. */
  sample?: string;
  request?: unknown;
  note?: string;
};
export type Run = {
  run?: string;
  at?: number;
  // forms-and-resume: "waiting" - a run stopped at a form, an approval, a call or a time.
  // "held": a scheduled time not run because the installation's runs were on hold; its note says so.
  status: "done" | "skipped" | "failed" | "waiting" | "held";
  note?: string;
  error: string | null;
  ms: number;
  steps: StepRun[];
  waiting?: { step: string; kind: string; until: number; since: number };
  event?: unknown;
  trigger?: Record<string, unknown>;
  /** The OpenTelemetry trace the run is in: what to look it up by in a tracing backend. */
  trace?: string;
  /** What its run_data steps saved with it, to find it by. */
  data?: Record<string, string>;
  /** Shown without its values: its workflow hides them. */
  hidden?: boolean;
  /** "steps": its history kept only its steps (keep_runs). */
  kept?: string;
  /** The time it saved a person, in milliseconds (time_saved). */
  saved_ms?: number;
};
/** A run that waits now, with its one-time address. */
// forms-and-resume
export type WaitingRun = {
  run: string;
  step: string;
  kind: "form" | "approval" | "webhook" | "time";
  title: string;
  since: number;
  until: number;
  on_timeout: "fail" | "continue";
  answered: string | null;
  url: string | null;
};
/** A run on the Runs page: with the workflow it is of. */
export type WorkspaceRun = Run & { workflow: { id: string; name: string } };
/** A record of OpenDuct's own log. */
export type LogLine = { at: string; ms: number; level: string; target: string; text: string; fields: Record<string, unknown>; node: unknown };
export type LogPage = { lines: LogLine[]; kept: boolean; dir?: string; why?: string; older?: boolean };
/** Something that needs someone, and where it is fixed. */
export type Alert = { key: string; level: "critical" | "warning" | "info"; title: string; detail: string; action: { label: string; path: string } };
export type Health = "green" | "amber" | "red";
export type Range = "1d" | "7d" | "30d";
export type Dashboard = {
  range: Range;
  from: number;
  bucket_ms: number;
  health: Health;
  workspace: { id: string; name: string };
  workflows: { total: number; on: number; never_ran: number };
  credentials: number;
  runs: { total: number; done: number; failed: number; skipped: number; buckets: { done: number; failed: number; skipped: number }[] };
  success_percent: number | null;
  /** What the runs that ended well saved people, by their workflows' time_saved, in milliseconds. */
  time_saved_ms?: number;
  waiting: number;
  per_workflow: { id: string; name: string; active: boolean; runs: number; failed: number; waiting: number; time_saved_ms?: number; last_at: number | null; last_status: string | null }[];
  recent: WorkspaceRun[];
  alerts: Alert[];
};
export type ClientSummary = {
  id: string;
  name: string;
  role: Role;
  health: Health;
  workflows: { total: number; on: number; never_ran: number };
  runs: { total: number; failed: number };
  success_percent: number | null;
  time_saved_ms?: number;
  waiting: number;
  alerts: Alert[];
  last_failure: number | null;
};
/** A pipeline of the workspace's, with how its run on this node is going. */
export type PipelineSummary = {
  id: string;
  name: string;
  active: boolean;
  updated: number;
  source: string;
  from: string;
  to: string;
  error_topic: string | null;
  running: boolean;
  since: number | null;
  read: number;
  written: number;
  set_aside: number;
  error: string | null;
};
export type PipelineCheck = { ok: boolean; name: string; from: string; to: string; error_topic: string | null; missing?: string[] };
export type AlertChannel = { kind: string; credential: string; target: string; on: boolean };
export type SetAside = { run: string | null; error: string | null; event: unknown };
export type Template = { id: string; name: string; description: string; category: string; definition: Definition };

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
  }
}

let csrf = "";
/** The workspace every request is for: the one the studio shows. */
let workspace = "";

export function setWorkspace(id: string) {
  workspace = id;
}

// data tables: exported, for the Tables page's own calls (tablesApi.ts).
export async function call<T>(method: "GET" | "POST" | "PUT" | "DELETE", path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = {};
  if (workspace) headers["x-openduct-workspace"] = workspace;
  if (method !== "GET") {
    headers["content-type"] = "application/json";
    if (csrf) headers["x-openduct-csrf"] = csrf;
  }
  let response: Response;
  try {
    response = await fetch(path, {
      method,
      headers,
      body: method === "GET" ? undefined : JSON.stringify(body ?? {}),
      credentials: "same-origin",
    });
  } catch {
    // No answer at all: the studio is restarting, stopped, or out of reach - not a refusal.
    throw new Error("the studio did not answer: try again in a moment");
  }
  const data: unknown = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = (data as { error?: string }).error;
    throw new ApiError(response.status, error ?? `the studio answered ${response.status}`);
  }
  return data as T;
}

function signedIn(session: Session): Session {
  csrf = session.csrf;
  return session;
}

export const api = {
  status: () => call<Status>("GET", "/api/status"),
  session: async (): Promise<Session | null> => {
    try {
      return signedIn(await call<Session>("GET", "/api/session"));
    } catch (e) {
      if (e instanceof ApiError && e.status === 401) return null;
      throw e;
    }
  },
  setup: async (name: string, email: string, password: string, setupToken?: string) =>
    signedIn(await call<Session>("POST", "/api/setup", { name, email, password, ...(setupToken ? { setup_token: setupToken } : {}) })),
  signIn: async (email: string, password: string) =>
    signedIn(await call<Session>("POST", "/api/sign-in", { email, password })),
  signOut: async () => {
    await call("POST", "/api/sign-out");
    csrf = "";
  },
  workflows: async () => (await call<{ workflows: WorkflowSummary[] }>("GET", "/api/workflows")).workflows,
  workflow: (id: string) => call<WorkflowRecord>("GET", `/api/workflows/${encodeURIComponent(id)}`),
  create: (definition: Definition) => call<WorkflowRecord>("POST", "/api/workflows", { definition }),
  save: (id: string, definition: Definition) =>
    call<WorkflowRecord>("PUT", `/api/workflows/${encodeURIComponent(id)}`, { definition }),
  remove: (id: string) => call("DELETE", `/api/workflows/${encodeURIComponent(id)}`),
  setActive: (id: string, active: boolean) =>
    call<WorkflowRecord>("POST", `/api/workflows/${encodeURIComponent(id)}/active`, { active }),
  test: async (id: string, definition: Definition, input: unknown) =>
    (await call<{ run: Run }>("POST", `/api/workflows/${encodeURIComponent(id)}/test`, { definition, input })).run,
  runNow: (id: string, input: unknown) => call("POST", `/api/workflows/${encodeURIComponent(id)}/run`, { input }),
  dashboard: (range: Range) => call<Dashboard>("GET", `/api/dashboard?range=${range}`),
  overview: async (range: Range) => (await call<{ workspaces: ClientSummary[] }>("GET", `/api/overview?range=${range}`)).workspaces,
  alertChannels: async (id: string) => (await call<{ channels: AlertChannel[] }>("GET", `/api/workspaces/${encodeURIComponent(id)}/alerts`)).channels,
  saveAlertChannels: async (id: string, channels: AlertChannel[]) =>
    (await call<{ channels: AlertChannel[] }>("PUT", `/api/workspaces/${encodeURIComponent(id)}/alerts`, { channels })).channels,
  testAlert: (id: string, channel: AlertChannel) => call("POST", `/api/workspaces/${encodeURIComponent(id)}/alerts/test`, channel),
  pipelines: async () => (await call<{ pipelines: PipelineSummary[] }>("GET", "/api/pipelines")).pipelines,
  pipeline: (id: string) => call<PipelineSummary>("GET", `/api/pipelines/${encodeURIComponent(id)}`),
  addPipeline: (source: string) => call<PipelineSummary>("POST", "/api/pipelines", { source }),
  savePipeline: (id: string, source: string) => call<PipelineSummary>("PUT", `/api/pipelines/${encodeURIComponent(id)}`, { source }),
  removePipeline: (id: string) => call("DELETE", `/api/pipelines/${encodeURIComponent(id)}`),
  setPipelineActive: (id: string, active: boolean) => call<PipelineSummary>("POST", `/api/pipelines/${encodeURIComponent(id)}/active`, { active }),
  checkPipeline: (source: string) => call<PipelineCheck>("POST", "/api/pipelines/check", { source }),
  testPipeline: async (source: string, input: string) => (await call<{ lines: unknown[] }>("POST", "/api/pipelines/test", { source, input })).lines,
  /** The newest runs; with `data` (name to value) or a status, the newest of those that have them. */
  allRuns: async (wanted: Record<string, string> = {}) => {
    const query = new URLSearchParams(Object.entries(wanted).map(([k, v]) => [k === "status" ? k : `data.${k}`, v])).toString();
    return (await call<{ runs: WorkspaceRun[] }>("GET", `/api/runs${query ? `?${query}` : ""}`)).runs;
  },
  logs: (asked: { level?: string; q?: string; after?: string; before?: string; limit?: number }) => {
    const query = new URLSearchParams();
    if (asked.level) query.set("level", asked.level);
    if (asked.q) query.set("q", asked.q);
    if (asked.after) query.set("after", asked.after);
    if (asked.before) query.set("before", asked.before);
    if (asked.limit) query.set("limit", String(asked.limit));
    return call<LogPage>("GET", `/api/logs?${query}`);
  },
  runs: async (id: string) => (await call<{ runs: Run[] }>("GET", `/api/workflows/${encodeURIComponent(id)}/runs`)).runs,
  // forms-and-resume
  waiting: async (id: string) => (await call<{ waiting: WaitingRun[] }>("GET", `/api/workflows/${encodeURIComponent(id)}/waiting`)).waiting,
  failed: async (id: string) =>
    (await call<{ failed: SetAside[] }>("GET", `/api/workflows/${encodeURIComponent(id)}/failed`)).failed,
  runFailed: (id: string) =>
    call<{ queued: number }>("POST", `/api/workflows/${encodeURIComponent(id)}/failed/run`, {}),
  templates: async () => (await call<{ templates: Template[] }>("GET", "/api/templates")).templates,
  preview: async (id: string, definition: Definition, input: unknown, fromLast: boolean) =>
    call<{ run: Run; input: unknown }>(
      "POST",
      `/api/workflows/${encodeURIComponent(id)}/preview`,
      fromLast ? { definition, from: "last" } : { definition, input },
    ),
  hookRefusals: (id: string) => call<HookRefusals>("GET", `/api/workflows/${encodeURIComponent(id)}/hook`), // webhook guards
  metrics: async (id: string) =>
    (await call<{ metrics: Metrics }>("GET", `/api/workflows/${encodeURIComponent(id)}/metrics`)).metrics,
  versions: async (id: string) =>
    (await call<{ versions: VersionRecord[] }>("GET", `/api/workflows/${encodeURIComponent(id)}/versions`)).versions,
  triggers: async () => (await call<{ triggers: TriggerSummary[] }>("GET", "/api/triggers")).triggers,
  schedule: (schedule: unknown, count: number) => call<ScheduleTimes>("POST", "/api/schedule", { schedule, count }), // cron-schedules
  // chat trigger: a message to the workflow being edited, run as a preview, with the conversation so far
  tryChat: (id: string, definition: Definition, message: string, history: { role: string; content: string }[]) =>
    call<{ answer: string | null; failed: boolean; error_text: string; session: string; run: Run }>(
      "POST",
      `/api/workflows/${encodeURIComponent(id)}/chat`,
      { definition, message, history },
    ),
  models: async (credential: string) =>
    (await call<{ models: { id: string; name: string | null }[] }>("GET", `/api/credentials/${encodeURIComponent(credential)}/models`)).models,
  credentials: async () => (await call<{ credentials: CredentialSummary[] }>("GET", "/api/credentials")).credentials,
  apps: async () => (await call<{ apps: AppInfo[] }>("GET", "/api/apps")).apps,
  oauthApps: () => call<{ apps: OauthApp[]; callback: string }>("GET", "/api/oauth/apps"),
  registerOauth: (app: string, client_id: string, client_secret: string, fields: Record<string, string> = {}) =>
    call("PUT", `/api/oauth/apps/${encodeURIComponent(app)}`, {
      client_id,
      ...(client_secret ? { client_secret } : {}),
      ...(Object.keys(fields).length ? { fields } : {}),
    }),
  unregisterOauth: (app: string) => call("DELETE", `/api/oauth/apps/${encodeURIComponent(app)}`),
  oauthStart: async (sign_in: string, name: string, fields: Record<string, string> = {}) =>
    (await call<{ url: string }>("POST", "/api/oauth/start", Object.keys(fields).length ? { sign_in, name, fields } : { sign_in, name })).url,
  credentialKinds: async () => (await call<{ kinds: CredentialKind[] }>("GET", "/api/credential-kinds")).kinds,
  addCredential: (name: string, kind: string, fields: Record<string, string>) =>
    call<CredentialSummary>("POST", "/api/credentials", { name, kind, fields }),
  changeCredential: (name: string, fields: Record<string, string>) =>
    call<CredentialSummary>("PUT", `/api/credentials/${encodeURIComponent(name)}`, { fields }),
  removeCredential: (name: string) => call("DELETE", `/api/credentials/${encodeURIComponent(name)}`),
  files: async () => (await call<{ files: FileSummary[] }>("GET", "/api/files")).files,
  uploadFile: (path: string, content: { text?: string; base64?: string }, contentType = "") =>
    call<FileSummary>("POST", "/api/files", {
      path,
      content: content.text,
      content_base64: content.base64,
      content_type: contentType,
    }),
  filePreview: (path: string) => call<FilePreview>("GET", `/api/files/preview?path=${encodeURIComponent(path)}`),
  removeFile: (path: string) => call("DELETE", `/api/files?path=${encodeURIComponent(path)}`),
  workspaces: async () => (await call<{ workspaces: WorkspaceSummary[] }>("GET", "/api/workspaces")).workspaces,
  addWorkspace: (name: string) => call<WorkspaceSummary>("POST", "/api/workspaces", { name }),
  members: async (id: string) =>
    (await call<{ members: Member[] }>("GET", `/api/workspaces/${encodeURIComponent(id)}/members`)).members,
  addMember: (id: string, member: { email: string; name: string; password: string; role: Role }) =>
    call<Member>("POST", `/api/workspaces/${encodeURIComponent(id)}/members`, member),
  setRole: (id: string, user: string, role: Role) =>
    call("PUT", `/api/workspaces/${encodeURIComponent(id)}/members/${encodeURIComponent(user)}`, { role }),
  changePassword: (password: string, newPassword: string) => call("POST", "/api/password", { password, new_password: newPassword }),
  renameWorkspace: (id: string, name: string) => call("PUT", `/api/workspaces/${encodeURIComponent(id)}`, { name }),
  removeMember: (id: string, user: string) =>
    call("DELETE", `/api/workspaces/${encodeURIComponent(id)}/members/${encodeURIComponent(user)}`),
  /** The workspace's variables (`vars`), and whether this member may change them. */
  variables: () => call<{ values: Record<string, string>; change: boolean }>("GET", "/api/variables"),
  saveVariables: (values: Record<string, string>) => call<{ values: Record<string, string>; change: boolean }>("PUT", "/api/variables", { values }),
  // MCP: the workspace's MCP server, its tokens, and another server's tools for the builder.
  mcpServer: () => call<McpServerInfo>("GET", "/api/mcp"),
  issueMcpToken: (asked: { name: string; tools: string[] | null; per_minute: number }) => call<McpToken>("POST", "/api/mcp/tokens", asked),
  revokeMcpToken: (id: string) => call("DELETE", `/api/mcp/tokens/${encodeURIComponent(id)}`),
  mcpTools: (url: string, credential: string) =>
    call<{ tools: McpToolInfo[]; protocol: string | null }>("POST", "/api/mcp/discover", { url, credential: credential || undefined }),
  // files
  /** A run's file, saved by the browser as a download. */
  downloadRunFile: async (file: string, name: string) => {
    const headers: Record<string, string> = {};
    if (workspace) headers["x-openduct-workspace"] = workspace;
    const query = new URLSearchParams({ file, name });
    const response = await fetch(`/api/runs/file?${query}`, { headers, credentials: "same-origin" });
    if (!response.ok) {
      const data: unknown = await response.json().catch(() => ({}));
      throw new ApiError(response.status, (data as { error?: string }).error ?? `the studio answered ${response.status}`);
    }
    const url = URL.createObjectURL(await response.blob());
    const link = document.createElement("a");
    link.href = url;
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  },
};
