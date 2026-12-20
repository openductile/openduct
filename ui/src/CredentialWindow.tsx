// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A credential's window: its kind, picked from tiles, then that kind's fields by their plain names - opened from the
// Credentials page, and from a step's window to add the credential the step needs without leaving it. Signing in at a
// service goes there in the page by default; a step's window passes `signIn` to open the sign-in in a window of its
// own instead.

import { Sym } from "./Sym";
import { Grow } from "./Grow";
import { useState, type FormEvent, type ReactNode } from "react";
import { PROVIDERS, filledBy, type Provider } from "./aiProviders";
import { api, type CredentialKind } from "./api";
import { KEPT_FIELDS, kindLook, fieldLook, STORE_HINT } from "./credentialLook";
import { BrandIcon, Icon } from "./flow/Icon";
import { Popup } from "./flow/Popup";
import { Copy } from "./Trigger";

export type Editing = { name: string; kind: string | null; fresh: boolean };

/** Off to a service to sign in: the page goes there, and comes back to Credentials once it is done. */
const goThere = (url: string) => {
  location.href = url;
};

export function CredentialWindow(props: {
  kinds: CredentialKind[];
  comeBack: { address?: string | null; needs?: string | null };
  editing: Editing;
  /** Kept: the credential's name. */
  onDone: (name: string) => void;
  onCancel: () => void;
  /** Where a sign-in at a service goes: the page itself unless said. A step's window opens a window of its own, at
   * the click (before the service's address is known), and is handed the address once it is. */
  signIn?: (name: string) => { go: (url: string) => void; cancel: () => void };
}) {
  const [name, setName] = useState(props.editing.name);
  const [personal, setPersonal] = useState(false); // credential sharing
  const [kind, setKind] = useState<string | null>(props.editing.kind);
  const [provider, setProvider] = useState<Provider | null>(null);
  const [fields, setFields] = useState<Record<string, string>>({});
  const [error, setError] = useState("");
  const spec = props.kinds.find((k) => k.kind === kind);
  const look = kind ? kindLook(kind, spec?.label, spec?.app, spec?.service) : null;
  const ai = kind === "ai" && props.editing.fresh;
  // A connection there is, to an app with more than one way in (Gmail's, and Gmail's that sorts mail too): its access
  // is which of them it signs in by, changed by signing in again. Moving to another, it keeps the client it has.
  const ways = !props.editing.fresh && spec?.connect && spec.app ? props.kinds.filter((k) => k.connect && k.app === spec.app) : [];
  const moving = !props.editing.fresh && kind !== props.editing.kind;
  const submit = async (event: FormEvent) => {
    event.preventDefault();
    if (!kind) return;
    setError("");
    // Signed in at the vendor: off to its page, and back here once it is done.
    if (spec?.connect) {
      const way = props.signIn?.(name || kind) ?? { go: goThere, cancel: () => undefined };
      try {
        // What the sign-in asks first - the client of your app at the service, a service of one's own's address -
        // goes with it, kept as the credential before the service is asked.
        const given = moving ? {} : Object.fromEntries(Object.entries(fields).filter(([, v]) => v !== ""));
        way.go(await api.oauthStart(kind, name || kind, given, !props.editing.fresh));
        // In a window of its own: this one closes, and the step's window waits for the sign-in.
        if (props.signIn) props.onDone(name || kind);
      } catch (e) {
        way.cancel();
        setError(e instanceof Error ? e.message : "cannot connect it");
      }
      return;
    }
    const signs = kind === "oauth2" && fields.grant === "authorization_code";
    const way = signs ? (props.signIn?.(name) ?? { go: goThere, cancel: () => undefined }) : null;
    try {
      if (props.editing.fresh) await api.addCredential(name, kind, fields, personal);
      else await api.changeCredential(name, Object.fromEntries(Object.entries(fields).filter(([, v]) => v !== "")));
      // A person signs in for its token: off to the service, now it is kept.
      if (way) {
        way.go(await api.oauthStart("oauth2", name));
        if (props.signIn) props.onDone(name);
        return;
      }
      props.onDone(name);
    } catch (e) {
      way?.cancel();
      setError(e instanceof Error ? e.message : "cannot keep it");
    }
  };
  const pick = (p: Provider) => {
    setProvider(p);
    setFields(filledBy(p));
    if (!name) setName(p.id === "other" ? "model" : p.id);
  };
  const title = props.editing.fresh
    ? provider
      ? `A new ${provider.name} credential`
      : look
        ? `A new ${look.name} credential`
        : "A new credential"
    : spec?.connect
      ? `Update ${props.editing.name}`
      : `Change ${props.editing.name}`;
  const visible = (spec?.fields ?? []).filter((f) => f.name !== "provider" && !(KEPT_FIELDS[kind ?? ""] ?? []).includes(f.name));
  const advanced = ["base_url", "api", "key_header", "headers", "no_thinking"];
  const field = (f: { name: string; optional: boolean; secret: boolean }) => (
    <Field
      key={f.name}
      kind={kind!}
      spec={f}
      fresh={props.editing.fresh}
      required={props.editing.fresh && (!f.optional || (ai && f.name === "api_key" && !provider?.keyless))}
      value={fields[f.name] ?? ""}
      onChange={(v) => setFields({ ...fields, [f.name]: v })}
    />
  );
  return (
    <Popup label={title} title={<h3>{title}</h3>} onClose={props.onCancel}>
      {!kind ? (
        <Tiles
          question="What is it for?"
          items={props.kinds.map((k) => {
            const l = kindLook(k.kind, k.label, k.app, k.service);
            return { id: k.kind, name: l.name, blurb: l.blurb, family: l.family, icon: <Icon kind={l.icon} /> };
          })}
          onPick={setKind}
        />
      ) : ai && !provider ? (
        <Tiles
          question="Which service runs the model?"
          items={PROVIDERS.map((p) => ({
            id: p.id,
            name: p.name,
            blurb: p.id === "other" ? "Its address, and how it takes its key" : p.keyless ? "No key needed" : p.edit ? "Its key, and your own address" : "Just its key",
            family: "ai" as const,
            icon: p.brand ? <BrandIcon slug={p.brand} /> : <Icon kind="ai" />,
          }))}
          onPick={(id) => pick(PROVIDERS.find((p) => p.id === id)!)}
          back={() => setKind(null)}
        />
      ) : (
        <form className="credential-form" onSubmit={submit} autoComplete="off">
          {props.editing.fresh && (
            <div className="form-grid">
              <label className="wide">
                <span className="field-label">
                  Name <span className="hint">what steps call it</span>
                </span>
                <input
                  className="code"
                  name="credential-name"
                  autoComplete="off"
                  spellCheck={false}
                  placeholder="model"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  required
                />
              </label>
              {!spec?.connect && (
                <label className="switch-line wide" title="A personal credential is used only by workflows you saved, and those of the people you share it with. Only you change it.">
                  <input type="checkbox" checked={personal} onChange={(e) => setPersonal(e.target.checked)} />
                  Personal: only you use it in a workflow, and the people you share it with
                </label>
              )}
              <p className="chosen wide">
                <span className={`kind-chip family-${look!.family}`}>
                  <span className="icon">{provider?.brand ? <BrandIcon slug={provider.brand} /> : <Icon kind={look!.icon} />}</span>
                  {provider?.name ?? look!.name}
                </span>
                <button type="button" className="link" onClick={() => (ai ? setProvider(null) : setKind(null))}>
                  {ai ? "another service" : "another kind"}
                </button>
              </p>
            </div>
          )}
          {ai ? (
            <>
              <div className="form-grid">{visible.filter((f) => !advanced.includes(f.name) && !(f.name === "api_key" && provider?.keyless)).map(field)}</div>
              <details className="advanced" open={provider?.id === "other" || !!provider?.edit}>
                <summary>Address and API {provider?.edit ? <span className="hint">{provider.edit}</span> : provider?.id !== "other" && <span className="hint">filled in for {provider?.name}</span>}</summary>
                <div className="form-grid">{visible.filter((f) => advanced.includes(f.name)).map(field)}</div>
              </details>
            </>
          ) : spec?.connect ? (
            <>
              {ways.length > 1 && (
                <fieldset className="access-ways">
                  <legend className="field-label">Access</legend>
                  {ways.map((w) => (
                    <label key={w.kind} className="access-way">
                      <input type="radio" name="access" checked={kind === w.kind} onChange={() => setKind(w.kind)} />
                      {w.label.replace(`${spec.service}: `, "")}
                      {w.kind === props.editing.kind && <span className="hint">now</span>}
                    </label>
                  ))}
                </fieldset>
              )}
              {/* The person's own app at the vendor, which lists this address first. */}
              <p className="hint">
                {moving
                  ? `It signs in again with the client it has, and asks ${spec.service ?? "the service"} for this access.`
                  : `Enter the Client ID and Client secret of your app at ${spec.service ?? "the service"}, then sign in there.`}
              </p>
              {props.comeBack.address ? (
                <p className="hint come-back">
                  First, in your app at {spec.service ?? "the service"}, add this as an authorised redirect address: <code>{props.comeBack.address}</code>
                  <Copy text={props.comeBack.address} label="Copy the redirect address" />
                </p>
              ) : (
                props.comeBack.needs && <p className="error">{props.comeBack.needs}</p>
              )}
              {visible.length > 0 && !moving && <div className="form-grid">{visible.map(field)}</div>}
              <p className="hint">OpenDuct keeps what {spec.service ?? "the service"} gives back, sealed with the client, and renews it as it runs out.</p>
            </>
          ) : (
            <div className="form-grid">{visible.map(field)}</div>
          )}
          {error && <p className="error">{error}</p>}
          <div className="form-actions">
            <button type="button" className="quiet" onClick={props.onCancel}>
              <Sym name="close" />
              Cancel
            </button>
            {spec?.connect ? (
              <button disabled={!props.comeBack.address}>{props.editing.fresh ? "Connect" : "Connect again"}</button>
            ) : (
              <button>
                <Sym name="check" />
                Keep it
              </button>
            )}
          </div>
        </form>
      )}
    </Popup>
  );
}

