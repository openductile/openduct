// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A webhook's answer as it is written: an AI or agent step's words sent to the caller as the model writes them, as
// server-sent events or as plain text in chunks.

type Way = "events" | "text";

/** The AI and agent steps a webhook can stream, in a branch, a loop or a case too: not an agent with a guard. */
export function streamable(steps: unknown): string[] {
  const out: string[] = [];
  const walk = (value: unknown) => {
    if (Array.isArray(value)) return value.forEach(walk);
    if (!value || typeof value !== "object") return;
    const step = value as Record<string, unknown>;
    const agent = step.agent as Record<string, unknown> | undefined;
    if (typeof step.name === "string" && (step.ai !== undefined || (agent && typeof agent === "object" && agent.guard === undefined))) out.push(step.name);
    Object.values(step).forEach(walk);
  };
  walk(steps);
  return [...new Set(out)];
}

/** The trigger's `stream` as the window shows it: its step and how it is sent; none when it does not stream. */
export function streamOf(value: unknown): { step: string; as: Way; within?: string } | null {
  if (typeof value === "string" && value) return { step: value, as: "events" };
  if (!value || typeof value !== "object") return null;
  const s = value as Record<string, unknown>;
  return { step: String(s.step ?? ""), as: s.as === "text" ? "text" : "events", ...(typeof s.within === "string" ? { within: s.within } : {}) };
}

export function WebhookStream(props: { steps: unknown; value: unknown; onChange: (stream: unknown) => void }) {
  const now = streamOf(props.value);
  const names = streamable(props.steps);
  const set = (as: Way | "", step = now?.step || names[names.length - 1] || "") =>
    props.onChange(as ? { step, as, ...(now?.within ? { within: now.within } : {}) } : undefined);
  return (
    <div className="tg-field">
      <span className="tg-name">
        Answer as it is written <span className="tg-optional">optional</span>
      </span>
      <select aria-label="Answer as it is written" value={now?.as ?? ""} disabled={!now && names.length === 0} onChange={(e) => set(e.target.value as Way | "")}>
        <option value="">no: when the run is done</option>
        <option value="events">as events (text/event-stream)</option>
        <option value="text">as plain text, in chunks</option>
      </select>
      {now && (
        <select aria-label="Written by the step" value={now.step} onChange={(e) => set(now.as, e.target.value)}>
          {!names.includes(now.step) && <option value={now.step}>{now.step || "choose a step"}</option>}
          {names.map((n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
        </select>
      )}
      <p className="tg-hint">
        {names.length === 0 && !now
          ? "Add an AI or agent step first: its words can be sent to the caller as the model writes them."
          : "The step's words go to the caller as the model writes them, then how the run ended. An agent with a guard, or a step a guard step comes after, is never sent so: its answer is checked first. In a cluster, only a run on the node the call reached is."}
      </p>
    </div>
  );
}
