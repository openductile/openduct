// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

import { useEffect, useState, type FormEvent } from "react";
import { api, setWorkspace, type Permission, type Provider, type Session, type Status } from "./api";
import { Credentials } from "./Credentials";
import { Files } from "./Files";
import { Tables } from "./Tables"; // data tables
import { Apps } from "./Apps"; // app generator: the workspace's own apps
import { Members } from "./Members";
import { PasswordInput } from "./PasswordInput";
import { Audit } from "./Audit"; // audit log
import { Sidebar, useFolded, useNarrow, usePane } from "./Sidebar";
import { Editor } from "./Editor";
import { Settings } from "./Settings";
import { Wordmark } from "./Wordmark";
import { Logs, Runs } from "./Watch";
import { AllWorkspaces, Dashboard } from "./Dashboard";
import { Pipelines } from "./Pipelines";
import { Bell } from "./Bell";
import { KeepingBadge } from "./KeepingBadge"; // Keep nothing
import { Approvals } from "./Approvals"; // approvals
import { HoldNotice } from "./HoldNotice"; // the installation's hold
import { ComputerSessions } from "./StepsComputer"; // computer use
import { TabBar, useTabs } from "./Tabs";
import { CodeStep } from "./TwoFactor"; // two-factor sign-in
import { Templates, Workflows } from "./Workflows";

type View =
  | { kind: "loading" }
  | { kind: "setup"; token: boolean }
  | { kind: "sign-in"; status?: Status }
  | { kind: "elsewhere" }
  | { kind: "studio"; session: Session };

export function App() {
  const [view, setView] = useState<View>({ kind: "loading" });
  const [trouble, setTrouble] = useState("");

  useEffect(() => {
    (async () => {
      try {
        const status = await api.status();
        if (status.setup) return setView({ kind: "setup", token: status.setup_token === true });
        const session = await api.session();
        if (session) return setView({ kind: "studio", session });
        // unattended setup: a studio that takes no passwords, and offers no identity provider, is opened from the site
        // it is part of.
        const providers = status.providers ?? [];
        setView(status.password_sign_in === false && providers.length === 0 ? { kind: "elsewhere" } : { kind: "sign-in", status });
      } catch (e) {
        setTrouble(e instanceof Error ? e.message : "the studio does not answer");
      }
    })();
  }, []);

  if (trouble) return <Card title="OpenDuct cannot be reached">{trouble}</Card>;
  switch (view.kind) {
    case "loading":
      return null;
    case "setup":
      return <Setup token={view.token} onDone={(session) => setView({ kind: "studio", session })} />;
    case "sign-in":
      return <SignIn status={view.status} onDone={(session) => setView({ kind: "studio", session })} />;
    case "elsewhere": // unattended setup
      return (
        <Card title="Sign in elsewhere">
          <p className="lead">This studio takes no passwords: open it from the site it is part of.</p>
        </Card>
      );
    case "studio":
      return <Studio session={view.session} onSignedOut={() => setView({ kind: "sign-in" })} />;
  }
}

function Card(props: { title: string; lead?: string; children: React.ReactNode }) {
  return (
    <main className="center auth">
      <div className="card auth-card">
        <div className="auth-brand">
          <Wordmark height={64} />
        </div>
        <h1>{props.title}</h1>
        {props.lead && <p className="lead">{props.lead}</p>}
        {props.children}
      </div>
    </main>
  );
}

/** A form that sends once, shows the server's reason when it refuses, and hands the session on. */
function useSend<T = Session>(send: () => Promise<T>, onDone: (s: T) => void) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    setBusy(true);
    setError("");
    try {
      onDone(await send());
    } catch (e) {
      setError(e instanceof Error ? e.message : "something went wrong");
    } finally {
      setBusy(false);
    }
  };
  return { busy, error, submit };
}

