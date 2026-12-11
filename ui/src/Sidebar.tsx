// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The studio's side: its pages by what they are for, a quick find (Ctrl+K / Cmd+K) for pages and workflows, the
// workspaces (scrolling when they are many), and at its foot, on one row, who is signed in, light or dark, settings
// and signing out. It starts folded to a rail of icons, the workspaces in a column beside it, as the web console's
// side is, by default, the workspaces in the next column;
// the column hides, the current workspace's mark in the rail showing it again, and a button opens the side with every
// page's name - each choice remembered in this browser.

import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, type WorkflowSummary } from "./api";
import { Wordmark } from "./Wordmark";
import { LookCount, lookWorkflowsWords } from "./LookFirst";

const PATHS: Record<string, string> = {
  workflows: "M4 6h6v4H4zM14 14h6v4h-6zM10 8h2a2 2 0 0 1 2 2v4",
  dashboard: "M3.5 17a8.5 8.5 0 1 1 17 0M12 17l4.2-5.2M7 17h.01M17 17h.01",
  plus: "M12 5v14M5 12h14",
  templates: "M12 3 3 8l9 5 9-5zM3 12.5l9 5 9-5M3 17l9 5 9-5",
  workflow: "M5 4h6v5H5zM13 15h6v5h-6zM8 9v3a2 2 0 0 0 2 2h4a2 2 0 0 1 2 2",
  pipelines: "M3 8h12l-3-3M15 8l-3 3M21 16H9l3-3M9 16l3 3M19 8h2M3 16h2",
  runs: "M3 12h4l3-8 4 16 3-8h4",
  logs: "M4 4h16v16H4zM8 9l3 3-3 3M13 15h4",
  audit: "M6 3h9l4 4v14H6zM14 3v5h5M9 13l2 2 4-4M9 18h6", // audit log
  settings:
    "M12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z",
  credentials: "M15 7a4 4 0 1 1-3.9 4.9L4 19v-3h2v-2h2l1.1-1.1A4 4 0 0 1 15 7zM16 10h.01",
  files: "M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z",
  tables: "M3 5h18v14H3zM3 10h18M3 15h18M9 10v9", // data tables
  apps: "M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM16.5 13v7M13 16.5h7", // app generator
  members: "M16 19v-1a4 4 0 0 0-4-4H7a4 4 0 0 0-4 4v1M9.5 10a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7zM21 19v-1a4 4 0 0 0-3-3.9M16 3.1a3.5 3.5 0 0 1 0 6.8",
  find: "M11 18a7 7 0 1 0 0-14 7 7 0 0 0 0 14zM21 21l-4.3-4.3",
  system: "M4 5h16v11H4zM9 20h6M12 16v4",
  light: "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8zM12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4",
  dark: "M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5z",
  signout: "M15 17l5-5-5-5M20 12H9M9 4H5a1 1 0 0 0-1 1v14a1 1 0 0 0 1 1h4",
  fold: "M12 7l-5 5 5 5M18 7l-5 5 5 5",
  unfold: "M6 7l5 5-5 5M12 7l5 5-5 5",
  // Hiding the workspaces column: a panel, its side marked off, a < inside - an arrow inside, for the workspaces
  // column only.
  more: "M6.2 12a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0zM13.2 12a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0zM20.2 12a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0z",
  pencil: "M4 20h4L19 9l-4-4L4 16zM14 6l4 4",
  tick: "M5 12.5l4.5 4.5L19 7.5",
  cross: "M6.5 6.5l11 11M17.5 6.5l-11 11",
  chevron: "M9 6l6 6-6 6",
  trash: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
  "hide-column": "M5 3.5h14a1.5 1.5 0 0 1 1.5 1.5v14a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 19V5A1.5 1.5 0 0 1 5 3.5zM9 3.5v17M16 9l-3 3 3 3",
};

export function Glyph({ name, size = 18 }: { name: string; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}

export type Theme = "system" | "light" | "dark";

function kept<T extends string>(key: string, fallback: T): T {
  try {
    return (localStorage.getItem(key) as T | null) ?? fallback;
  } catch {
    return fallback;
  }
}

function keep(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // A browser that keeps nothing: the choice lasts this visit.
  }
}

