// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workspace's credentials: added, changed and removed - their values never shown, a secret field never read back.
// Adding one opens a window (CredentialWindow): its kind, picked from tiles, then that kind's fields by their plain
// names.

import { Sym } from "./Sym";
import { useEffect, useState } from "react";
import { api, type CredentialKind, type CredentialSummary } from "./api";
import { kindLook, fieldLook } from "./credentialLook";
import { Icon } from "./flow/Icon";
import { CredentialTags } from "./Organise"; // folders and tags
import { UsedBy, usesApi, type Dependencies } from "./Uses"; // what uses what
import { CredentialWindow, type Editing } from "./CredentialWindow";
import { CredentialRename } from "./CredentialRename";
import { saidBack } from "./signInWindow";
import { usePages } from "./Pager";
import { ProductionMark } from "./TestingSafely"; // testing safely: production accounts
import { ShareWindow, SharedWith } from "./CredentialSharing"; // credential sharing

export { tilesFound } from "./CredentialWindow";

/** How old a credential's key is, as its row says it: the day a person last changed it - never a made-up age. */
export function keyAge(c: CredentialSummary): string {
  const day = (seconds: number) => new Date(seconds * 1000).toISOString().slice(0, 10);
  const since = c.changed ?? c.created;
  if (since) return `changed ${day(since)}`;
  return c.first_seen ? `age not known, first seen ${day(c.first_seen)}` : "age not known";
}