function Setup(props: { token: boolean; onDone: (s: Session) => void }) {
  const [name, setName] = useState("");
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  // A studio other machines reach: its first account is made with the token OpenDuct wrote where it was started.
  const [token, setToken] = useState("");
  const { busy, error, submit } = useSend(() => api.setup(name, email, password, props.token ? token : undefined), props.onDone);
  return (
    <Card title="Welcome" lead="Make the owner's account. You sign in with it from now on.">
      <form onSubmit={submit}>
        <label>
          Your name
          <input value={name} onChange={(e) => setName(e.target.value)} autoComplete="name" required autoFocus />
        </label>
        <label>
          E-mail address
          <input type="email" value={email} onChange={(e) => setEmail(e.target.value)} autoComplete="email" required />
        </label>
        <PasswordInput
          label={
            <span className="label-line">
              Password <span className="hint">at least 10 characters</span>
            </span>
          }
          value={password}
          onChange={(e) => setPassword(e.target.value)}
          autoComplete="new-password"
          minLength={10}
          required
        />
        {props.token && (
          <label>
            <span className="label-line">
              Setup token <span className="hint">in OpenDuct's output, where it was started</span>
            </span>
            <input value={token} onChange={(e) => setToken(e.target.value)} autoComplete="off" spellCheck={false} required />
          </label>
        )}
        {error && <p className="error">{error}</p>}
        <button className="primary" disabled={busy}>
          {busy ? "Making the account…" : "Make the account"}
        </button>
      </form>
    </Card>
  );
}