export function applyTheme(theme: Theme) {
  if (theme === "system") delete document.documentElement.dataset.theme;
  else document.documentElement.dataset.theme = theme;
}

/** The theme, as chosen in this browser: shared by the side's switch and the settings page. */
export function useTheme(): [Theme, (t: Theme) => void] {
  const [theme, setTheme] = useState<Theme>(() => kept<Theme>("openduct.theme", "system"));
  useEffect(() => {
    const changed = () => setTheme(kept<Theme>("openduct.theme", "system"));
    addEventListener("openduct-theme", changed);
    return () => removeEventListener("openduct-theme", changed);
  }, []);
  return [
    theme,
    (t) => {
      keep("openduct.theme", t);
      applyTheme(t);
      setTheme(t);
      dispatchEvent(new Event("openduct-theme"));
    },
  ];
}

/** Whether the page is dark now: chosen so, or following a computer set to dark. */
function isDark(theme: Theme): boolean {
  if (theme !== "system") return theme === "dark";
  try {
    return matchMedia("(prefers-color-scheme: dark)").matches;
  } catch {
    return false;
  }
}

/** Whether the window is narrow: the side then folds to its rail by itself. */
export function useNarrow(): boolean {
  const query = "(max-width: 52rem)";
  const [narrow, setNarrow] = useState(() => (typeof matchMedia === "function" ? matchMedia(query).matches : false));
  useEffect(() => {
    if (typeof matchMedia !== "function") return;
    const list = matchMedia(query);
    const changed = () => setNarrow(list.matches);
    list.addEventListener?.("change", changed);
    return () => list.removeEventListener?.("change", changed);
  }, []);
  return narrow;
}

export function useFolded(): [boolean, (f: boolean) => void] {
  const [folded, setFolded] = useState(() => kept<string>("openduct.side", "folded") === "folded");
  return [
    folded,
    (f) => {
      setFolded(f);
      keep("openduct.side", f ? "folded" : "open");
    },
  ];
}

/** Whether the workspaces column beside the rail is shown: it is, until it is hidden. */
export function usePane(): [boolean, (shown: boolean) => void] {
  const [shown, setShown] = useState(() => kept<string>("openduct.side-pane", "shown") === "shown");
  return [
    shown,
    (next) => {
      setShown(next);
      keep("openduct.side-pane", next ? "shown" : "hidden");
    },
  ];
}

