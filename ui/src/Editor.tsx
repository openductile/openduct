// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// One workflow: its trigger and steps, tried out on sample input, turned on and off, and watched as it runs.

import { StepTools, StepText, duplicate } from "./StepWindowTools"; // a step switched off, copied, seen as text
import { StepOutputMore } from "./StepOutputMore"; // a failed step's fixes, its fields to use, its last runs
import { CredentialsReload } from "./StepCredential"; // credentials made in a step's window
import { Sym } from "./Sym";
import { FailureKind } from "./FailureKind"; // a failed step's request: not sent, answered, may have arrived
import { Aside } from "./CatchErr"; // CatchErr: its records, run again or resolved one by one
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { TriggerSettings } from "./Trigger";
// forms-and-resume
import { WaitingRuns } from "./FormBuilder";
import {
  api,
  type CredentialSummary,
  type Definition,
  type Metrics,
  type Run,
  type StepRun,
  type WorkflowRecord,
} from "./api";
import { AddStepDialog } from "./flow/AddStep";
import { Canvas, type Selection } from "./flow/Canvas";
import { StepOutput } from "./flow/Output";
import { InputPane, writable, type Box } from "./flow/Input";
import { Popup } from "./flow/Popup";
import { Icon } from "./flow/Icon";
import { triggerSummary } from "./flow/look";
import { startedBy, triggersOf } from "./triggers"; // several triggers
import { insertAt, keyOf, moveAt, removeAt, replaceAt, stepAt, type StepPath } from "./flow/paths";
import { navigation, placeOf } from "./flow/StepTools";
import { CredentialsContext, StepCard, fresh, names, registerApps } from "./Steps";
import { InStepWindow } from "./Grow";
import { Promote } from "./Promote"; // developer CI/CD
import { WorkflowDocument } from "./WorkflowDocument"; // the workflow as a PDF document
import { AgentCalls } from "./StepsAgent"; // AI agents
import { FilesIn, SharedLink } from "./StepsFiles"; // files
import { GoalLine, GoalStat } from "./Goal"; // a workflow's goal
import { withCases } from "./Cases"; // kept cases
import { CostLine, CostStat } from "./Cost"; // what runs cost
import { RunReplay } from "./Replay"; // a kept run replayed, and kept as a case
import { PlannedLine } from "./Schedule"; // a scheduled run's give or take
import { Versions } from "./VersionsView"; // named versions, compared and restored
import { UsesView } from "./Uses"; // what uses what
import { CallersPanel } from "./Callers"; // contract: its callers, and what a change would break
import { NoteButtons, NoteWindow, type Opened } from "./flow/CanvasNotes"; // notes and groups on the canvas
import { TestNote } from "./TestNote"; // test runs
import { LookButton, LookList, lookKey } from "./LookFirst";
import { PaneHandle, usePanes } from "./flow/PaneHandle";

type Tab = "build" | "history" | "aside" | "versions" | "uses";


