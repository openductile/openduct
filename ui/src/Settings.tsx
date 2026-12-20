// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Settings: a rail at the left lists the sections in groups - what is yours (your account,
// how the studio looks, the keyboard), the workspace's, and the installation's (for its admin) - and the one chosen
// fills the rest, as rows: each setting's name and what it does on the left, its control on the right. The section
// is the address's #part (/settings#alerts), so a link can open one.

import { PricesSettings } from "./Cost"; // what runs cost
import { Sym } from "./Sym";
import { PasswordInput } from "./PasswordInput";
import { ApiTokens, EnvironmentSettings, GitSync } from "./Delivery"; // developer CI/CD
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { api, type CredentialSummary, type FileSummary, type Session, type WorkflowSummary } from "./api";
import { Glyph, useFolded, useTheme, type Theme } from "./Sidebar";
import { AlertSettings } from "./AlertSettings";
import { EmbedSettings } from "./EmbedSettings"; // embedding
import { McpSettings } from "./McpSettings"; // MCP
import { VariablesSettings } from "./Variables";
import { RequireTwoFactor, TwoFactorSettings } from "./TwoFactor"; // two-factor sign-in
import { EmailSettings } from "./EmailSettings"; // e-mail sent once, suppressed addresses left out
import { WorkspaceFolderSettings } from "./WorkspaceFolder"; // where the installation keeps its work
import { LogStreams } from "./LogStreams"; // log streaming
import { PolicySettings } from "./PolicySettings"; // policies
import { SecurityReport } from "./SecurityReport"; // security report
import { TestingSafely } from "./TestingSafely"; // testing safely: in both editions, as its section below is

const THEMES: { theme: Theme; label: string }[] = [
  { theme: "light", label: "Light" },
  { theme: "dark", label: "Dark" },
  { theme: "system", label: "Same as this computer" },
];

function Row(props: { name: string; about?: string; children: ReactNode }) {
  return (
    <div className="set-row">
      <div className="set-name">
        <span>{props.name}</span>
        {props.about && <span className="hint">{props.about}</span>}
      </div>
      <div className="set-control">{props.children}</div>
    </div>
  );
}

/** A section of Settings: where it is in the rail, its title, whether this person sees it, and what it shows. */
type SettingsSection = { id: string; group: (typeof GROUPS)[number]; label: string; title: string; show: boolean; body: () => ReactNode };
const GROUPS = ["You", "Workspace", "Installation"] as const;

/** What a workspace holds, counted: shown with a way to each page. */
type Counts = { workflows: number; on: number; credentials: number; files: number; members: number | null };

const SHORTCUTS: [string, string][] = [
  ["⌘K / Ctrl+K", "Find a page or a workflow"],
  ["Esc", "Close a window"],
  ["Middle click on a tab", "Close it"],
  ["↑ ↓ then Enter", "Pick in the find and add-a-step windows"],
];