export function Sidebar(props: {
  /** The signed-in person's workspaces, with their role in each (an admin's renames it). */
  workspaces: { id: string; name: string; role?: string }[];
  workspace: string;
  /** A workspace chosen, and where to go in it (its dashboard when not said). */
  onChoose: (id: string, path?: string) => void;
  /** The installation's admin makes workspaces. */
  canMake: boolean;
  onMade: (id: string) => void;
  /** A workspace renamed, or deleted (by the installation's admin), from its row's menu. */
  onRenamed?: () => void;
  onRemoved?: (id: string) => void;
  /** The installation's admin: the log is theirs to read. */
  installationAdmin: boolean;
  account: string;
  /** Signing out; none in a frame of another site (embedding), whose page signs its people in and out. */
  onSignOut?: () => void;
  page: string;
  inWorkflow: boolean;
  admin: boolean;
  canEdit: boolean;
  folded: boolean;
  /** The window is narrow: folded by itself. */
  narrow?: boolean;
  onFold: (folded: boolean) => void;
  /** Folded, whether the workspaces column beside the rail is shown; and showing or hiding it. */
  pane?: boolean;
  onPane?: (shown: boolean) => void;
  onGo: (path: string) => void;
  onNewWorkflow: () => void;
  /** How many workflows have things to look at before they go live: a red count on Workflows, folded or not. */
  lookWorkflows?: number;
}) {
  const [theme, choose] = useTheme();
  const [finding, setFinding] = useState(false);
  useEffect(() => applyTheme(theme), [theme]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setFinding(true);
      }
    };
    addEventListener("keydown", key);
    return () => removeEventListener("keydown", key);
  }, []);
  const item = (page: string, label: string, glyph = page, count?: { n: number; says: string }) => (
    <a
      className={props.page === page && !(props.inWorkflow && page !== "workflows") ? "here" : ""}
      href={`/${page}`}
      title={props.folded ? label : undefined}
      onClick={(e) => {
        e.preventDefault();
        props.onGo(`/${page}`);
      }}
    >
      <Glyph name={glyph} />
      <span className="label">{label}</span>
      {count && count.n > 0 && <LookCount n={count.n} label={count.says} className="side-look" />}
    </a>
  );
  // Folded on a wide window, the workspaces are in their own column; with it hidden, the rail holds the current one's
  // mark, which shows it again.
  const columned = props.folded && !props.narrow && !!props.onPane;
  return (
    <>
      <nav className={`side${props.folded ? " folded" : ""}`} aria-label="Studio">
        <div className="brand-row">
          {/* The name with the mark as its D; folded, there is room for the mark alone. */}
          {props.folded ? (
            <img src="/favicon.svg" alt="OpenDuct" width={24} height={24} />
          ) : (
            <span className="label">
              <Wordmark height={32} />
            </span>
          )}
          {!props.narrow && !props.folded && (
            <button className="fold" onClick={() => props.onFold(true)} aria-label="Hide the side menu" title="Hide the side menu">
              <Glyph name="fold" size={14} />
            </button>
          )}
        </div>
        {/* Folded, the button that shows the side again sits under the mark, over Find, highlighted so it stands out:
            a highlight, before Find, for contrast. */}
        {!props.narrow && props.folded && (
          <button className="fold show-side" onClick={() => props.onFold(false)} aria-label="Show the side menu" title="Show the side menu">
            <Glyph name="unfold" size={14} />
          </button>
        )}
        <div className="top">
          <button className="find" onClick={() => setFinding(true)} title={props.folded ? "Find (Ctrl+K)" : undefined}>
            <Glyph name="find" />
            <span className="label">Find</span>
            <kbd className="label">⌘K</kbd>
          </button>
        </div>
        <div className="group">{item("dashboard", "Dashboard")}</div>
        <div className="group">
          <span className="heading label">Build</span>
          {item("workflows", "Workflows", "workflows", { n: props.lookWorkflows ?? 0, says: lookWorkflowsWords(props.lookWorkflows ?? 0) })}
          {item("pipelines", "Pipelines")}
          {item("templates", "Templates")}
          {props.canEdit && (
            <button className="item" title={props.folded ? "New workflow" : undefined} onClick={props.onNewWorkflow}>
              <Glyph name="plus" />
              <span className="label">New workflow</span>
            </button>
          )}
        </div>
        <div className="group">
          <span className="heading label">Watch</span>
          {item("runs", "Runs")}
          {props.installationAdmin && item("logs", "Logs")}
        </div>
        <div className="group">
          <span className="heading label">Connect</span>
          {item("credentials", "Credentials")}
          {item("files", "Files")}
          {item("tables", "Tables") /* data tables */}
          {item("apps", "Apps") /* app generator */}
        </div>
        {props.admin && (
          <div className="group">
            <span className="heading label">Team</span>
            {item("members", "Members")}
            {item("audit", "Audit log") /* audit log */}
          </div>
        )}
        {!props.folded && !props.narrow && props.onPane ? (
          // Open on a wide window: the current workspace only, opening the workspaces column, where they are chosen,
          // made, renamed and deleted. A phone's drawer has no column, and keeps the whole list.
          <WorkspaceEntry {...props} onShow={() => (props.onFold(true), props.onPane?.(true))} />
        ) : !columned ? (
          <Workspaces {...props} />
        ) : (
          !props.pane && <WorkspaceMark {...props} onShow={() => props.onPane?.(true)} />
        )}
        <div className="foot">
          <div className="account" title={props.folded ? props.account : undefined}>
            <span className="avatar" aria-hidden="true">
              {props.account.trim().charAt(0).toUpperCase() || "?"}
            </span>
            <span className="label name" title={props.account}>
              {props.account}
            </span>
            <button
              className="foot-button"
              aria-label={isDark(theme) ? "Light" : "Dark"}
              title={isDark(theme) ? "Make it light" : "Make it dark"}
              onClick={() => choose(isDark(theme) ? "light" : "dark")}
            >
              <Glyph name={isDark(theme) ? "light" : "dark"} size={16} />
            </button>
            <button className={`foot-button${props.page === "settings" ? " here" : ""}`} aria-label="Settings" title="Settings" onClick={() => props.onGo("/settings")}>
              <Glyph name="settings" size={16} />
            </button>
            {props.onSignOut && (
              <button className="foot-button signout" aria-label="Sign out" title="Sign out" onClick={props.onSignOut}>
                <Glyph name="signout" size={16} />
              </button>
            )}
          </div>
        </div>
        {finding && <Find admin={props.admin} onGo={props.onGo} onClose={() => setFinding(false)} />}
      </nav>
      {columned && props.pane && (
        <nav className="side side-pane" aria-label="Workspaces column">
          <Workspaces {...props} folded={false} onHide={() => props.onPane?.(false)} />
        </nav>
      )}
    </>
  );
}

