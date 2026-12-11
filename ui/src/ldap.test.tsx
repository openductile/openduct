// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The LDAP step in the builder: each action writes only its own settings, a search's attributes are a list of names,
// an add's and a change's are values written as JSON.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { StepCard, fresh } from "./Steps";
import { summaryOf } from "./flow/look";
import { fieldLook, kindLook } from "./credentialLook";

function card(step: Step) {
  const changed: Step[] = [];
  const noop = () => undefined;
  render(<StepCard step={step} taken={new Set()} onChange={(s) => changed.push(s)} onRemove={noop} onUp={noop} onDown={noop} />);
  return changed;
}

const body = (s: Step | undefined) => (s?.ldap ?? {}) as Record<string, unknown>;

afterEach(cleanup);

describe("the LDAP step", () => {
  it("starts as a search for someone by their email, retried as a step that reaches a server", () => {
    expect(fresh("ldap", new Set())).toEqual({
      name: "ldap_1",
      ldap: { credential: "", action: "search", base: "ou=people,dc=example,dc=com", filter: "(mail={{ value.email }})" },
      retry: { attempts: 3, wait: "5s" },
    });
    expect(summaryOf("ldap", { name: "q", ldap: { action: "delete", dn: "uid=bo,dc=example,dc=com" } })).toBe("delete uid=bo,dc=example,dc=com");
    expect(summaryOf("ldap", { name: "q", ldap: { action: "search", filter: "(uid=ann)" } })).toBe("search (uid=ann)");
  });

  it("writes a search's attributes as a list of names, and a scope only when it is not the whole tree", () => {
    const changed = card({ name: "q", ldap: { credential: "d", action: "search", base: "dc=example,dc=com" } });
    fireEvent.change(screen.getByLabelText(/Attributes given/), { target: { value: "cn, mail,  memberOf" } });
    expect(body(changed.at(-1)).attributes).toEqual(["cn", "mail", "memberOf"]);
    fireEvent.change(screen.getByLabelText("Where"), { target: { value: "one" } });
    expect(body(changed.at(-1)).scope).toBe("one");
    fireEvent.change(screen.getByLabelText("Where"), { target: { value: "sub" } });
    expect(body(changed.at(-1)).scope).toBeUndefined();
  });

  it("keeps only the settings the action takes, and never carries a search's names into an add", () => {
    const changed = card({ name: "q", ldap: { credential: "d", action: "search", base: "dc=x", attributes: ["cn"], limit: 5 } });
    fireEvent.change(screen.getByLabelText("What it does"), { target: { value: "add" } });
    const added = body(changed.at(-1));
    expect(Object.keys(added).sort()).toEqual(["action", "attributes", "credential", "dn"]);
    expect(added.attributes).toEqual({ objectClass: ["inetOrgPerson"], uid: "{{ value.uid }}", cn: "{{ value.name }}", sn: "{{ value.surname }}" });
    cleanup();
    const again = card({ name: "q", ldap: { credential: "d", action: "delete", dn: "uid=a,dc=x" } });
    fireEvent.change(screen.getByLabelText("What it does"), { target: { value: "change" } });
    expect(body(again.at(-1))).toEqual({ credential: "d", action: "change", dn: "uid=a,dc=x", replace: { title: "{{ value.title }}" } });
  });

  it("writes a change's values once they are JSON", () => {
    const changed = card({ name: "q", ldap: { credential: "d", action: "change", dn: "uid=a,dc=x" } });
    fireEvent.change(screen.getByLabelText(/Remove values/), { target: { value: '{"telephoneNumber": []}' } });
    expect(body(changed.at(-1)).remove).toEqual({ telephoneNumber: [] });
  });

  it("has a credential form of its own", () => {
    expect(kindLook("ldap").name).toBe("LDAP directory");
    expect(fieldLook("ldap", "security").options).toEqual(["starttls", "tls", "none"]);
    expect(fieldLook("ldap", "bind_dn").label).toMatch(/bind DN/);
  });
});