export function Settings(props: { session: Session; workspace: string; onRenamed: () => void; onGo: (path: string) => void; tabs: number; onCloseTabs: () => void }) {
  const [theme, setTheme] = useTheme();
  const [folded, setFolded] = useFolded();
  const [version, setVersion] = useState("");
  const [counts, setCounts] = useState<Counts | null>(null);
  const [logDir, setLogDir] = useState<string | null>(null);
  const account = props.session.account;
  const mine = props.session.workspaces.find((w) => w.id === props.workspace);
  useEffect(() => {
    api
      .status()
      .then((s) => setVersion(s.version ?? ""))
      .catch(() => undefined);
    Promise.all([
      api.workflows().catch((): WorkflowSummary[] => []),
      api.credentials().catch((): CredentialSummary[] => []),
      api.files().catch((): FileSummary[] => []),
      mine?.role === "admin" ? api.members(props.workspace).catch(() => null) : Promise.resolve(null),
    ]).then(([w, c, f, m]) => setCounts({ workflows: w.length, on: w.filter((x) => x.active).length, credentials: c.length, files: f.length, members: m ? m.length : null }));
    if (account.admin)
      api
        .logs({ limit: 1 })
        .then((l) => setLogDir(l.kept ? (l.dir ?? "") : ""))
        .catch(() => setLogDir(null));
  }, [props.workspace]);
  const go = (path: string, label: string) => (
    <button className="quiet set-go" onClick={() => props.onGo(path)}>
      {label}
    </button>
  );
  const every: SettingsSection[] = [
    {
      id: "account",
      group: "You",
      label: "Account",
      title: "Account",
      show: true,
      body: () => (
          <>
            <Row name="You" about={account.admin ? "You run this installation" : undefined}>
              <span className="set-who">
                <span className="avatar-lg" aria-hidden="true">
                  {account.name.trim().charAt(0).toUpperCase() || "?"}
                </span>
                <span className="set-who-text">
                  <span>{account.name}</span>
                  <span className="hint">{account.email}</span>
                </span>
              </span>
            </Row>
            <Row name="Password" about="At least 10 characters">
              <Password />
            </Row>
            <Row name="Two-factor sign-in" about="A code from an authenticator app after the password">
              <TwoFactorSettings account={account} />
            </Row>
          </>
      ),
    },
    {
      id: "appearance",
      group: "You",
      label: "Appearance",
      title: "Appearance",
      show: true,
      body: () => (
          <>
            <Row name="Theme" about="How the studio looks in this browser">
              <div className="segments" role="radiogroup" aria-label="Theme">
                {THEMES.map((t) => (
                  <button key={t.theme} role="radio" aria-checked={theme === t.theme} className={theme === t.theme ? "here" : ""} onClick={() => setTheme(t.theme)}>
                    <Glyph name={t.theme} size={14} />
                    {t.label}
                  </button>
                ))}
              </div>
            </Row>
            <Row name="The side" about="How the side opens in this browser">
              <div className="segments" role="radiogroup" aria-label="The side">
                {[
                  [false, "Open"],
                  [true, "Folded to icons"],
                ].map(([f, label]) => (
                  <button key={String(f)} role="radio" aria-checked={folded === f} className={folded === f ? "here" : ""} onClick={() => setFolded(f as boolean)}>
                    {label as string}
                  </button>
                ))}
              </div>
            </Row>
            <Row name="Open tabs" about="Each page and workflow opened stays a tab until closed">
              <span className="set-value">{props.tabs === 1 ? "Dashboard only" : `${props.tabs} open`}</span>
              <button className="quiet" disabled={props.tabs <= 1} onClick={props.onCloseTabs} title="Closes every tab but Dashboard">
                Close the other tabs
              </button>
            </Row>
          </>
      ),
    },
    {
      id: "keyboard",
      group: "You",
      label: "Keyboard",
      title: "Keyboard",
      show: true,
      body: () => (
          <>
            {SHORTCUTS.map(([keys, what]) => (
              <Row key={keys} name={what}>
                <kbd className="set-keys">{keys}</kbd>
              </Row>
            ))}
          </>
      ),
    },
    {
      id: "workspace",
      group: "Workspace",
      label: "General",
      title: "Workspace",
      show: !!mine,
      body: () => (
          <>
                <Row name="Name" about={mine!.role === "admin" ? "What everyone in it sees" : "Only its admins rename it"}>
                  <WorkspaceName id={mine!.id} name={mine!.name} admin={mine!.role === "admin"} onRenamed={props.onRenamed} />
                </Row>
                <Row name="Topics" about="Its own: no other workspace reads or writes them. Kafka clients and the command line name them with its prefix">
                  <span className="set-topic">
                    <code>orders</code>
                    <span className="hint">is</span>
                    <code title={`w.${mine!.id}.orders`}>w.{mine!.id}.orders</code>
                  </span>
                </Row>
                <Row name="Two-factor sign-in" about="Whether everyone who opens it signs in with a code, or through an identity provider">
                  <RequireTwoFactor workspace={mine!.id} required={Boolean(mine!.two_factor_required)} admin={mine!.role === "admin"} />
                </Row>
                <Row name="Your role" about="What you may do in it">
                  <span className="set-value">{{ admin: "Admin: everything, members too", editor: "Editor: builds and runs", viewer: "Viewer: looks only" }[mine!.role]}</span>
                </Row>
                <Row name="In it" about="Click one to open it">
                  <span className="set-counts">
                    {[
                      { path: "/workflows", count: counts?.workflows, one: "workflow", many: "workflows", more: counts ? `${counts.on} live` : "" },
                      { path: "/credentials", count: counts?.credentials, one: "credential", many: "credentials", more: "" },
                      { path: "/files", count: counts?.files, one: "file", many: "files", more: "" },
                      ...(counts?.members != null ? [{ path: "/members", count: counts.members, one: "member", many: "members", more: "" }] : []),
                    ].map((t) => (
                      <span key={t.path} className="set-count">
                        <button className="link" onClick={() => props.onGo(t.path)} aria-label={`${t.count ?? "…"} ${t.count === 1 ? t.one : t.many}: open them`}>
                          {t.count ?? "…"} {t.count === 1 ? t.one : t.many}
                        </button>
                        {t.more && <span className="hint">{t.more}</span>}
                      </span>
                    ))}
                  </span>
                </Row>
          </>
      ),
    },
    {
      id: "variables",
      group: "Workspace",
      label: "Variables",
      title: "Variables",
      show: !!mine,
      body: () => (
          <>
            <VariablesSettings workspace={mine!.id} />
          </>
      ),
    },
    {
      id: "email",
      group: "Workspace",
      label: "E-mail",
      title: "E-mail: the suppression list and your sending domain",
      show: !!mine,
      body: () => (
          <>
            <EmailSettings workspace={mine!.id} />
          </>
      ),
    },
    {
      id: "alerts",
      group: "Workspace",
      label: "Alerts",
      title: "Alerts",
      show: mine?.role === "admin",
      body: () => (
          <>
            <AlertSettings workspace={mine!.id} onGo={props.onGo} />
          </>
      ),
    },
    {
      id: "mcp",
      group: "Workspace",
      label: "Tools for AI (MCP)",
      title: "Tools for AI assistants (MCP)",
      show: !!mine && mine.role !== "viewer",
      body: () => (
          <>
            <McpSettings workspace={mine!.id} onGo={props.onGo} />
          </>
      ),
    },
    {
      id: "api-tokens",
      group: "Workspace",
      label: "API tokens",
      title: "API tokens",
      show: mine?.role === "admin",
      body: () => (
          <>
            <ApiTokens workspace={mine!.id} role={mine!.role} />
          </>
      ),
    },
    {
      id: "embedding",
      group: "Workspace",
      label: "Embedding",
      title: "Embedding",
      show: mine?.role === "admin",
      body: () => (
          <>
            <EmbedSettings workspace={mine!.id} />
          </>
      ),
    },
    {
      id: "security-report",
      group: "Workspace",
      label: "Security report",
      title: "Security report",
      show: mine?.role === "admin",
      body: () => (
          <>
            <SecurityReport workspace={mine!.id} installation={account.admin} />
          </>
      ),
    },
    {
      id: "environment",
      group: "Workspace",
      label: "Environment",
      title: "Environment",
      show: !!mine,
      body: () => (
          <>
            <EnvironmentSettings workspace={mine!.id} admin={mine!.role === "admin"} />
          </>
      ),
    },
    {
      id: "testing",
      group: "Workspace",
      label: "Testing safely",
      title: "Testing without reaching real customers",
      show: !!mine,
      body: () => <TestingSafely workspace={mine!.id} admin={mine!.role === "admin"} canEdit={mine!.role !== "viewer"} />,
    },
    {
      id: "git",
      group: "Workspace",
      label: "Git",
      title: "Git",
      show: !!mine && mine.role !== "viewer",
      body: () => (
          <>
            <GitSync workspace={mine!.id} admin={mine!.role === "admin"} onGo={props.onGo} />
          </>
      ),
    },
    {
      id: "installation",
      group: "Installation",
      label: "Installation",
      title: "Installation",
      show: account.admin,
      body: () => (
          <>
            <Row name="Its admin" about="Makes workspaces, reads the log">
              <span className="set-value">You</span>
            </Row>
            <Row name="Log" about="OpenTelemetry records, a file a day">
              {logDir === null ? (
                <span className="set-value">…</span>
              ) : logDir ? (
                <code className="set-path" title={logDir}>
                  {logDir}
                </code>
              ) : (
                <span className="set-value">Not kept on disk</span>
              )}
              {go("/logs", "Logs")}
            </Row>
            <WorkspaceFolderSettings />
          </>
      ),
    },
    {
      id: "log-streaming",
      group: "Installation",
      label: "Log streaming",
      title: "Log streaming",
      show: account.admin,
      body: () => (
          <>
            <LogStreams />
          </>
      ),
    },
    {
      id: "policies",
      group: "Installation",
      label: "Policies",
      title: "Policies",
      show: account.admin,
      body: () => (
          <>
            <PolicySettings workspaces={props.session.workspaces} />
          </>
      ),
    },
    {
      id: "prices",
      group: "Installation",
      label: "Prices",
      title: "Prices",
      show: account.admin,
      body: () => (
          <>
            <PricesSettings />
          </>
      ),
    },
    {
      id: "about",
      group: "Installation",
      label: "About",
      title: "About",
      show: true,
      body: () => (
          <>
            <Row name="Version">
              <span className="set-value">OpenDuct {version || "…"}</span>
            </Row>
          </>
      ),
    },
  ];
  const sections = every.filter((x) => x.show);
  const [here, setHere] = useState(() => location.hash.slice(1));
  // A link to another section while this one is open (/settings#alerts) opens it.
  useEffect(() => {
    const follow = () => setHere(location.hash.slice(1));
    addEventListener("hashchange", follow);
    return () => removeEventListener("hashchange", follow);
  }, []);
  const shown = sections.find((x) => x.id === here) ?? sections[0]!;
  const pick = (id: string) => {
    setHere(id);
    history.replaceState(history.state, "", `${location.pathname}${location.search}#${id}`);
  };
  return (
    <main className="page list-page settings-page">
      <h1 className="visually-hidden">Settings</h1>
      <div className="set-layout">
        <nav className="set-rail" aria-label="Settings sections">
          {GROUPS.map((g) => {
            const of = sections.filter((x) => x.group === g);
            return (
              of.length > 0 && (
                <div key={g} className="set-rail-group">
                  <span className="set-rail-title">{g}</span>
                  {of.map((x) => (
                    <button key={x.id} className={x.id === shown.id ? "here" : ""} aria-current={x.id === shown.id ? "page" : undefined} onClick={() => pick(x.id)}>
                      {x.label}
                    </button>
                  ))}
                </div>
              )
            );
          })}
        </nav>
        <section className="set-group set-panel" aria-label={shown.title}>
          <h2 className="visually-hidden">{shown.title}</h2>
          {shown.body()}
        </section>
      </div>
    </main>
  );
}