export function Editor(props: {
  id: string;
  /** Its tab is the open one. */
  active: boolean;
  /** Its name, whether it has changes not yet saved, and how many things it has to look at before it goes live. */
  onTitle: (title: string, dirty: boolean, look: number) => void;
  onGone: () => void;
  /** Its tab's count was pressed (`from`): the list opens under it. */
  lookAsked?: { from: HTMLElement; n: number };
}) {
  const [record, setRecord] = useState<WorkflowRecord | null>(null);
  // A step's window: whether its Input and Output panes are shown (kept in this browser).
  const [panes, showPanes] = usePanes();
  const [definition, setDefinition] = useState<Definition | null>(null);
  const [documenting, setDocumenting] = useState(false); // the workflow as a PDF document
  const [dirty, setDirty] = useState(false);
  const [tab, setTab] = useState<Tab>("build");
  const [message, setMessage] = useState<{ kind: "error" | "ok"; text: string } | null>(null);
  const [deleting, setDeleting] = useState(false);
  const [credentials, setCredentials] = useState<CredentialSummary[]>([]);
  // Read again when one is made or connected in a step's window.
  const reloadCredentials = async () => setCredentials(await api.credentials());
  const [selection, setSelection] = useState<Selection>(null);
  const [adding, setAdding] = useState<StepPath | null>(null);
  const [noting, setNoting] = useState<Opened | null>(null); // notes and groups on the canvas
  const [run, setRun] = useState<Run | null>(null);
  // What the trigger really gave the last preview or run: what each step's Input shows.
  const [given, setGiven] = useState<unknown>(undefined);
  const tried = (t: Tried) => {
    // The run with how its trigger started it, which each step's Input shows beside the record.
    setRun(t ? { ...t.run, trigger: t.run.trigger ?? t.trigger } : null);
    if (t) setGiven(t.input);
  };
  const [flash, setFlash] = useState("");
  // Of several triggers, the one Preview and Run start from: the first unless one is chosen.
  const [tryFrom, setTryFrom] = useState("");
  const flashTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  // The box last written in, in a step's window: where a field picked from its input goes.
  const box = useRef<Box | null>(null);
  // The step window's settings seen as text (YAML) in place of its form.
  const [asText, setAsText] = useState(false);
  // What to look at before it goes live: the list open, under what opened it (the toolbar's count or the tab's).
  const lookButton = useRef<HTMLButtonElement>(null);
  const [lookOpen, setLookOpen] = useState<{ from: () => HTMLElement | null; n: number } | null>(null);
  const showLook = (from: () => HTMLElement | null) => setLookOpen({ from, n: Date.now() });
  useEffect(() => {
    const asked = props.lookAsked?.from;
    if (asked) showLook(() => asked);
  }, [props.lookAsked?.n]);
  // Another tab open: the list closes with this one's page.
  useEffect(() => {
    if (!props.active) setLookOpen(null);
  }, [props.active]);

  const [, setAppsSeen] = useState(0);
  useEffect(() => {
    api
      .workflow(props.id)
      .then((r) => {
        setRecord(r);
        setDefinition(r.definition);
      })
      .catch((e: Error) => setMessage({ kind: "error", text: e.message }));
    api.credentials().then(setCredentials).catch(() => undefined);
    // The apps' steps and forms come from their definitions: drawn again once they are here.
    api
      .apps()
      .then((apps) => {
        registerApps(apps);
        setAppsSeen((n) => n + 1);
      })
      .catch(() => undefined);
  }, [props.id]);

  const taken = useMemo(() => names(definition?.steps ?? []), [definition]);
  // What to look at before it goes live: the saved record's, less those set aside since (not yet saved).
  const lookedAt = definition?.looked_at ?? [];
  const look = (record?.look ?? []).filter((w) => !lookedAt.includes(lookKey(w)) && !lookedAt.includes(w.code));
  useEffect(() => {
    if (definition) props.onTitle(definition.name || "Untitled", dirty, look.length);
  }, [definition?.name, dirty, look.length]);
  // Another step's window, or none: its form, not the last one's text.
  const openedAt = selection?.kind === "step" ? keyOf(selection.at) : "";
  useEffect(() => setAsText(false), [openedAt]);
  if (!record || !definition) return <main className="page">{message?.text ?? ""}</main>;

  const edit = (next: Definition) => {
    setDefinition(next);
    setDirty(true);
    setMessage(null);
  };
  /** A word beside the name for a moment: what was just done. */
  const say = (text: string) => {
    setMessage(null);
    setFlash(text);
    clearTimeout(flashTimer.current);
    flashTimer.current = setTimeout(() => setFlash(""), 2600);
  };
  const save = async () => {
    try {
      const renamed = definition.name !== record.definition.name;
      const saved = await withCases((confirmed) => api.save(record.id, definition, confirmed));
      setRecord(saved);
      setDirty(false);
      say(renamed ? "Renamed and saved" : "Saved");
      return true;
    } catch (e) {
      setMessage({ kind: "error", text: e instanceof Error ? e.message : "cannot save" });
      return false;
    }
  };
  const toggle = async () => {
    if (dirty && !(await save())) return;
    try {
      const changed = await withCases((confirmed) => api.setActive(record.id, !record.active, confirmed));
      setRecord(changed);
      say(record.active ? "Made a draft: nothing starts it but Test" : "Live: it runs from now on");
      // Turned on with things still to look at: they are shown then, as the bar over the canvas showed them.
      if (changed.active && (changed.look?.length ?? 0) > 0) showLook(() => lookButton.current);
    } catch (e) {
      setMessage({ kind: "error", text: e instanceof Error ? e.message : "cannot change it" });
    }
  };
  const remove = async () => {
    await api.remove(record.id).catch(() => undefined);
    props.onGone();
  };
  const steps = definition.steps ?? [];
  const setSteps = (next: typeof steps) => edit({ ...definition, steps: next });

  const selected = selection?.kind === "step" ? stepAt(steps, selection.at) : undefined;
  // Its trigger in words; of several, how many and the first's kind.
  const several = triggersOf(definition);
  const starts = several.length > 1 ? { kind: triggerSummary(several[0]?.trigger).kind, line: `any of ${several.length} triggers` } : triggerSummary(definition.trigger);
  // A step's or the trigger's window: whether its changes are saved, Save itself, and Done.
  const windowFoot = (
    <>
      <span className={`foot-state${dirty ? " unsaved" : ""}`}>
        {dirty ? (
          "Not saved yet"
        ) : flash ? (
          <>
            <Mark d="M5 12l5 5L20 7" /> {flash}
          </>
        ) : (
          "All saved"
        )}
      </span>
      <button className="quiet" onClick={() => setSelection(null)}>
        Done
      </button>
      <button onClick={save} disabled={!dirty}>
        <Mark d="M5 12l5 5L20 7" />
        Save
      </button>
    </>
  );
  // The workflow's own buttons: what to look at before it goes live, on or off, save, delete.
  const actions = (
    <div className="editor-actions">
      {look.length > 0 && (
        <LookButton n={look.length} open={lookOpen !== null} button={lookButton} onPress={(b) => (lookOpen ? setLookOpen(null) : showLook(() => b))} />
      )}
      {/* Draft or live: whether its trigger starts runs ("On/Off" said less than this). */}
      <label
        className={`on-off${record.active ? " on" : ""}`}
        title={record.active ? "Live: its trigger starts runs. Click to make it a draft" : "Draft: nothing starts it but Test. Click to make it live"}
      >
        <span className="switch small">
          <input type="checkbox" checked={record.active} onChange={toggle} aria-label={record.active ? "Make it a draft" : "Make it live"} />
          <span />
        </span>
        {record.active ? "Live" : "Draft"}
      </label>
      <Promote name={record.definition.name} dirty={dirty} onOpen={() => look.length > 0 && showLook(() => lookButton.current)} /> {/* developer CI/CD */}
      <button className="save" onClick={save} disabled={!dirty}>
        Save
      </button>
      <button className="icon-only" aria-label="The workflow as a PDF" title="The workflow as a document: save it as a PDF" onClick={() => setDocumenting(true)}>
        <Sym name="document" />
      </button>
      {deleting ? (
        <span className="confirm">
          <button className="danger" onClick={remove}>
            <Sym name="trash" />
            Delete it
          </button>
          <button className="quiet" onClick={() => setDeleting(false)}>
            <Sym name="check" />
            Keep it
          </button>
        </span>
      ) : (
        <button className="icon-only danger-quiet" aria-label="Delete the workflow" title="Delete the workflow" onClick={() => setDeleting(true)}>
          <Mark d={VIEW_MARKS.trash} />
        </button>
      )}
    </div>
  );

  return (
    <main className="page editor">
      {documenting && definition && (
        <WorkflowDocument of={{ definition, active: record.active, version: record.version, updated: record.updated, dirty }} onClose={() => setDocumenting(false)} />
      )}
      <div className="editor-head">
        <label className="title-wrap" title="Rename the workflow" data-name={definition.name}>
          <input
            className="title"
            aria-label="Workflow name"
            value={definition.name}
            onChange={(e) => edit({ ...definition, name: e.target.value })}
            onKeyDown={(e) => {
              // Enter keeps the new name (the workflow saved); Escape puts back the one saved.
              if (e.key === "Enter") {
                e.preventDefault();
                e.currentTarget.blur();
                save();
              } else if (e.key === "Escape") {
                edit({ ...definition, name: record.definition.name });
                e.currentTarget.blur();
              }
            }}
            title="Rename it: Enter saves, Escape puts back"
          />
          <Mark d={VIEW_MARKS.rename} />
        </label>
        {flash && (
          <span className="saved-chip" role="status">
            <Mark d="M5 12l5 5L20 7" />
            {flash}
          </span>
        )}
        <button className="head-trigger" onClick={() => setSelection({ kind: "trigger" })} title="What starts it: click to change">
          <Icon kind={starts.kind} />
          <span>{starts.line}</span>
        </button>
        <nav className="views" role="tablist" aria-label="Views">
          {VIEWS.map((v) => (
            <button key={v.tab} role="tab" aria-selected={v.tab === tab} className={v.tab === tab ? "here" : ""} onClick={() => setTab(v.tab)}>
              <Mark d={VIEW_MARKS[v.tab]} />
              <span className="view-label">{v.label}</span>
              {v.tab === "versions" && <span className="view-count">v{record.version}</span>}
            </button>
          ))}
        </nav>
        {tab === "build" && <TryBar id={record.id} definition={definition} onRun={tried} from={tryFrom} onFrom={setTryFrom} />}
        {actions}
      </div>
      {record.refused && <p className="error banner">Not run: {record.refused}.</p> /* policies */}
      {lookOpen && (look.length > 0 || lookedAt.length > 0) && (
        <LookList
          key={lookOpen.n}
          look={look}
          setAside={lookedAt.length}
          anchor={lookOpen.from}
          onClose={() => setLookOpen(null)}
          onIgnore={(w) => edit({ ...definition, looked_at: [...lookedAt, lookKey(w)] })}
          onShowAgain={() => edit({ ...definition, looked_at: undefined })}
        />
      )}
      {message && <p className={message.kind === "error" ? "error banner" : "ok banner"}>{message.text}</p>}
      {tab === "build" && (
        <div className="build-canvas">
          <Canvas
            definition={definition}
            run={run}
            selection={selection}
            onSelect={setSelection}
            onAdd={(at) => setAdding(at)}
            onNote={setNoting}
          />
          <NoteButtons onOpen={setNoting} hasSteps={taken.size > 0} />
          {noting && (
            <NoteWindow opened={noting} definition={definition} stepNames={[...taken]} onChange={edit} onClose={() => setNoting(null)} />
          )}
          {selection?.kind === "trigger" && (
            <Popup label="Starts when" title={<h3>Starts when</h3>} onClose={() => setSelection(null)} footer={windowFoot}>
              <CredentialsContext.Provider value={credentials}>
                <CredentialsReload.Provider value={reloadCredentials}>
                  <TriggerSettings
                    definition={definition}
                    record={record}
                    onChange={edit}
                    index={selection.index}
                    onPick={(index) => setSelection({ kind: "trigger", index })}
                  />
                </CredentialsReload.Provider>
              </CredentialsContext.Provider>
            </Popup>
          )}
          {selection?.kind === "step" && selected && (
            <Popup
              label={selected.name ?? "A step"}
              wide
              expandable
              className={`with-input${panes.input ? "" : " no-input"}${panes.output ? "" : " no-output"}`}
              footer={windowFoot}
              title={<h3>{selected.name ?? "A step"}</h3>}
              onClose={() => setSelection(null)}
            >
              {panes.input && <InputPane definition={definition} at={selection.at} step={selected} input={given} run={run} box={box} />}
              <div
                className="popup-settings"
                onFocusCapture={(e) => {
                  if (writable(e.target)) box.current = e.target;
                }}
              >
                <StepWindowContext credentials={credentials} reload={reloadCredentials}>
                  <StepCard
                    key={JSON.stringify(selection.at)}
                    step={selected}
                    taken={taken}
                    onChange={(s) => setSteps(replaceAt(steps, selection.at, s))}
                    onRemove={() => {
                      setSteps(removeAt(steps, selection.at));
                      setSelection(null);
                    }}
                    // Moved within its own list, the window stays on it; at an end of the list nothing changes.
                    onUp={() => {
                      if (placeOf(steps, selection.at).earlier === null) return;
                      setSteps(moveAt(steps, selection.at, -1));
                      setSelection({ kind: "step", at: { ...selection.at, index: selection.at.index - 1 } });
                    }}
                    onDown={() => {
                      if (placeOf(steps, selection.at).later === null) return;
                      setSteps(moveAt(steps, selection.at, 1));
                      setSelection({ kind: "step", at: { ...selection.at, index: selection.at.index + 1 } });
                    }}
                    nav={navigation(steps, selection.at, (at) => setSelection({ kind: "step", at }))}
                    place={placeOf(steps, selection.at)}
                    tools={
                      <StepTools
                        step={selected}
                        onChange={(s) => setSteps(replaceAt(steps, selection.at, s))}
                        onDuplicate={() => {
                          const at = { ...selection.at, index: selection.at.index + 1 };
                          setSteps(insertAt(steps, at, duplicate(selected, taken)));
                          setSelection({ kind: "step", at });
                        }}
                        asText={asText}
                        onText={setAsText}
                      />
                    }
                    instead={asText && <StepText step={selected} taken={taken} onChange={(s) => setSteps(replaceAt(steps, selection.at, s))} onDone={() => setAsText(false)} />}
                  />
                </StepWindowContext>
                <PaneHandle side="input" shown={panes.input} onToggle={() => showPanes({ ...panes, input: !panes.input })} />
                <PaneHandle side="output" shown={panes.output} onToggle={() => showPanes({ ...panes, output: !panes.output })} />
              </div>
              {panes.output && <section className="popup-output">
                <div className="output-head">
                  <h4 className="pane-tag">Output</h4>
                  <TryHere id={record.id} definition={definition} onRun={tried} from={tryFrom} />
                </div>
                <StepOutput run={run} name={selected.name} steps={steps} at={selection.at} onOpen={(at) => setSelection({ kind: "step", at })} />
                <StepWindowContext credentials={credentials} reload={reloadCredentials}>
                  <StepOutputMore
                    id={record.id}
                    step={selected}
                    run={run}
                    credentials={credentials}
                    onShow={setRun}
                  />
                </StepWindowContext>
              </section>}
            </Popup>
          )}
          {adding && (
            <AddStepDialog
              where={adding.list.length === 0 ? undefined : "inside a branch or loop"}
              onClose={() => setAdding(null)}
              onPick={(kind) => {
                setSteps(insertAt(steps, adding, fresh(kind, taken)));
                setSelection({ kind: "step", at: adding });
                setAdding(null);
              }}
            />
          )}
        </div>
      )}
      {tab !== "build" && (
        <div className="tab-body">
          {tab === "history" && <History id={record.id} />}
          {tab === "aside" && <Aside id={record.id} />}
          {tab === "uses" && (
            <UsesView
              id={record.id}
              onOpen={(id) => {
                history.pushState(null, "", `/workflows/${id}`);
                dispatchEvent(new PopStateEvent("popstate"));
              }}
            />
          )}
          {tab === "uses" && <CallersPanel id={record.id} draft={dirty ? definition : null} />}
          {tab === "versions" && (
            <Versions
              id={record.id}
              onOpen={(d) => {
                edit(d);
                setTab("build");
              }}
              onRestored={() =>
                api.workflow(record.id).then((r) => {
                  setRecord(r);
                  setDefinition(r.definition);
                  setDirty(false);
                })
              }
            />
          )}
        </div>
      )}
    </main>
  );
}