/** The current workspace's mark in the rail, with the workspaces column hidden: it shows the column again. */
function WorkspaceMark(props: { workspaces: { id: string; name: string }[]; workspace: string; onShow: () => void }) {
  const here = props.workspaces.find((w) => w.id === props.workspace);
  const name = here?.name ?? "";
  return (
    <div className="group workspaces">
      <div className="ws-list">
        <button className="ws-item here" aria-label="Show the workspaces" title={`${name ? `${name} - ` : ""}show the workspaces`} onClick={props.onShow}>
          <span className="ws-mark" style={{ background: `hsl(${hueOf(name)} 62% 46%)` }} aria-hidden="true">
            {name.trim().charAt(0).toUpperCase() || "?"}
          </span>
        </button>
      </div>
    </div>
  );
}

/** The open side's workspaces, as labels: the heading, then each workspace's mark and name, the current one marked.
 *  Clicked anywhere - the heading, a workspace - the side folds to its rail and the workspaces column shows, where they
 *  are made, renamed and deleted; a workspace clicked is also chosen, and its workflows open. */
function WorkspaceEntry(props: {
  workspaces: { id: string; name: string }[];
  workspace: string;
  onShow: () => void;
  onChoose: (id: string, path?: string) => void;
  onGo: (path: string) => void;
}) {
  return (
    <div className="group workspaces ws-labels">
      <button className="ws-entry ws-entry-head" aria-label="Show the workspaces" title="Show the workspaces" onClick={props.onShow}>
        <span className="heading label">Workspaces</span>
      </button>
      {props.workspaces.map((w) => (
        <button
          key={w.id}
          className={`ws-entry${w.id === props.workspace ? " here" : ""}`}
          aria-label={w.name}
          aria-current={w.id === props.workspace ? "true" : undefined}
          title={`${w.name} - its workflows, and the workspaces column`}
          onClick={() => {
            if (w.id !== props.workspace) props.onChoose(w.id, "/workflows");
            else props.onGo("/workflows");
            props.onShow();
          }}
        >
          <span className="ws-entry-row">
            <span className="ws-mark" style={{ background: `hsl(${hueOf(w.name)} 62% 46%)` }} aria-hidden="true">
              {w.name.trim().charAt(0).toUpperCase() || "?"}
            </span>
            <span className="label">{w.name}</span>
            <Glyph name="chevron" size={14} />
          </span>
        </button>
      ))}
    </div>
  );
}

/** A workspace's name being typed, a new one or a new name for one: a row like a workspace's own - its mark, in the
 *  name's colour as it is typed, the name, a ✓ and a × - Enter keeps it, Escape leaves it; nothing under it but a
 *  trouble, when there is one. */
function NameRow(props: {
  name: string;
  onName: (name: string) => void;
  label: string;
  placeholder?: string;
  /** What the ✓ does: "Add", "Save". */
  keep: string;
  ready: boolean;
  onKeep: () => void;
  onCancel: () => void;
  trouble: string;
  role?: string;
}) {
  const typed = props.name.trim();
  return (
    <form
      className="ws-edit"
      role={props.role}
      onSubmit={(e) => {
        e.preventDefault();
        props.onKeep();
      }}
    >
      <span className="ws-mark" style={{ background: typed ? `hsl(${hueOf(typed)} 62% 46%)` : undefined }} aria-hidden="true">
        {typed.charAt(0).toUpperCase()}
      </span>
      <input
        autoFocus
        aria-label={props.label}
        placeholder={props.placeholder}
        value={props.name}
        maxLength={100}
        onChange={(e) => props.onName(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onCancel();
          else if (e.key === "Enter") {
            e.preventDefault();
            props.onKeep();
          }
        }}
      />
      <button type="submit" className="ws-edit-keep" aria-label={props.keep} title={`${props.keep} (Enter)`} disabled={!props.ready}>
        <Glyph name="tick" size={14} />
      </button>
      <button type="button" className="ws-edit-cancel" aria-label="Cancel" title="Cancel (Esc)" onClick={props.onCancel}>
        <Glyph name="cross" size={14} />
      </button>
      {props.trouble && <span className="error">{props.trouble}</span>}
    </form>
  );
}

