// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The workflows, on and off, as small tiles; and the templates a new one can start from, on a page of their own:
// each template a card showing the steps (and the services) it uses, by category, found by a search.

import { Sym } from "./Sym";
import { useEffect, useMemo, useState } from "react";
import { api, type Definition, type Step, type Template, type WorkflowSummary } from "./api";
import { withCases } from "./Cases"; // kept cases
import { Icon } from "./flow/Icon";
import { FAMILY, type Family } from "./flow/look";
import { innerLists, kindOf } from "./Steps";
import { LookCount, lookWords } from "./LookFirst";
import { FolderList, FolderTrail, NewFolder, PlaceEditor, TagChips, TagFilter } from "./Organise"; // folders and tags
import { type Organised, organiseApi } from "./organiseApi";
import { CARDS_PAGE_SIZE, usePages } from "./Pager";
import { triggersOf } from "./triggers";

const BLANK: Definition = { format: 2, name: "New workflow", trigger: { webhook: {} }, steps: [] };

const TRIGGERS: Record<string, string> = {
  webhook: "Webhook",
  schedule: "Schedule",
  topic: "Topic",
  manual: "By hand",
  failed: "When one fails",
  chat: "Chat", // chat trigger
};

/** The colour of a template's category. */
const CATEGORY: Record<string, Family> = {
  AI: "ai",
  Messaging: "message",
  Monitoring: "logic",
  Lookups: "data",
  Databases: "data",
  Streaming: "call",
  Code: "code",
  "E-commerce": "start",
  Basics: "control",
};

/** The kinds of step a workflow uses, in order, each once (branches and loops included). */
function kindsIn(steps: Step[] | undefined, into: string[] = []): string[] {
  for (const step of steps ?? []) {
    const kind = kindOf(step);
    if (!into.includes(kind)) into.push(kind);
    for (const inner of innerLists(step)) kindsIn(inner, into);
  }
  return into;
}

function triggerKind(trigger: unknown): string {
  if (typeof trigger === "string") return trigger;
  if (trigger && typeof trigger === "object") return Object.keys(trigger)[0] ?? "manual";
  return "manual";
}