/** A step's settings in its window: the workspace's credentials for its pickers, and its boxes showing formulas as chips. */
function StepWindowContext(props: { credentials: CredentialSummary[]; reload: () => Promise<void>; children: ReactNode }) {
  return (
    <InStepWindow.Provider value={true}>
      <CredentialsContext.Provider value={props.credentials}>
        <CredentialsReload.Provider value={props.reload}>{props.children}</CredentialsReload.Provider>
      </CredentialsContext.Provider>
    </InStepWindow.Provider>
  );
}

/** The editor's views, as its switcher shows them. */
const VIEWS: { tab: Tab; label: string }[] = [
  { tab: "build", label: "Build" },
  { tab: "history", label: "Runs" },
  { tab: "aside", label: "CatchErr" },
  { tab: "versions", label: "Versions" },
  { tab: "uses", label: "Uses" },
];

const VIEW_MARKS: Record<Tab | "rename" | "trash", string> = {
  build: "M4 6h6v4H4zM14 14h6v4h-6zM10 8h2a2 2 0 0 1 2 2v4",
  history: "M3 12h4l3-8 4 16 3-8h4",
  aside: "M12 3 2 20h20zM12 9v5M12 17h.01",
  versions: "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5M12 8v4l3 2",
  uses: "M6 6h4v4H6zM14 14h4v4h-4zM14 6h4v4h-4zM10 8h4M16 10v4",
  rename: "M4 20h4L19 9l-4-4L4 16zM14 6l4 4",
  trash: "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3",
};

