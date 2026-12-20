// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// "Used by", in the editor's Uses view: the workflows whose steps run this one, and what of their calls its contract
// would break - a field it needs that a caller does not give, a field it does not take, a value written into a step
// that does not fit. While the workflow has changes not yet saved, it is the draft's contract that is checked, so a
// change that breaks a caller is seen before it is saved.

import { useEffect, useState } from "react";
import { api, type Callers, type Definition } from "./api";
import "./uses.css";

/** The workflows that call workflow `id`, held to its contract: the saved one, or `draft`'s when it is given. */
export function CallersPanel(props: { id: string; draft: Definition | null }) {
  const [shown, setShown] = useState<Callers | null>(null);
  const [trouble, setTrouble] = useState("");
  const draft = props.draft ? JSON.stringify(props.draft) : "";
  useEffect(() => {
    let current = true;
    // A draft is asked about once its changes pause, not at each key pressed.
    const timer = setTimeout(
      () => {
        api
          .callers(props.id, props.draft)
          .then((c) => {
            if (!current) return;
            setShown(c);
            setTrouble("");
          })
          .catch((e: Error) => current && setTrouble(e.message));
      },
      props.draft ? 300 : 0,
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [props.id, draft]);
  const open = (id: string) => {
    history.pushState(null, "", `/workflows/${id}`);
    dispatchEvent(new PopStateEvent("popstate"));
  };
  if (trouble) return <p className="error banner">{trouble}</p>;
  if (!shown) return null;
  const which = props.draft ? "the changes not yet saved" : "the saved version";
  return (
    <section className="uses-group callers" aria-label="Used by">
      <h3>Used by</h3>
      {shown.callers.length === 0 ? (
        <p className="hint">No workflow of this workspace runs it.</p>
      ) : (
        <p className="hint">
          {shown.contract
            ? `Each caller's input held to its contract, as ${which} says it.`
            : "It has no contract: what its callers give it is not checked before it runs."}
        </p>
      )}
      {shown.breaks > 0 && (
        <p className="error" role="alert">
          {shown.breaks === 1 ? "1 caller would break" : `${shown.breaks} callers would break`}: their calls do not fit {which}.
        </p>
      )}
      <ul>
        {shown.callers.map((c) => (
          <li key={c.id} className={c.problems.length > 0 ? "missing" : ""}>
            <button className="link" onClick={() => open(c.id)}>
              {c.name}
            </button>{" "}
            <span className="hint">at {c.steps.join(", ")}</span>
            {c.problems.length > 0 && (
              <ul className="caller-problems">
                {c.problems.map((p) => (
                  <li key={p}>
                    <code>{p}</code>
                  </li>
                ))}
              </ul>
            )}
          </li>
        ))}
      </ul>
    </section>
  );
}