/** A workspace's colour, from its name: the same each time. */
function hueOf(name: string): number {
  let h = 0;
  for (const c of name) h = (h * 31 + c.charCodeAt(0)) % 360;
  return h;
}

/** The workspaces, filling the side's room below its pages and scrolling when they are many; the current one marked.
 *  Each has a menu (…) to rename it, for its admins, and to delete it, for the installation's admin while another
 *  remains: a workspace could be neither renamed nor deleted before. */
function Workspaces(props: {
  workspaces: { id: string; name: string; role?: string }[];
  workspace: string;
  /** A workspace chosen, and where to go in it (its dashboard when not said). */
  onChoose: (id: string, path?: string) => void;
  canMake: boolean;
  onMade: (id: string) => void;
  onRenamed?: () => void;
  onRemoved?: (id: string) => void;
  folded: boolean;
  page: string;
  onGo: (path: string) => void;
  /** In the column beside the rail: hiding the column. */
  onHide?: () => void;
}) {
  const [making, setMaking] = useState(false);
  const [name, setName] = useState("");
  const [trouble, setTrouble] = useState("");
  // A row's menu, where its … button is; the row being renamed; the workspace asked about before it is deleted.
  const [menu, setMenu] = useState<{ id: string; top: number; right: number } | null>(null);
  const [renaming, setRenaming] = useState("");
  const [removing, setRemoving] = useState<{ id: string; name: string } | null>(null);
  const canRename = (w: { role?: string }) => !props.folded && !!props.onRenamed && w.role === "admin";
  const canRemove = !props.folded && !!props.onRemoved && props.canMake && props.workspaces.length > 1;
  useEffect(() => {
    if (!menu) return;
    const away = (e: Event) => {
      if (!(e.target instanceof Element && e.target.closest(".ws-menu, .ws-more"))) setMenu(null);
    };
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") setMenu(null);
    };
    const shut = () => setMenu(null);
    addEventListener("mousedown", away);
    addEventListener("keydown", key);
    addEventListener("resize", shut);
    return () => {
      removeEventListener("mousedown", away);
      removeEventListener("keydown", key);
      removeEventListener("resize", shut);
    };
  }, [menu]);
  const menuOf = props.workspaces.find((w) => w.id === menu?.id);
  const make = async () => {
    if (!name.trim()) return;
    try {
      const made = await api.addWorkspace(name.trim());
      setName("");
      setMaking(false);
      setTrouble("");
      props.onMade(made.id);
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot make it");
    }
  };
  return (
    <div className="group workspaces">
      <div className="heading-row">
        <span className="heading label">Workspaces</span>
        <span className="heading-tools">
          {props.canMake && !props.folded && (
            <button
              className="heading-add"
              aria-label="New workspace"
              title="New workspace"
              onClick={() => {
                setMaking(!making);
                setMenu(null);
                setRenaming("");
              }}
            >
              <Glyph name="plus" size={14} />
            </button>
          )}
          {props.onHide && (
            <button className="heading-add" aria-label="Hide the workspaces" title="Hide the workspaces" onClick={props.onHide}>
              <Glyph name="hide-column" size={16} />
            </button>
          )}
        </span>
      </div>
      <div className="ws-list" role="list" aria-label="Workspaces">
        {props.workspaces.length > 1 && (
          <button
            role="listitem"
            className={`ws-item ws-all${props.page === "overview" ? " here" : ""}`}
            title="Every workspace at a glance"
            onClick={() => props.onGo("/overview")}
          >
            <span className="ws-mark ws-mark-all" aria-hidden="true">
              <Glyph name="dashboard" size={12} />
            </span>
            <span className="label">All workspaces</span>
          </button>
        )}
        {props.workspaces.map((w) =>
          renaming === w.id ? (
            <RenameWorkspace
              key={w.id}
              id={w.id}
              name={w.name}
              onDone={(changed) => {
                setRenaming("");
                if (changed) props.onRenamed?.();
              }}
            />
          ) : (
            <div key={w.id} role="listitem" className="ws-row">
              <button
                className={`ws-item${w.id === props.workspace && props.page !== "overview" ? " here" : ""}`}
                aria-current={w.id === props.workspace ? "true" : undefined}
                title={w.name}
                // A workspace clicked, the current one too: its workflows.
                onClick={() => (w.id !== props.workspace ? props.onChoose(w.id, "/workflows") : props.onGo("/workflows"))}
              >
                <span className="ws-mark" style={{ background: `hsl(${hueOf(w.name)} 62% 46%)` }} aria-hidden="true">
                  {w.name.trim().charAt(0).toUpperCase() || "?"}
                </span>
                <span className="label">{w.name}</span>
              </button>
              {(canRename(w) || canRemove) && (
                <button
                  className="ws-more"
                  aria-label={`More for ${w.name}`}
                  aria-haspopup="menu"
                  aria-expanded={menu?.id === w.id}
                  title="Rename or delete"
                  onClick={(e) => {
                    const at = e.currentTarget.getBoundingClientRect();
                    setMenu(menu?.id === w.id ? null : { id: w.id, top: at.bottom + 4, right: innerWidth - at.right });
                    setMaking(false);
                  }}
                >
                  <Glyph name="more" size={16} />
                </button>
              )}
            </div>
          ),
        )}
        {making && !props.folded && (
          <NameRow
            name={name}
            onName={setName}
            label="New workspace's name"
            placeholder="New workspace"
            keep="Add"
            ready={!!name.trim()}
            onKeep={make}
            onCancel={() => {
              setMaking(false);
              setTrouble("");
            }}
            trouble={trouble}
          />
        )}
      </div>
      {menu &&
        menuOf &&
        createPortal(
          <div className="ws-menu" role="menu" aria-label={`${menuOf.name}: rename or delete`} style={{ top: menu.top, right: menu.right }}>
            {canRename(menuOf) && (
              <button
                role="menuitem"
                onClick={() => {
                  setRenaming(menuOf.id);
                  setMenu(null);
                  setMaking(false);
                }}
              >
                <Glyph name="pencil" size={14} />
                Rename
              </button>
            )}
            {canRemove && (
              <button
                role="menuitem"
                className="ws-menu-danger"
                onClick={() => {
                  setRemoving({ id: menuOf.id, name: menuOf.name });
                  setMenu(null);
                }}
              >
                <Glyph name="trash" size={14} />
                Delete…
              </button>
            )}
          </div>,
          document.body,
        )}
      {removing && (
        <RemoveWorkspace
          {...removing}
          onClose={() => setRemoving(null)}
          onRemoved={(id) => {
            setRemoving(null);
            props.onRemoved?.(id);
          }}
        />
      )}
    </div>
  );
}