type Tile = { id: string; name: string; blurb: string; family: string; icon: ReactNode };

// A long list of kinds (every app's credential is one) has a search above it: each word typed must be in a tile's
// name, its words or its id, and Enter picks the first tile left.
const SEARCHED_FROM = 12;

export function tilesFound(items: Tile[], query: string): Tile[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return items;
  return items.filter((t) => {
    const text = `${t.name} ${t.blurb} ${t.id}`.toLowerCase();
    return words.every((w) => text.includes(w));
  });
}

export function Tiles(props: { question: string; items: Tile[]; onPick: (id: string) => void; back?: () => void }) {
  const [query, setQuery] = useState("");
  const searched = props.items.length > SEARCHED_FROM;
  const shown = searched ? tilesFound(props.items, query) : props.items;
  return (
    <div className="kind-tiles">
      <p className="hint">
        {props.question}
        {props.back && (
          <>
            {" "}
            <button type="button" className="link" onClick={props.back}>
              another kind
            </button>
          </>
        )}
      </p>
      {searched && (
        <input
          className="search"
          type="search"
          placeholder="Search: Gmail, Postgres, an API key..."
          aria-label="Search the kinds of credential"
          autoFocus
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter" && shown[0]) {
              e.preventDefault();
              props.onPick(shown[0].id);
            }
          }}
        />
      )}
      {shown.length === 0 && <p className="hint">Nothing matches "{query.trim()}".</p>}
      <div className="choices">
        {shown.map((t) => (
          <button key={t.id} type="button" className={`choice family-${t.family}`} onClick={() => props.onPick(t.id)}>
            <span className="icon">{t.icon}</span>
            <span className="words">
              <strong>{t.name}</strong>
              <span>{t.blurb}</span>
            </span>
          </button>
        ))}
      </div>
    </div>
  );
}