/** A small mark for the try bar's buttons, drawn with a stroke on a 24x24 grid. */
function Mark({ d }: { d: string }) {
  return (
    <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d={d} />
    </svg>
  );
}

const MARKS = {
  test: "M7 5v14l11-7z",
  preview: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zM12 15a3 3 0 1 0 0-6 3 3 0 0 0 0 6z",
};

/** What came of a preview or a run made here: the run, and what the trigger really gave it. */
type Tried = { run: Run; input: unknown; trigger?: Record<string, unknown> } | null;

/**
 * Preview and Run: the workflow as it is being edited, on what its trigger really gives - the newest item, for a
 * trigger that checks an app. Preview shows each change and makes none; Run makes them. The same two for every
 * workflow, whatever its trigger and steps: what to read and change is the steps' own, never a button here.
 */
function useTry(id: string, definition: Definition, onRun: (tried: Tried) => void, from?: string) {
  const [busy, setBusy] = useState<"" | "preview" | "run">("");
  const [note, setNote] = useState<{ kind: "ok" | "error" | "failed"; text: string } | null>(null);
  const go = async (how: "preview" | "run") => {
    setBusy(how);
    setNote(null);
    try {
      // Of several triggers, the one chosen - while it is still one of them.
      const named = triggersOf(definition).some((t) => t.name === from) ? from : undefined;
      const tried = how === "run" ? await api.run(id, definition, named) : await api.preview(id, definition, named);
      onRun(tried);
      const run = tried.run;
      const what = run.status === "done" ? "It ran through" : run.status === "skipped" ? "It stopped at a condition" : `It failed at ${run.steps.at(-1)?.name ?? "a step"}`;
      const made = how === "run" ? ", its changes made" : ", nothing changed";
      setNote({ kind: run.status === "failed" ? "failed" : "ok", text: `${what}${made}, in ${run.ms} ms. Click a step to see its output.` });
    } catch (e) {
      onRun(null);
      setNote({ kind: "error", text: e instanceof Error ? e.message : `cannot ${how} it` });
    } finally {
      setBusy("");
    }
  };
  return { busy, note, setNote, go };
}