export function Credentials(props: { canEdit: boolean; hash?: string; workspace?: string }) {
  const [list, setList] = useState<CredentialSummary[] | null>(null);
  const [sharing, setSharing] = useState<CredentialSummary | null>(null);
  const [kinds, setKinds] = useState<CredentialKind[]>([]);
  // The address a person's app at a vendor lists, to send them back here after signing in (or why there is none).
  const [comeBack, setComeBack] = useState<{ address?: string | null; needs?: string | null }>({});
  const [editing, setEditing] = useState<Editing | null>(null);
  const [renaming, setRenaming] = useState(""); // the credential being renamed
  const [said, setSaid] = useState(""); // what a rename did
  const [trouble, setTrouble] = useState("");
  const [tag, setTag] = useState(""); // folders and tags: the tag the list is narrowed to
  const [uses, setUses] = useState<Dependencies | null>(null); // what uses what
  // Back from signing in at a service: how it went.
  const [arrived] = useState(() => {
    const q = new URLSearchParams(location.search);
    const back = q.get("connected") ? { ok: true, text: `Connected: ${q.get("connected")}` } : q.get("oauth_error") ? { ok: false, text: q.get("oauth_error") ?? "" } : null;
    // Back in a sign-in window a step's window opened: that window is told, and this one closes.
    saidBack(back, q.get("connected"));
    return back;
  });
  const load = () => {
    api.credentials().then(setList).catch((e: Error) => setTrouble(e.message));
    usesApi.all().then(setUses).catch(() => setUses(null));
  };
  useEffect(() => {
    load();
    api
      .credentialKinds()
      .then((r) => {
        setKinds(r.kinds);
        setComeBack({ address: r.callback, needs: r.callback_needs });
      })
      .catch(() => undefined);
  }, []);
  // Arrived to connect an app (#add), or to add a credential a step names (#add=<name>): its window opens at once.
  useEffect(() => {
    if (!props.canEdit || !props.hash?.startsWith("#add")) return;
    const name = decodeURIComponent(props.hash.slice("#add=".length) || "");
    setEditing({ name: props.hash.startsWith("#add=") ? name : "", kind: null, fresh: true });
    history.replaceState(null, "", location.pathname);
  }, [props.hash, props.canEdit]);
  const remove = async (name: string) => {
    await api.removeCredential(name).catch((e: Error) => setTrouble(e.message));
    load();
  };
  // An OAuth 2.0 credential of one's own: off to the service to sign in, and back here once it is done.
  const signIn = (name: string) =>
    api
      .oauthStart("oauth2", name)
      .then((url) => (location.href = url))
      .catch((e: Error) => setTrouble(e.message));
  const { rows: listed, pager } = usePages((list ?? []).filter((c) => !tag || (c.tags ?? []).includes(tag)), tag);
  return (
    <main className="page list-page">
      <div className="page-head">
        <div>
          <h1 className="visually-hidden">Credentials</h1>
          <p className="hint">Keys and tokens your workflows use. A step names one; its secret is added to the request and kept nowhere else.</p>
        </div>
        <div className="head-tools">
          {props.canEdit && (
            <button onClick={() => setEditing({ name: "", kind: null, fresh: true })}>
              <Sym name="plus" />
              Add a credential
            </button>
          )}
          {pager}
        </div>
      </div>
      {trouble && <p className="error banner">{trouble}</p>}
      {said && <p className="ok banner">{said}</p>}
      {arrived && <p className={arrived.ok ? "ok banner" : "error banner"}>{arrived.text}</p>}
      {list && list.length === 0 && (
        <div className="empty">
          No credentials yet. {props.canEdit && "Add one for each service your workflows call: a model, a database, a chat."}
        </div>
      )}
      {list && list.some((c) => c.tags?.length) && (
        <div className="filters tag-filter" role="group" aria-label="Tags">
          {Array.from(new Set(list.flatMap((c) => c.tags ?? []))).sort().map((t) => (
            <button key={t} className={t === tag ? "filter here" : "filter"} aria-pressed={t === tag} onClick={() => setTag(t === tag ? "" : t)}>
              {t}
            </button>
          ))}
        </div>
      )}
      {list && list.length > 0 && (
        <table className="list">
          <thead>
            <tr>
              <th>Name</th>
              <th>Kind</th>
              <th>Holds</th>
              <th>Key</th>
              <th>Tags</th>
              <th>Used by</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {listed.map((c) => {
              const spec = kinds.find((k) => k.kind === c.kind);
              const look = kindLook(c.kind, spec?.label, spec?.app, spec?.service);
              return (
                <tr key={c.name}>
                  <td>
                    <code>{c.name}</code> <ProductionMark credential={c} canEdit={props.canEdit} onChanged={load} setTrouble={setTrouble} /> <SharedWith credential={c} />
                  </td>
                  <td>
                    <span className={`kind-chip family-${look.family}`}>
                      <span className="icon">
                        <Icon kind={look.icon} />
                      </span>
                      {look.name}
                    </span>
                  </td>
                  <td className="hint">{c.fields.map((f) => fieldLook(c.kind, f).label).join(", ")}</td>
                  <td className="hint">{keyAge(c)}</td>
                  <td>
                    <CredentialTags name={c.name} tags={c.tags} canEdit={props.canEdit} onChanged={load} setTrouble={setTrouble} />
                  </td>
                  <td>
                    <UsedBy all={uses} kind="credential" name={c.name} />
                  </td>
                  <td className="actions">
                    {props.canEdit && !c.shared_from && (!c.personal || c.mine) && (
                      <>
                        {c.kind === "oauth2" && (
                          <button className="quiet" title="For a credential whose token comes from a person's sign-in" onClick={() => signIn(c.name)}>
                            Sign in
                          </button>
                        )}
                        <button className="quiet" onClick={() => setSharing(c)}>
                          <Sym name="person" />
                          Share
                        </button>
                        <button className="quiet" onClick={() => setEditing({ name: c.name, kind: c.kind, fresh: false })}>
                          <Sym name="pencil" />
                          Change
                        </button>
                        <button className="quiet" onClick={() => setRenaming(c.name)}>
                          <Sym name="rename" />
                          Rename
                        </button>
                        <button className="quiet danger-quiet" onClick={() => remove(c.name)}>
                          <Sym name="trash" />
                          Remove
                        </button>
                      </>
                    )}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
      {renaming && (
        <CredentialRename
          name={renaming}
          usedBy={uses?.credential?.[renaming] ?? []}
          onDone={(text) => {
            setRenaming("");
            setSaid(text);
            load();
          }}
          onClose={() => setRenaming("")}
        />
      )}
      {sharing && (
        <ShareWindow
          credential={sharing}
          workspace={props.workspace ?? ""}
          onDone={() => {
            setSharing(null);
            load();
          }}
          onCancel={() => setSharing(null)}
        />
      )}
      {editing && (
        <CredentialWindow
          kinds={kinds}
          comeBack={comeBack}
          editing={editing}
          onDone={() => {
            setEditing(null);
            load();
          }}
          onCancel={() => setEditing(null)}
        />
      )}
    </main>
  );
}