function Field(props: {
  kind: string;
  spec: { name: string; optional: boolean; secret: boolean };
  fresh: boolean;
  required: boolean;
  value: string;
  onChange: (v: string) => void;
}) {
  const f = props.spec;
  const l = fieldLook(props.kind, f.name);
  // outside stores of secrets: a secret may be kept in one and read from it when it is used.
  const fromStore = f.secret && !kindLook(props.kind).blurb.includes("store of secrets") && props.kind !== "onepassword_connect";
  return (
    <label className={l.wide || l.multiline ? "wide" : ""}>
      <span className="field-label">
        {l.label}
        {f.optional && !props.required && <span className="tag">optional</span>}
        {!props.fresh && <span className="hint">empty keeps it</span>}
        {l.hint && props.fresh && <span className="hint">{l.hint}</span>}
      </span>
      {l.options ? (
        <select aria-label={l.label} value={props.value} onChange={(e) => props.onChange(e.target.value)} required={props.required}>
          <option value="">{f.optional ? `as it comes (${l.options[0]})` : "choose"}</option>
          {l.options.map((o) => (
            <option key={o} value={o}>
              {o}
            </option>
          ))}
        </select>
      ) : l.multiline ? (
        <Grow aria-label={l.label} className="code" max={300} placeholder={l.placeholder} value={props.value} onChange={props.onChange} />
      ) : (
        <input
          aria-label={l.label}
          className="code"
          type={f.secret ? "password" : "text"}
          name={`${props.kind}-${f.name}`}
          autoComplete={f.secret ? "new-password" : "off"}
          spellCheck={false}
          placeholder={l.placeholder ?? (fromStore ? "the value, or secret://<store>/<path>#<key>" : undefined)}
          title={fromStore ? STORE_HINT : undefined}
          value={props.value}
          onChange={(e) => props.onChange(e.target.value)}
          required={props.required}
        />
      )}
    </label>
  );
}