function TryButtons(props: { busy: "" | "preview" | "run"; go: (how: "preview" | "run") => void }) {
  return (
    <>
      <button className="try-test" disabled={!!props.busy} onClick={() => props.go("preview")} title="On what the trigger really gives: reads for real, shows each change and makes none">
        <Mark d={MARKS.preview} />
        {props.busy === "preview" ? "Previewing…" : "Preview"}
      </button>
      <button className="try-quiet" disabled={!!props.busy} onClick={() => props.go("run")} title="On what the trigger really gives, for real: its changes are made">
        <Mark d={MARKS.test} />
        {props.busy === "run" ? "Running…" : "Run"}
      </button>
    </>
  );
}

/** Preview or Run from a step's own window: the whole workflow, this step's output shown. */
function TryHere(props: { id: string; definition: Definition; onRun: (tried: Tried) => void; from?: string }) {
  const { busy, note, go } = useTry(props.id, props.definition, props.onRun, props.from);
  return (
    <span className="try-here">
      <TryButtons busy={busy} go={go} />
      {note?.kind === "error" && <span className="error">{note.text}</span>}
    </span>
  );
}

export function TryBar(props: { id: string; definition: Definition; onRun: (tried: Tried) => void; from?: string; onFrom?: (name: string) => void }) {
  const { busy, note, setNote, go } = useTry(props.id, props.definition, props.onRun, props.from);
  const named = triggersOf(props.definition).filter((t) => t.name);
  return (
    <div className="try">
      <div className="try-bar" role="toolbar" aria-label="Try it">
        {/* several triggers: which one Preview and Run start from */}
        {named.length > 1 && (
          <select className="try-from" aria-label="Start from" title="The trigger Preview and Run start from" value={props.from && named.some((t) => t.name === props.from) ? props.from : (named[0]?.name ?? "")} onChange={(e) => props.onFrom?.(e.target.value)}>
            {named.map((t) => (
              <option key={t.name} value={t.name}>
                {t.name}
              </option>
            ))}
          </select>
        )}
        <TryButtons busy={busy} go={go} />
      </div>
      {busy && <p className="try-note">Working…</p>}
      {note && (
        <p className={`try-note ${note.kind}`}>
          <span>{note.text}</span>
          <button aria-label="Dismiss" onClick={() => setNote(null)}>
            ×
          </button>
        </p>
      )}
    </div>
  );
}