function SignIn(props: { status?: Status; onDone: (s: Session) => void }) {
  const [email, setEmail] = useState("");
  const [password, setPassword] = useState("");
  // two-factor sign-in: the password was right, a code is still to come.
  const [ticket, setTicket] = useState("");
  const { busy, error, submit } = useSend(
    async () => {
      const answer = await api.signIn(email, password);
      if ("ticket" in answer) {
        setTicket(answer.ticket);
        return null;
      }
      return answer;
    },
    (s) => s && props.onDone(s),
  );
  const providers = props.status?.providers ?? [];
  if (ticket)
    return (
      <Card title="Sign in" lead="Enter the code your authenticator app shows for OpenDuct.">
        <CodeStep ticket={ticket} onDone={props.onDone} onBack={() => setTicket("")} />
      </Card>
    );
  const elsewhere = providers.filter((p) => p.kind !== "ldap");
  const directories = providers.filter((p) => p.kind === "ldap");
  const passwords = props.status?.password_sign_in !== false;
  return (
    <Card title="Sign in" lead="Welcome back. Sign in to your studio.">
      {elsewhere.length > 0 && (
        <div className="providers">
          {elsewhere.map((p) => (
            // The provider's own page: the browser goes there, and comes back signed in.
            <a key={p.id} className="provider" href={`/sso/${encodeURIComponent(p.id)}/start`}>
              Sign in with {p.name}
            </a>
          ))}
        </div>
      )}
      {directories.map((p) => (
        <Directory key={p.id} provider={p} onDone={props.onDone} onTicket={setTicket} />
      ))}
      {passwords && providers.length > 0 && <p className="or">or with this studio's own password</p>}
      {passwords && <form onSubmit={submit}>
        <label>
          E-mail address
          <input
            type="email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            autoComplete="email"
            required
            autoFocus
          />
        </label>
        <PasswordInput label="Password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" required />
        {error && <p className="error">{error}</p>}
        <button className="primary" disabled={busy}>
          {busy ? "Signing in…" : "Sign in"}
        </button>
      </form>}
    </Card>
  );
}

/** A directory's sign-in (LDAP, Active Directory): its user name and password, checked by the directory. With
 * two-factor sign-in on, the code is still to come (`onTicket`). */
function Directory(props: { provider: Provider; onDone: (s: Session) => void; onTicket: (ticket: string) => void }) {
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const { busy, error, submit } = useSend(
    async () => {
      const answer = await api.signInWith(props.provider.id, username, password);
      if ("ticket" in answer) {
        props.onTicket(answer.ticket);
        return null;
      }
      return answer;
    },
    (s) => s && props.onDone(s),
  );
  return (
    <form onSubmit={submit} aria-label={props.provider.name}>
      <label>
        <span className="label-line">
          User name <span className="hint">{props.provider.name}</span>
        </span>
        <input value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="username" spellCheck={false} required />
      </label>
      <PasswordInput label="Password" value={password} onChange={(e) => setPassword(e.target.value)} autoComplete="current-password" required />
      {error && <p className="error">{error}</p>}
      <button className="primary" disabled={busy}>
        {busy ? "Signing in…" : `Sign in with ${props.provider.name}`}
      </button>
    </form>
  );
}

type Page = "dashboard" | "overview" | "workflows" | "pipelines" | "templates" | "runs" | "logs" | "credentials" | "files" | "tables" | "members" | "audit" | "settings" | "apps"; // app generator: apps; audit log

const PAGE_TITLES: Record<Page, string> = {
  dashboard: "Dashboard",
  overview: "All workspaces",
  workflows: "Workflows",
  pipelines: "Pipelines",
  templates: "Templates",
  runs: "Runs",
  logs: "Logs",
  credentials: "Credentials",
  files: "Files",
  tables: "Tables", // data tables
  apps: "Apps", // app generator
  members: "Members",
  audit: "Audit log",
  settings: "Settings",
};

/** Where the studio is: a page, or one workflow. Kept in the address, so a page can be bookmarked. */
function routeOf(address: string): { page: Page; id: string | null } {
  // A page's own part of the address only: what follows # or ? is the page's to read.
  const path = address.split(/[?#]/)[0] ?? "";
  const workflow = path.match(/^\/workflows\/([A-Za-z0-9-]+)/);
  if (workflow) return { page: "workflows", id: workflow[1] ?? null };
  const page = path.split("/")[1] as Page;
  // The dashboard is home: where the studio opens, and where an address it does not know leads.
  return { page: ["overview", "workflows", "pipelines", "templates", "runs", "logs", "credentials", "files", "tables", "members", "audit", "settings", "apps"].includes(page) ? page : "dashboard", id: null };
}

/** The workspace last shown in this browser, if the user still has it. */
function remembered(session: Session): string {
  let kept = "";
  try {
    kept = localStorage.getItem("openduct.workspace") ?? "";
  } catch {
    kept = "";
  }
  return session.workspaces.some((w) => w.id === kept) ? kept : (session.workspaces[0]?.id ?? "");
}

function Studio(props: { session: Session; onSignedOut: () => void }) {
  const [session, setSession] = useState(props.session);
  const [route, setRoute] = useState(() => routeOf(location.pathname));
  const [workspace, setCurrent] = useState(() => remembered(props.session));
  setWorkspace(workspace);
  useEffect(() => {
    const back = () => setRoute(routeOf(location.pathname));
    addEventListener("popstate", back);
    return () => removeEventListener("popstate", back);
  }, []);
  const go = (path: string) => {
    history.pushState(null, "", path);
    setRoute(routeOf(path));
  };
  /** Another workspace: its dashboard, or the place asked for (the side's list opens its workflows). */
  const choose = (id: string, path = "/dashboard") => {
    try {
      localStorage.setItem("openduct.workspace", id);
    } catch {
      // A browser that keeps nothing: the choice lasts this visit.
    }
    setCurrent(id);
    // Another workspace: its own tabs, and none of this one's workflows kept.
    setAlive([]);
    setLooks({});
    go(path);
  };
  /** A place in another workspace (an alert's, a client's): that workspace, then the place. */
  const openAt = (id: string, path: string) => {
    if (id !== workspace) choose(id);
    go(path);
  };
  const madeWorkspace = async (id: string) => {
    const fresh = await api.session();
    if (fresh) setSession(fresh);
    choose(id);
  };
  const signOut = async () => {
    const elsewhere = await api.signOut().catch(() => null);
    // Signed in through an identity provider that signs people out too: there next, and back to the sign-in page.
    if (elsewhere) window.location.assign(elsewhere);
    else props.onSignedOut();
  };
  const [chosenFold, setFolded] = useFolded();
  const narrow = useNarrow();
  const folded = chosenFold || narrow;
  // The workspaces column beside the rail: folded on a wide window, until it is hidden.
  const [paneChosen, setPane] = usePane();
  const pane = folded && !narrow && paneChosen;
  const newWorkflow = async () => {
    try {
      const made = await api.create({ format: 2, name: "New workflow", trigger: { webhook: {} }, steps: [] });
      go(`/workflows/${made.id}`);
    } catch {
      go("/workflows");
    }
  };
  const current = session.workspaces.find((w) => w.id === workspace);
  const role = current?.role ?? "viewer";
  // custom roles: what the person may do here, as the studio says; a built-in role's, from older studios.
  const may = (p: Permission) => (current?.permissions ? current.permissions.includes(p) : role !== "viewer");
  const canEdit = may("edit_workflows");
  const tabs = useTabs(workspace);
  const here = route.id ? `/workflows/${route.id}` : `/${route.page}`;
  // What each workflow has to look at before it goes live, by id: the list's counts, read again on each move, and
  // each open workflow's own as it is saved. The side counts the workflows with any; a workflow's tab, its own.
  const [looks, setLooks] = useState<Record<string, number>>({});
  useEffect(() => {
    let live = true;
    api
      .workflows()
      .then((all) => live && setLooks(Object.fromEntries(all.map((w) => [w.id, w.look ?? 0]))))
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [workspace, here]);
  const lookOf = (path: string) => looks[routeOf(path).id ?? ""] ?? 0;
  const [lookAsked, setLookAsked] = useState<{ id: string; from: HTMLElement; n: number } | null>(null);
  const askLook = (path: string, from: HTMLElement) => {
    const id = routeOf(path).id;
    if (!id) return;
    if (path !== here) go(path);
    setLookAsked({ id, from, n: Date.now() });
  };
  // Every page and workflow opened stays open as a tab.
  useEffect(() => tabs.open(here, route.id ? "Workflow" : PAGE_TITLES[route.page]), [here, tabs.open]);
  // The workflows opened in this visit, each kept as it is (its changes not yet saved too) while its tab is open.
  const [alive, setAlive] = useState<string[]>([]);
  useEffect(() => {
    if (route.id && !alive.includes(route.id)) setAlive([...alive, route.id]);
  }, [route.id]);
  const open = new Set(tabs.tabs.map((t) => t.path));
  const kept = alive.filter((id) => open.has(`/workflows/${id}`));
  const close = (path: string) => {
    const at = tabs.tabs.findIndex((t) => t.path === path);
    tabs.close(path);
    // As a browser does: the tab to its right opens, else the one to its left.
    if (path === here) go((tabs.tabs[at + 1] ?? tabs.tabs[at - 1])?.path ?? "/workflows");
  };
  const renamed = async () => {
    const fresh = await api.session();
    if (fresh) setSession(fresh);
  };
  /** A workspace deleted: the list again, and another workspace if it was this one. */
  const removedWorkspace = async (id: string) => {
    const fresh = await api.session();
    if (fresh) setSession(fresh);
    const next = fresh?.workspaces.find((w) => w.id !== id)?.id;
    if (id === workspace && next) choose(next);
  };
  return (
    <div className={`shell${folded ? " folded" : ""}${pane ? " with-pane" : ""}`}>
      <Sidebar
        workspaces={session.workspaces}
        workspace={workspace}
        onChoose={choose}
        canMake={session.account.admin && !session.embedded}
        installationAdmin={session.account.admin}
        onMade={madeWorkspace}
        onRenamed={renamed}
        onRemoved={removedWorkspace}
        account={session.account.name}
        onSignOut={session.embedded ? undefined : signOut}
        page={route.page}
        inWorkflow={!!route.id}
        admin={role === "admin" || may("manage_members") || may("read_audit")}
        canEdit={canEdit}
        folded={folded}
        narrow={narrow}
        onFold={setFolded}
        pane={pane}
        onPane={setPane}
        onGo={go}
        onNewWorkflow={newWorkflow}
        lookWorkflows={Object.values(looks).filter((n) => n > 0).length}
      />
      <div className="work">
        <TabBar
          tabs={tabs.tabs.map((t) => (t.path.startsWith("/workflows/") ? { ...t, look: lookOf(t.path) } : t))}
          current={here}
          onGo={go}
          onClose={close}
          onLook={askLook}
          end={<><KeepingBadge keeping={session.keeping} /><Bell key={workspace} onOpenAt={openAt} /></>} />
        <HoldNotice /> {/* the installation's hold */}
        <Approvals key={`approvals/${workspace}`} /> {/* approvals */}
        <ComputerSessions key={`computer/${workspace}`} /> {/* computer use */}
          {kept.map((id) => (
            <div key={`${workspace}/${id}`} className="kept" hidden={route.id !== id}>
              <Editor
                id={id}
                active={route.id === id}
                onTitle={(title, dirty, look) => {
                  tabs.name(`/workflows/${id}`, title, dirty);
                  setLooks((now) => (now[id] === look ? now : { ...now, [id]: look }));
                }}
                lookAsked={lookAsked?.id === id ? lookAsked : undefined}
                onGone={() => close(`/workflows/${id}`)}
              />
            </div>
          ))}
          {!route.id && page()}
      </div>
    </div>
  );

  function page() {
    return route.page === "credentials" ? (
        <Credentials key={workspace} canEdit={may("edit_credentials")} hash={location.hash} workspace={workspace} />
      ) : route.page === "files" ? (
        <Files key={workspace} canEdit={may("edit_data")} />
      ) : route.page === "tables" ? ( // data tables
        <Tables key={workspace} canEdit={may("edit_data")} />
      ) : route.page === "apps" ? ( // app generator
        <Apps key={workspace} canEdit={canEdit} />
      ) : route.page === "members" ? (
        <Members key={workspace} workspace={workspace} me={session.account.id} />
      ) : route.page === "audit" ? ( // audit log
        <Audit key={workspace} installationAdmin={session.account.admin} />
      ) : route.page === "pipelines" ? (
        <Pipelines key={workspace} canEdit={canEdit} />
      ) : route.page === "overview" ? (
        <AllWorkspaces current={workspace} onOpenAt={openAt} />
      ) : route.page === "dashboard" ? (
        <Dashboard key={workspace} session={session} workspace={workspace} canEdit={canEdit} onGo={go} onOpenClient={openAt} onNewWorkflow={newWorkflow} />
      ) : route.page === "templates" ? (
        <Templates key={workspace} onOpen={(id) => go(`/workflows/${id}`)} />
      ) : route.page === "runs" ? (
        <Runs key={workspace} onOpen={(id) => go(`/workflows/${id}`)} />
      ) : route.page === "logs" ? (
        <Logs />
      ) : route.page === "settings" ? (
        <Settings
          key={workspace}
          session={session}
          workspace={workspace}
          onRenamed={renamed}
          onGo={go}
          tabs={tabs.tabs.length}
          onCloseTabs={() => tabs.tabs.filter((t) => t.path !== "/dashboard" && t.path !== "/settings").forEach((t) => tabs.close(t.path))}
        />
      ) : (
        <Workflows key={workspace} onOpen={(id) => go(`/workflows/${id}`)} onTemplates={() => go("/templates")} />
      );
  }
}