export function Password() {
  const [present, setPresent] = useState("");
  const [next, setNext] = useState("");
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setNote(null);
    try {
      await api.changePassword(present, next);
      setPresent("");
      setNext("");
      setNote({ ok: true, text: "Password changed." });
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot change it" });
    } finally {
      setBusy(false);
    }
  };
  return (
    <form className="set-inline" onSubmit={submit}>
      <PasswordInput
        aria-label="Present password"
        what="present password"
        placeholder="Present password"
        autoComplete="current-password"
        value={present}
        onChange={(e) => setPresent(e.target.value)}
        required
      />
      <PasswordInput
        aria-label="New password"
        what="new password"
        placeholder="New password"
        autoComplete="new-password"
        minLength={10}
        value={next}
        onChange={(e) => setNext(e.target.value)}
        required
      />
      <button disabled={busy || !present || next.length < 10}>
        <Sym name="key" />
        {busy ? "Changing…" : "Change"}
      </button>
      {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
    </form>
  );
}

function WorkspaceName(props: { id: string; name: string; admin: boolean; onRenamed: () => void }) {
  const [name, setName] = useState(props.name);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  useEffect(() => setName(props.name), [props.name]);
  if (!props.admin) return <span className="set-value">{props.name}</span>;
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    setNote(null);
    try {
      await api.renameWorkspace(props.id, name.trim());
      setNote({ ok: true, text: "Renamed." });
      props.onRenamed();
    } catch (err) {
      setNote({ ok: false, text: err instanceof Error ? err.message : "cannot rename it" });
    }
  };
  return (
    <form className="set-inline" onSubmit={submit}>
      <input aria-label="Workspace name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required />
      {name.trim() !== props.name && name.trim() !== "" && <button className="primary">Rename</button>}
      {note && <span className={note.ok ? "ok set-note" : "error set-note"}>{note.text}</span>}
    </form>
  );
}