/** What a run saved with it, to find it by: its run_data steps' names and values. */
export function RunData({ data }: { data: Record<string, string> }) {
  return (
    <span className="run-data">
      {Object.entries(data).map(([k, v]) => (
        <code key={k} title={`Find its runs with ${k}=${v} in the Runs page's search`}>
          {k}={v}
        </code>
      ))}
    </span>
  );
}

export function RunView({ run, workflow }: { run: Run; workflow?: string }) {
  return (
    <div className="run">
      <p>
        <span className={`status ${run.status}`}>{run.status}</span> in {run.ms} ms
        {run.error && <span className="error"> - {run.error}</span>}
        {run.error && <FailureKind failure={run} />}
        {run.data && <RunData data={run.data} />}
        {run.trace && (
          <span className="muted run-trace" title="The OpenTelemetry trace this run is in: look it up by this id in your tracing backend">
            {" "}
            - trace <code>{run.trace}</code>
          </span>
        )}
        {typeof run.trigger?.idempotency_key === "string" && (
          <span className="muted" title="Its call's key: a repeat of the call, with this key, is answered as it was and starts no run">
            {" "}
            - key <code>{run.trigger.idempotency_key}</code>
          </span>
        )}
      </p>
      {run.goal && (
        <p className="run-goal">
          <GoalLine goal={run.goal} />
        </p>
      )}
      <CostLine cost={run.cost} />
      <PlannedLine trigger={run.trigger} />
      {workflow && <RunReplay workflow={workflow} run={run} />}
      {run.hidden && <p className="hint">This workflow hides its runs&apos; values: its steps, how they ended and how long they took are shown, never what they read or gave.</p>}
      {run.kept === "steps" && <p className="hint">Only its steps were kept: how each ended and how long it took. The workflow&apos;s settings keep no values of such runs.</p>}
      <FilesIn value={run.event} label="Files it was given" /> {/* files */}
      <ol className="results">
        {run.steps.map((s, i) => (
          <li key={i} className={s.error ? "failed" : ""}>
            <details open={Boolean(s.error) || run.steps.length <= 3}>
              <summary>
                <strong>{s.name}</strong> <span className="hint">{s.kind}</span>
                {s.attempts > 1 && <span className="hint"> - {s.attempts} tries</span>}
                {s.error && <span className="error"> - {s.error}</span>}
                {s.error && <FailureKind failure={s} />}
              </summary>
              {isAi(s) ? <AiResult step={s} /> : <pre>{JSON.stringify(s.result, null, 2)}</pre>}
              <FilesIn value={s.result} /> {/* files */}
              {s.kind === "share_file" && <SharedLink result={s.result} />}
              <TestNote step={s} /> {/* test runs */}
              {s.logs && s.logs.length > 0 && (
                <>
                  <p className="hint">What it logged</p>
                  <pre className="logs">{s.logs.join("\n")}</pre>
                </>
              )}
            </details>
          </li>
        ))}
      </ol>
    </div>
  );
}