/** When, in words a person reads at a glance. */
function ago(seconds: number): string {
  const s = Math.max(0, Date.now() / 1000 - seconds);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)} min ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} h ago`;
  if (s < 7 * 86400) return `${Math.floor(s / 86400)} d ago`;
  return new Date(seconds * 1000).toLocaleDateString();
}

/** A webhook whose token a template leaves empty is given one of its own: no two workflows share it - each of several too. */
export function withOwnToken(definition: Definition): Definition {
  const own = (trigger: unknown): unknown => {
    const hook = (trigger as { webhook?: Record<string, unknown> } | undefined)?.webhook;
    if (!hook || hook.token !== "") return trigger;
    const bytes = crypto.getRandomValues(new Uint8Array(24));
    // Letters, digits, '-' and '_': what Telegram takes as a secret token.
    const token = btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
    return { ...(trigger as Record<string, unknown>), webhook: { ...hook, token } };
  };
  if (Array.isArray(definition.triggers)) return { ...definition, triggers: definition.triggers.map(own) };
  const trigger = own(definition.trigger);
  return trigger === definition.trigger ? definition : { ...definition, trigger };
}

/** Make a workflow from a definition and open it; a failure is the page's to show. */
function useMake(onOpen: (id: string) => void, setTrouble: (t: string) => void) {
  return async (definition: Definition) => {
    try {
      const made = await api.create(withOwnToken(definition));
      onOpen(made.id);
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot make it");
    }
  };
}

export function Workflows(props: { onOpen: (id: string) => void; onTemplates: () => void }) {
  const [workflows, setWorkflows] = useState<WorkflowSummary[] | null>(null);
  const [trouble, setTrouble] = useState("");
  const [query, setQuery] = useState("");
  // folders and tags: the folder shown, the tags the list is narrowed to, and the workflow whose place is changed.
  const [organised, setOrganised] = useState<Organised | null>(null);
  const [here, setHere] = useState<string | null>(null);
  const [chosenTags, setChosenTags] = useState<string[]>([]);
  const [placing, setPlacing] = useState<string | null>(null);
  const load = () => {
    api
      .workflows()
      .then(setWorkflows)
      .catch((e: Error) => setTrouble(e.message));
    organiseApi
      .folders()
      .then(setOrganised)
      .catch(() => setOrganised(null));
  };
  useEffect(() => {
    load();
  }, []);
  const make = useMake(props.onOpen, setTrouble);
  const toggle = async (w: WorkflowSummary) => {
    try {
      await withCases((confirmed) => api.setActive(w.id, !w.active, confirmed));
      load();
    } catch (e) {
      setTrouble(e instanceof Error ? e.message : "cannot change it");
    }
  };
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  // A search or a tag looks in every folder; otherwise the list is the folder's own.
  const everywhere = words.length > 0 || chosenTags.length > 0;
  const tagged = (w: WorkflowSummary) => chosenTags.every((t) => (w.tags ?? []).some((own) => own.toLowerCase() === t.toLowerCase()));
  const shown = (workflows ?? []).filter((w) =>
    everywhere
      ? tagged(w) && words.every((word) => `${w.name} ${w.trigger} ${(w.triggers ?? []).map((t) => `${t.name} ${t.kind}`).join(" ")} ${(w.tags ?? []).join(" ")}`.toLowerCase().includes(word))
      : (w.folder ?? null) === here,
  );
  const go = (id: string | null) => {
    setHere(id);
    setQuery("");
    setChosenTags([]);
  };
  const on = (workflows ?? []).filter((w) => w.active).length;
  const { rows: page, pager } = usePages(shown, `${everywhere ? "" : here}|${query}|${chosenTags.join(",")}`);
  return (
    <main className="page list-page workflows-page">
      <div className="page-head">
        <div>
          <h1 className="visually-hidden">Workflows</h1>
          <p className="hint">{workflows === null ? "" : workflows.length === 0 ? "None yet: start from nothing or from a template." : `${workflows.length} in this workspace, ${on} live.`}</p>
        </div>
        <div className="head-tools">
          <input className="search" type="search" placeholder="Search workflows" aria-label="Search workflows" value={query} onChange={(e) => setQuery(e.target.value)} />
          {organised && <NewFolder organised={organised} here={here} onMade={load} setTrouble={setTrouble} />}
          <button className="quiet" onClick={props.onTemplates}>
            <Sym name="template" />
            From a template
          </button>
          <button onClick={() => make(BLANK)}>
            <Sym name="plus" />
            New workflow
          </button>
          {pager}
        </div>
      </div>
      {trouble && <p className="error banner">{trouble}</p>}
      {organised && (organised.folders.length > 0 || organised.tags.length > 0) && (
        <>
          <FolderTrail folders={organised.folders} here={everywhere ? null : here} onGo={go} />
          {!everywhere && <FolderList organised={organised} here={here} onGo={go} onChanged={load} setTrouble={setTrouble} />}
          <TagFilter organised={organised} chosen={chosenTags} onChange={setChosenTags} />
        </>
      )}
      {shown.length > 0 && (
        <ul className="workflow-list">
          {page.map((w) => (
            <li key={w.id} className={`${w.active ? "on" : ""}${placing === w.id ? " placing" : ""}`}>
              <span className="icon family-start">
                <Icon kind={w.trigger} />
              </span>
              <a
                className="wf-main"
                href={`/workflows/${w.id}`}
                title={w.name}
                onClick={(e) => {
                  e.preventDefault();
                  props.onOpen(w.id);
                }}
              >
                <span className="wf-name">{w.name}</span>
                <span className="wf-meta">
                  {TRIGGERS[w.trigger] ?? w.trigger}
                  {/* several triggers: the first's kind, and how many more */}
                  {(w.triggers?.length ?? 0) > 1 && <span title={w.triggers?.map((t) => t.name).join(", ")}> and {(w.triggers?.length ?? 1) - 1} more</span>}
                  <span aria-hidden="true"> · </span>
                  <span title={new Date(w.updated * 1000).toLocaleString()}>{ago(w.updated)}</span>
                  {everywhere && w.folder_path && <span> · {w.folder_path}</span>}
                </span>
                <TagChips tags={w.tags} />
              </a>
              {!!w.look && <LookCount n={w.look} label={lookWords(w.look)} className="wf-look" />}
              {organised?.change && placing !== w.id && (
                <button className="quiet wf-organise" onClick={() => setPlacing(w.id)} aria-label={`Folder and tags of ${w.name}`} title="Folder and tags">
                  <Sym name="folder" />
                </button>
              )}
              <label className="switch small" title={w.active ? "Live: click to make it a draft" : "Draft: click to make it live"}>
                <input type="checkbox" checked={w.active} onChange={() => toggle(w)} aria-label={`${w.name} on`} />
                <span />
              </label>
              {organised && placing === w.id && (
                <PlaceEditor
                  workflow={w}
                  organised={organised}
                  onCancel={() => setPlacing(null)}
                  onDone={() => {
                    setPlacing(null);
                    load();
                  }}
                  setTrouble={setTrouble}
                />
              )}
            </li>
          ))}
        </ul>
      )}
      {workflows && workflows.length > 0 && shown.length === 0 && (
        <p className="hint">{everywhere ? `No workflow matches${query ? ` "${query}"` : ""}${chosenTags.length ? ` with ${chosenTags.join(", ")}` : ""}.` : "No workflow in this folder yet: move one here with its folder button."}</p>
      )}
      {workflows && workflows.length === 0 && (
        <div className="empty-start">
          <button onClick={() => make(BLANK)}>
            <Sym name="plus" />
            Start from nothing
          </button>
          <button className="quiet" onClick={props.onTemplates}>
            <Sym name="template" />
            Browse the templates
          </button>
        </div>
      )}
    </main>
  );
}

/** The templates a workflow can start from: each a card showing the steps (and services) it uses, by category. */
export function Templates(props: { onOpen: (id: string) => void }) {
  const [templates, setTemplates] = useState<Template[] | null>(null);
  const [trouble, setTrouble] = useState("");
  const [query, setQuery] = useState("");
  const [category, setCategory] = useState("All");
  useEffect(() => {
    api
      .templates()
      .then(setTemplates)
      .catch((e: Error) => setTrouble(e.message));
  }, []);
  const make = useMake(props.onOpen, setTrouble);
  const all = templates ?? [];
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  const categories = useMemo(() => ["All", ...Array.from(new Set(all.map((t) => t.category))).sort()], [templates]);
  const gallery = all.filter(
    (t) =>
      (category === "All" || t.category === category) &&
      words.every((w) => `${t.name} ${t.description} ${t.category} ${kindsIn(t.definition.steps).join(" ")}`.toLowerCase().includes(w)),
  );
  const { rows: cards, pager: cardPager } = usePages(gallery, `${category}|${query}`, CARDS_PAGE_SIZE);
  return (
    <main className="page list-page templates-page">
      <div className="page-head">
        <div>
          <h1 className="visually-hidden">Templates</h1>
          <p className="hint">{templates === null ? "" : "Ready-made workflows: pick one, then make it yours."}</p>
        </div>
        <div className="head-tools">
          <input className="search" type="search" placeholder="Search templates" aria-label="Search templates" value={query} onChange={(e) => setQuery(e.target.value)} />
          {cardPager}
        </div>
      </div>
      {trouble && <p className="error banner">{trouble}</p>}
      <div className="filters" role="group" aria-label="Categories">
        {categories.map((c) => (
          <button key={c} className={c === category ? "filter here" : "filter"} onClick={() => setCategory(c)}>
            {c}
          </button>
        ))}
      </div>
      <div className="gallery">
        {cards.map((t) => {
          const kinds = kindsIn(t.definition.steps);
          const family = CATEGORY[t.category] ?? "control";
          return (
            <button key={t.id} className={`template-card family-${family}`} onClick={() => make(t.definition)}>
              <span className="tc-top">
                <span className="tc-icons">
                  <span className="icon family-start" title={TRIGGERS[triggerKind(triggersOf(t.definition)[0]?.trigger)]}>
                    <Icon kind={triggerKind(triggersOf(t.definition)[0]?.trigger)} />
                  </span>
                  {kinds.slice(0, 4).map((k) => (
                    <span key={k} className={`icon family-${FAMILY[k] ?? "data"}`} title={k}>
                      <Icon kind={k} />
                    </span>
                  ))}
                  {kinds.length > 4 && <span className="more">+{kinds.length - 4}</span>}
                </span>
                <span className="tc-category">{t.category}</span>
              </span>
              <strong>{t.name}</strong>
              <span className="tc-text">{t.description}</span>
              <span className="tc-foot">
                <span className="tc-use">Use this template</span>
              </span>
            </button>
          );
        })}
      </div>
      {templates && gallery.length === 0 && <p className="hint">No template matches.</p>}
    </main>
  );
}