/** A workspace's new name, in its row: Enter saves it, Escape leaves it as it was. */
function RenameWorkspace(props: { id: string; name: string; onDone: (changed: boolean) => void }) {
  const [name, setName] = useState(props.name);
  const [trouble, setTrouble] = useState("");
  const save = async () => {
    const next = name.trim();
    if (!next || next === props.name) return props.onDone(false);
    try {
      await api.renameWorkspace(props.id, next);
      props.onDone(true);
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot rename it");
    }
  };
  return (
    <NameRow
      role="listitem"
      name={name}
      onName={setName}
      label="The workspace's new name"
      keep="Save"
      ready={!!name.trim()}
      onKeep={save}
      onCancel={() => props.onDone(false)}
      trouble={trouble}
    />
  );
}

/** Deleting a workspace, asked first: what goes with it, and the server's word if it stays (a live workflow). */
function RemoveWorkspace(props: { id: string; name: string; onClose: () => void; onRemoved: (id: string) => void }) {
  const [busy, setBusy] = useState(false);
  const [trouble, setTrouble] = useState("");
  const remove = async () => {
    setBusy(true);
    setTrouble("");
    try {
      await api.removeWorkspace(props.id);
      props.onRemoved(props.id);
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot delete it");
      setBusy(false);
    }
  };
  return createPortal(
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <div
        className="modal ws-remove"
        role="dialog"
        aria-modal="true"
        aria-label="Delete the workspace"
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onClose();
        }}
      >
        <h3>Delete “{props.name}”?</h3>
        <p>Its workflows, credentials, files, tables and runs leave the studio with it, for everyone in it. There is no undo in the studio.</p>
        <p className="hint">A workspace with a live workflow stays: make its workflows drafts first.</p>
        {trouble && <p className="error">{trouble}</p>}
        <div className="ws-remove-actions">
          <button className="quiet" autoFocus onClick={props.onClose}>
            Keep it
          </button>
          <button className="danger" disabled={busy} onClick={remove}>
            <Glyph name="trash" size={14} />
            {busy ? "Deleting…" : "Delete it"}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}