function when(ms?: number) {
  return ms ? new Date(ms).toLocaleString() : "";
}

function History({ id }: { id: string }) {
  const [runs, setRuns] = useState<Run[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    const load = () => api.runs(id).then((r) => live && setRuns(r)).catch(() => undefined);
    load();
    const every = setInterval(load, 3000);
    return () => {
      live = false;
      clearInterval(every);
    };
  }, [id]);
  if (runs.length === 0) return <div className="empty">No runs yet. They appear here as they happen.</div>;
  return (
    <>
    <MetricsView id={id} />
    {/* forms-and-resume */}
    <WaitingRuns id={id} />
    <table className="runs">
      <thead>
        <tr>
          <th>When</th>
          <th>Result</th>
          <th>Started by</th>
          <th>Took</th>
        </tr>
      </thead>
      <tbody>
        {runs.map((r) => (
          <RunRow key={r.run} run={r} workflow={id} open={open === r.run} onToggle={() => setOpen(open === r.run ? null : r.run ?? null)} />
        ))}
      </tbody>
    </table>
    </>
  );
}

function RunRow(props: { run: Run; workflow: string; open: boolean; onToggle: () => void }) {
  const r = props.run;
  return (
    <>
      <tr onClick={props.onToggle} className="clickable">
        <td>{when(r.at)}</td>
        <td>
          <span className={`status ${r.status}`}>{r.status}</span> {r.error && <span className="hint">{r.error}</span>}
          {!r.error && <GoalLine goal={r.goal} />}
        </td>
        <td>{startedBy(r.trigger)}</td>
        <td>{r.ms} ms</td>
      </tr>
      {props.open && (
        <tr>
          <td colSpan={4}>
            <RunView run={r} workflow={props.workflow} />
          </td>
        </tr>
      )}
    </>
  );
}

