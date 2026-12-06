// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Commands on the page: the command and ssh steps are offered, a form writes each argument as one item of a list
// (never a line), a script takes the place of the program, and the canvas says what each runs.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { StepCard, fresh, KINDS, TAKES } from "./Steps";
import { summaryOf } from "./flow/look";
import { kindLook } from "./credentialLook";

afterEach(cleanup);

vi.stubGlobal(
  "fetch",
  vi.fn(async (url: string) => {
    const body = String(url).includes("/api/commands")
      ? { enabled: true, programs: ["df", "echo"], shells: ["sh"], ssh_trust_first_use: false, tools_unapproved: false }
      : String(url).includes("/api/storage/roots")
        ? { roots: ["invoices"] }
        : { credentials: [] };
    return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
  }),
);

function Card(props: { start: Record<string, unknown>; seen: (s: Record<string, unknown>) => void }) {
  const [step, setStep] = useState(props.start);
  return (
    <StepCard
      step={step}
      taken={new Set()}
      onChange={(s) => {
        setStep(s);
        props.seen(s);
      }}
      onRemove={() => {}}
      onUp={() => {}}
      onDown={() => {}}
    />
  );
}

describe("commands", () => {
  it("offers both steps, the ssh credential, and says what each runs", () => {
    expect(KINDS.some((k) => k.kind === "command")).toBe(true);
    expect(KINDS.some((k) => k.kind === "ssh")).toBe(true);
    expect(TAKES.ssh).toEqual(["ssh", "sftp"]);
    expect(kindLook("ssh").name).toBe("SSH server");
    expect(fresh("command", new Set())).toEqual({ name: "command_1", command: { program: "", args: [] } });
    expect(fresh("ssh", new Set())).toEqual({ name: "ssh_1", ssh: { credential: "", command: "", args: [] } });
    expect(summaryOf("command", { command: { program: "df", args: ["-k", "{{ value.path }}"] } })).toBe("df -k {{ value.path }}");
    expect(summaryOf("command", { command: { script: "echo hi", shell: "bash" } })).toBe("bash script");
    expect(summaryOf("ssh", { ssh: { credential: "web-1", command: "systemctl", args: ["restart", "nginx"] } })).toBe("systemctl restart nginx on web-1");
  });

  it("writes each line of the arguments as one item, and a script in place of the program", async () => {
    let last: Record<string, unknown> = {};
    render(<Card start={{ name: "c", command: { program: "echo", args: [] } }} seen={(s) => (last = s)} />);
    await screen.findByText("df");
    fireEvent.change(screen.getByLabelText(/^Arguments/), { target: { value: "-k\n; rm -rf /\na b" } });
    expect((last.command as Record<string, unknown>).args).toEqual(["-k", "; rm -rf /", "a b"]);
    fireEvent.change(screen.getByDisplayValue("echo"), { target: { value: "df" } });
    expect((last.command as Record<string, unknown>).program).toBe("df");
    fireEvent.change(screen.getByDisplayValue("a program"), { target: { value: "script" } });
    const command = last.command as Record<string, unknown>;
    expect(command.program).toBeUndefined();
    expect(command.script).toBe("");
    expect(command.args).toEqual(["-k", "; rm -rf /", "a b"]);
  });
});
