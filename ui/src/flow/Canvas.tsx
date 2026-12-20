// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The workflow as a diagram: what starts it, its steps joined by arrows, branches side by side, loops boxed. Click
// a step to change it and see what it gave back; the + on an arrow adds a step there. After a test or a preview
// each step shows whether it worked and how long it took.

import {
  BaseEdge,
  Controls,
  type Edge,
  EdgeLabelRenderer,
  type EdgeProps,
  getSmoothStepPath,
  Handle,
  MarkerType,
  type Node,
  type NodeProps,
  Position,
  ReactFlow,
  type ReactFlowInstance,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import "../stepWindow.css"; // a step switched off
import { useEffect, useMemo, useRef, useState } from "react";
import type { Definition, Run, Step } from "../api";
import { KINDS, kindOf } from "../Steps";
import { Icon } from "./Icon";
import { layout, NODE_W, type LaidNode } from "./layout";
import { FAMILY, summaryOf, triggerSummary } from "./look";
import { partsOf, statusOf, type Status } from "./Output";
import { sameStep, type StepPath } from "./paths";
import { noteNodeTypes, noteNodes, type Opened } from "./CanvasNotes"; // notes and groups on the canvas
import { placeNotes } from "./notes";
import { triggersOf } from "../triggers"; // several triggers

/** What is picked: a trigger (of several, the one at `index`), or a step. */
export type Selection = { kind: "trigger"; index?: number } | { kind: "step"; at: StepPath } | null;

type StepData = {
  step: Step;
  at: StepPath;
  status?: Status;
  ms?: number;
  selected: boolean;
};

type TriggerData = { trigger: unknown; selected: boolean; name?: string; index: number };
type EmptyData = { at: StepPath; label?: string; onAdd: (at: StepPath) => void };
type EdgeData = { insert?: StepPath; label?: string; around?: number; onAdd: (at: StepPath) => void };

const hidden = { opacity: 0, width: 6, height: 6, minWidth: 0, minHeight: 0, border: "none" };

function Ins() {
  return <Handle type="target" position={Position.Top} style={hidden} isConnectable={false} />;
}
function Outs() {
  return <Handle type="source" position={Position.Bottom} style={hidden} isConnectable={false} />;
}

function StatusMark({ status, ms }: { status?: Status; ms?: number }) {
  if (!status || status === "unreached") return null;
  const mark = status === "done" ? "✓" : status === "failed" ? "✕" : "–";
  return (
    <span className={`mark mark-${status}`} title={status === "stopped" ? "the run ended here" : status}>
      {mark}
      {ms !== undefined && status !== "stopped" && <small>{ms} ms</small>}
    </span>
  );
}

function StepNode({ data }: NodeProps<Node<StepData>>) {
  const kind = kindOf(data.step);
  const label = KINDS.find((k) => k.kind === kind)?.label ?? kind;
  const classes = ["flow-node", `family-${FAMILY[kind] ?? "data"}`];
  if (data.selected) classes.push("selected");
  if (data.status) classes.push(`status-${data.status}`);
  // Switched off: drawn faded, and said, so nobody wonders why it gives nothing.
  const off = data.step.off === true;
  if (off) classes.push("switched-off");
  return (
    <div className={classes.join(" ")} title={off ? `${label} - switched off: it does not run` : label}>
      <Ins />
      <span className="icon">
        <Icon kind={kind} />
      </span>
      <span className="words">
        <strong>
          {data.step.name ?? label}
          {off && <em className="off-tag">off</em>}
        </strong>
        <span>{summaryOf(kind, data.step) || label}</span>
      </span>
      <StatusMark status={data.status} ms={data.ms} />
      <Outs />
      {/* Where a loop's way back comes in: a repeat's as much as a for each's. */}
      {(kind === "for_each" || kind === "repeat" || kind === "rounds") && <Handle id="back" type="target" position={Position.Right} style={hidden} isConnectable={false} />}
    </div>
  );
}

function TriggerNode({ data }: NodeProps<Node<TriggerData>>) {
  const { kind, line } = triggerSummary(data.trigger);
  return (
    <div className={`flow-node family-start trigger${data.selected ? " selected" : ""}`}>
      <span className="icon">
        <Icon kind={kind} />
      </span>
      <span className="words">
        <small>{data.name ? `${data.name}: starts when` : "Starts when"}</small>
        <strong>{line}</strong>
      </span>
      <Outs />
    </div>
  );
}

function JoinNode() {
  return (
    <div className="flow-join">
      <Ins />
      <Outs />
      <Handle id="back" type="source" position={Position.Right} style={hidden} isConnectable={false} />
    </div>
  );
}

function EmptyNode({ data }: NodeProps<Node<EmptyData>>) {
  return (
    <button className="flow-empty nodrag" onClick={() => data.onAdd(data.at)}>
      <Ins />
      + add a step
      <Outs />
    </button>
  );
}

function EndNode() {
  return (
    <div className="flow-end">
      <Ins />
      End
    </div>
  );
}

function LoopBox({ data }: NodeProps<Node<{ label?: string }>>) {
  return (
    <div className="flow-box">
      <span>{data.label ?? "for each"}</span>
    </div>
  );
}

/** How far below a branching step, or above where branches join, the bar its lines share runs. */
const BAR = 10;
/** How tall a line's name over its + stands. */
const STACK = 36;

/**
 * Where a line's tools go. A branch's line leaves its step by a bar just under it, and its name and + sit on its own
 * drop, over the step it leads to; a branch's line back to the join drops from its last step to a bar just over the
 * join, its + on that drop, under the step. Neither sits on a bar the branches share, where it would read as any of
 * them. A line straight down has them halfway.
 */
export function edgePlaces(e: { sourceX: number; sourceY: number; targetX: number; targetY: number; joins: boolean }) {
  if (e.joins) {
    const centerY = e.targetY - BAR;
    return { centerY, x: e.sourceX, y: (e.sourceY + centerY) / 2 };
  }
  const centerY = Math.min(e.sourceY + BAR, (e.sourceY + e.targetY) / 2);
  return { centerY, x: e.targetX, y: Math.max((centerY + e.targetY) / 2, e.targetY - STACK / 2 - 6) };
}

function AddEdge(props: EdgeProps<Edge<EdgeData>>) {
  const joins = props.target.startsWith("join:");
  const fans = props.sourceX !== props.targetX || !!props.data?.label;
  const places = fans || joins ? edgePlaces({ ...props, joins }) : null;
  // Turning sooner than the bar is far: the path's own run out of a box (20px) would overshoot it and come back.
  const [path, midX, midY] = getSmoothStepPath({ ...props, borderRadius: 12, centerY: places?.centerY, offset: places ? BAR / 2 : undefined });
  const labelX = places?.x ?? midX;
  const labelY = places?.y ?? midY;
  const insert = props.data?.insert;
  // Its + shows only while the pointer is on the line (or on the + itself, by its own :hover): the + is drawn in a
  // layer of its own over the diagram, so the line's hover is told to it, not reached by a style.
  const [hot, setHot] = useState(false);
  return (
    <>
      <BaseEdge id={props.id} path={path} markerEnd={props.markerEnd} />
      {insert && <path d={path} className="edge-hover" onMouseEnter={() => setHot(true)} onMouseLeave={() => setHot(false)} />}
      <EdgeLabelRenderer>
        <div
          className={`edge-tools nodrag nopan${props.data?.label ? " stacked" : ""}${hot ? " hot" : ""}`}
          style={{ transform: `translate(-50%, -50%) translate(${labelX}px, ${labelY}px)` }}
        >
          {props.data?.label && <span className="edge-label">{props.data.label}</span>}
          {insert && (
            <button className="edge-add" aria-label="Add a step here" title="Add a step here" onClick={() => props.data?.onAdd(insert)}>
              {/* Drawn, not typed: a "+" of the font sits on its baseline, off the circle's middle. */}
              <svg viewBox="0 0 8 8" width="8" height="8" aria-hidden="true">
                <path d="M4 1v6M1 4h6" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" />
              </svg>
            </button>
          )}
        </div>
      </EdgeLabelRenderer>
    </>
  );
}

function BackEdge(props: EdgeProps<Edge<EdgeData>>) {
  // It comes back in at the loop step's right side: run as far right of the column as the layout says, past its box.
  const offset = Math.max(24, (props.data?.around ?? 0) - NODE_W / 2);
  const [path, labelX, labelY] = getSmoothStepPath({ ...props, borderRadius: 12, offset });
  return (
    <>
      <BaseEdge id={props.id} path={path} markerEnd={props.markerEnd} className="back-edge" />
      <EdgeLabelRenderer>
        <span className="edge-label back" style={{ transform: `translate(-50%, -50%) translate(${labelX + 18}px, ${labelY}px)` }}>
          {props.data?.label ?? "next item"}
        </span>
      </EdgeLabelRenderer>
    </>
  );
}

const nodeTypes = { step: StepNode, trigger: TriggerNode, join: JoinNode, empty: EmptyNode, end: EndNode, "loop-box": LoopBox, ...noteNodeTypes };
const edgeTypes = { add: AddEdge, back: BackEdge };

export function Canvas(props: {
  definition: Definition;
  run: Run | null;
  selection: Selection;
  onSelect: (s: Selection) => void;
  onAdd: (at: StepPath) => void;
  /** A note or a group clicked, or one to add. */
  onNote?: (what: Opened) => void;
}) {
  const laid = useMemo(() => layout(props.definition), [props.definition]);
  const parts = useMemo(() => partsOf(props.run), [props.run]);
  const triggers = triggersOf(props.definition);
  const nodes: Node[] = laid.nodes.map((n: LaidNode) => {
    const base = { id: n.id, position: { x: n.x, y: n.y }, draggable: false, connectable: false };
    switch (n.kind) {
      case "step": {
        const name = n.step?.name;
        const data: StepData = {
          step: n.step!,
          at: n.at!,
          status: statusOf(props.run, name),
          ms: name ? parts.get(name)?.ms : undefined,
          selected: props.selection?.kind === "step" && sameStep(props.selection.at, n.at!),
        };
        return { ...base, type: "step", data, style: { width: n.width } };
      }
      case "trigger": {
        const index = n.index ?? 0;
        const picked = props.selection?.kind === "trigger" && (props.selection.index ?? 0) === index;
        const data: TriggerData = { trigger: triggers[index]?.trigger, name: n.label, index, selected: picked };
        return { ...base, type: "trigger", data, style: { width: n.width } };
      }
      case "empty":
        return { ...base, type: "empty", data: { at: n.at!, label: n.label, onAdd: props.onAdd }, style: { width: n.width } };
      case "loop-box":
        return { ...base, type: "loop-box", data: { label: n.label }, selectable: false, zIndex: -1, style: { width: n.width, height: n.height } };
      case "end":
        return { ...base, type: "end", data: {}, selectable: false, style: { width: n.width } };
      default:
        // Its laid-out size, so its middle - where its lines go in and out - is the column's.
        return { ...base, type: "join", data: {}, selectable: false, style: { width: n.width, height: n.height } };
    }
  });
  // Notes beside the diagram, groups framing their steps: shown, never run.
  if (props.onNote) nodes.unshift(...noteNodes(placeNotes(laid, props.definition), props.onNote));
  const edges: Edge[] = laid.edges.map((e) => ({
    id: e.id,
    source: e.source,
    target: e.target,
    type: e.back ? "back" : "add",
    sourceHandle: e.back ? "back" : undefined,
    targetHandle: e.back ? "back" : undefined,
    data: { insert: e.insert, label: e.label, around: e.around, onAdd: props.onAdd },
    markerEnd: { type: MarkerType.ArrowClosed, width: 12, height: 12 },
  }));
  // When the canvas changes size - a window made smaller, the side folded, its tab shown after it was opened hidden -
  // the whole workflow is fitted again. Back at the size it was last seen at (its tab shown again), the view is
  // left as it was, zoom and all.
  const flow = useRef<ReactFlowInstance | null>(null);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    let last = "";
    const seen = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const w = Math.round(entry.contentRect.width);
      const h = Math.round(entry.contentRect.height);
      // Hidden: nothing to fit, and the size it had is kept to compare with.
      if (w === 0 || h === 0) return;
      const size = `${w}x${h}`;
      if (size === last) return;
      last = size;
      requestAnimationFrame(() => flow.current?.fitView({ padding: 0.18, maxZoom: 1 }));
    });
    seen.observe(el);
    return () => seen.disconnect();
  }, []);
  return (
    <div className="canvas" ref={box}>
      <ReactFlow
        onInit={(instance) => {
          flow.current = instance;
        }}
        nodes={nodes}
        edges={edges}
        nodeTypes={nodeTypes}
        edgeTypes={edgeTypes}
        // The arrowheads in the lines' own colour (--xy-edge-stroke, set from --flow-edge), not a fixed light grey.
        defaultMarkerColor={null}
        fitView
        fitViewOptions={{ padding: 0.18, maxZoom: 1 }}
        minZoom={0.2}
        maxZoom={1.6}
        nodesDraggable={false}
        nodesConnectable={false}
        onNodeClick={(_, node) => {
          if (node.type === "trigger") props.onSelect({ kind: "trigger", index: (node.data as TriggerData).index });
          else if (node.type === "step") props.onSelect({ kind: "step", at: (node.data as StepData).at });
        }}
        onPaneClick={() => props.onSelect(null)}
      >
        <Controls showInteractive={false} />
      </ReactFlow>
    </div>
  );
}