type AiShown = {
  text?: string;
  model?: string;
  finish_reason?: string;
  /** An agent's remembered turns are as its model was given them: a turn of tool calls has no content. */
  transcript?: { role: string; content?: string | null; remembered?: boolean; tool_calls?: { function?: { name?: string; arguments?: string } }[] }[];
  usage?: { prompt_tokens?: number | null; completion_tokens?: number | null; total_tokens?: number | null };
  metrics?: { latency_ms?: number; tokens_per_second?: number | null; ignored_settings?: string[] };
  json?: unknown;
};

export function isAi(step: StepRun) {
  const ai = step.kind === "ai" || step.kind === "agent" || ["classify", "sentiment", "extract", "summarise"].includes(step.kind); // more AI steps, AI agents
  return ai && Array.isArray((step.result as AiShown | null)?.transcript);
}

/** A tool call as a remembered turn holds it: its name and its arguments, as a turn of this run shows one. */
function calledAs(c: { function?: { name?: string; arguments?: string } }): string {
  return `${c.function?.name ?? "a tool"}(${c.function?.arguments ?? ""})`;
}

/** An AI step's result: its transcript as a conversation, and what it cost. */
export function AiResult({ step }: { step: StepRun }) {
  const r = step.result as AiShown;
  return (
    <div className="ai">
      <ol className="transcript">
        {(r.transcript ?? []).map((m, i) => (
          <li key={i} className={`said ${m.role}${m.remembered ? " remembered" : ""}`}>
            <span className="who">
              {m.role}
              {m.remembered && <span className="hint"> remembered</span>}
            </span>
            <span className="what">{m.content ?? (m.tool_calls ?? []).map(calledAs).join("\n")}</span>
          </li>
        ))}
      </ol>
      <p className="chips">
        {r.model && <span>{r.model}</span>}
        {r.usage?.total_tokens != null && (
          <span>
            {r.usage.prompt_tokens} in / {r.usage.completion_tokens} out
          </span>
        )}
        {r.metrics?.latency_ms != null && <span>{r.metrics.latency_ms} ms</span>}
        {r.metrics?.tokens_per_second != null && <span>{r.metrics.tokens_per_second} tokens/s</span>}
        {r.finish_reason && r.finish_reason !== "stop" && <span className="warn">{r.finish_reason}</span>}
        {r.metrics?.ignored_settings?.length ? <span className="warn">ignored: {r.metrics.ignored_settings.join(", ")}</span> : null}
      </p>
      {r.json !== undefined && <pre>{JSON.stringify(r.json, null, 2)}</pre>}
      {step.kind === "agent" && <AgentCalls step={step} />}
    </div>
  );
}

function MetricsView({ id }: { id: string }) {
  const [m, setM] = useState<Metrics | null>(null);
  useEffect(() => {
    api.metrics(id).then(setM).catch(() => undefined);
  }, [id]);
  if (!m || m.runs === 0) return null;
  return (
    <div className="metrics">
      <div className="stat">
        <strong>{m.runs}</strong>
        <span>runs</span>
      </div>
      <div className="stat">
        <strong>{m.success_percent ?? "-"}%</strong>
        <span>succeeded</span>
      </div>
      <div className="stat">
        <strong>{m.duration_ms.median} ms</strong>
        <span>median, {m.duration_ms.p95} ms p95</span>
      </div>
      <div className="stat">
        <strong>{m.tokens.total_tokens}</strong>
        <span>AI tokens</span>
      </div>
      <GoalStat goal={m.goal} />
      <CostStat cost={m.cost} />
      <table className="steps-metrics">
        <thead>
          <tr>
            <th>Step</th>
            <th>Average</th>
            <th>Failures</th>
            <th>Tokens</th>
          </tr>
        </thead>
        <tbody>
          {m.steps.map((s) => (
            <tr key={s.name}>
              <td>{s.name}</td>
              <td>{s.average_ms} ms</td>
              <td>{s.failures}</td>
              <td>{s.tokens || ""}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

