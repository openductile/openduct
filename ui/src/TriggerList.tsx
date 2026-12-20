// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Above a trigger's settings: the workflow's triggers by name, the one being changed picked; its name, which its runs
// say in trigger.name; and a trigger added or taken away. One trigger alone has no name and shows only "Add another".

import type { Definition } from "./api";
import { Icon } from "./flow/Icon";
import { triggerSummary } from "./flow/look";
import { MAX_TRIGGERS, addTrigger, isSeveral, nameProblem, removeTrigger, triggersOf, withTriggerName } from "./triggers";
import "./triggers.css";

export function TriggerList(props: { definition: Definition; at: number; onPick: (index: number) => void; onChange: (d: Definition) => void }) {
  const all = triggersOf(props.definition);
  const several = isSeveral(props.definition);
  const current = all[props.at];
  const name = current?.name ?? "";
  const problem = several ? nameProblem(name, all.filter((_, i) => i !== props.at).map((t) => t.name)) : "";
  const add = () => {
    const { definition, index } = addTrigger(props.definition);
    props.onChange(definition);
    props.onPick(index);
  };
  const remove = () => {
    props.onChange(removeTrigger(props.definition, props.at));
    props.onPick(Math.max(0, props.at - 1));
  };
  return (
    <div className="tg-list">
      {several && (
        <div className="tg-names" role="tablist" aria-label="Its triggers">
          {all.map((t, i) => (
            <button key={i} type="button" role="tab" aria-selected={i === props.at} className={i === props.at ? "here" : ""} onClick={() => props.onPick(i)}>
              <Icon kind={triggerSummary(t.trigger).kind} />
              <span>{t.name || "no name"}</span>
            </button>
          ))}
        </div>
      )}
      {several && current && (
        <label className="tg-field">
          <span className="tg-name">Its name</span>
          <input className="code" aria-label="The trigger's name" value={name} spellCheck={false} onChange={(e) => props.onChange(withTriggerName(props.definition, props.at, e.target.value.trim()))} />
          {problem ? (
            <span className="tg-hint error">{problem}</span>
          ) : (
            <span className="tg-hint">
              Its runs say <code>trigger.name</code> is {name}: a Switch step can give each trigger&apos;s fields one shape.
            </span>
          )}
        </label>
      )}
      <div className="tg-list-tools">
        {all.length < MAX_TRIGGERS && (
          <button type="button" className="quiet" onClick={add} title="Another way to start it: each run starts from the one that fired">
            + Add another trigger
          </button>
        )}
        {several && (
          <button type="button" className="quiet danger-quiet" onClick={remove}>
            Remove this trigger
          </button>
        )}
      </div>
    </div>
  );
}