/** Find a page or a workflow by name: arrow keys to move, Enter to go, Escape to close. */
function Find(props: { admin: boolean; onGo: (path: string) => void; onClose: () => void }) {
  const [query, setQuery] = useState("");
  const [workflows, setWorkflows] = useState<WorkflowSummary[]>([]);
  const [active, setActive] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.focus();
    api
      .workflows()
      .then(setWorkflows)
      .catch(() => undefined);
  }, []);
  const all = useMemo(() => {
    const pages = [
      { label: "Dashboard", hint: "page", path: "/dashboard" },
      { label: "Workflows", hint: "page", path: "/workflows" },
      { label: "Pipelines", hint: "page", path: "/pipelines" },
      { label: "Templates", hint: "page", path: "/templates" },
      { label: "Runs", hint: "page", path: "/runs" },
      { label: "Credentials", hint: "page", path: "/credentials" },
      { label: "Files", hint: "page", path: "/files" },
      { label: "Tables", hint: "page", path: "/tables" }, // data tables
      { label: "Apps", hint: "page", path: "/apps" }, // app generator
      ...(props.admin ? [{ label: "Members", hint: "page", path: "/members" }] : []),
      ...(props.admin ? [{ label: "Audit log", hint: "page", path: "/audit" }] : []), // audit log
      { label: "Settings", hint: "page", path: "/settings" },
    ];
    return [...pages, ...workflows.map((w) => ({ label: w.name, hint: w.active ? "workflow, live" : "workflow", path: `/workflows/${w.id}` }))];
  }, [workflows, props.admin]);
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const found = all.filter((i) => words.every((w) => `${i.label} ${i.hint}`.toLowerCase().includes(w))).slice(0, 12);
  useEffect(() => setActive(0), [query]);
  const go = (path: string) => {
    props.onGo(path);
    props.onClose();
  };
  return (
    <div className="modal-backdrop" onMouseDown={(e) => e.target === e.currentTarget && props.onClose()}>
      <div
        className="modal find-window"
        role="dialog"
        aria-modal="true"
        aria-label="Find"
        onKeyDown={(e) => {
          if (e.key === "Escape") props.onClose();
          else if (e.key === "ArrowDown") {
            e.preventDefault();
            setActive((a) => Math.min(a + 1, found.length - 1));
          } else if (e.key === "ArrowUp") {
            e.preventDefault();
            setActive((a) => Math.max(a - 1, 0));
          } else if (e.key === "Enter" && found[active]) go(found[active].path);
        }}
      >
        <input ref={input} className="search" type="search" placeholder="Find a page or a workflow" aria-label="Find" value={query} onChange={(e) => setQuery(e.target.value)} />
        <ul>
          {found.map((i, n) => (
            <li key={i.path}>
              <button className={n === active ? "active" : ""} onMouseEnter={() => setActive(n)} onClick={() => go(i.path)}>
                <span>{i.label}</span>
                <span className="hint">{i.hint}</span>
              </button>
            </li>
          ))}
          {found.length === 0 && <li className="hint">Nothing matches.</li>}
        </ul>
      </div>
    </div>
  );
}
