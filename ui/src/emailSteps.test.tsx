// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// E-mail sent once and kept off suppressed addresses, on the page: the email step's form says which provider it goes
// through and asks for that provider's credential, a once key and what a suppressed address does; the suppression
// step writes one of event, add, remove or check, as the engine reads it; and the canvas says each in a line.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { StepCard, fresh, KINDS } from "./Steps";
import { PROVIDERS, emailCredentialKind } from "./StepsEmail";
import { EmailSettings } from "./EmailSettings";
import { summaryOf } from "./flow/look";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

/** A step card that keeps what it is changed to, and says it. */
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

describe("e-mail sent once, suppressed addresses left out", () => {
  it("sends through a provider on its own credential, once for a key", () => {
    let last: Record<string, unknown> = {};
    render(<Card start={fresh("email", new Set())} seen={(s) => (last = s)} />);
    fireEvent.change(screen.getByDisplayValue("Your own mail server (SMTP)"), { target: { value: "postmark" } });
    expect((last.email as Record<string, unknown>).via).toBe("postmark");
    expect(screen.getByText(/a template by its alias or number/)).toBeTruthy();
    expect(screen.getByText("Message stream")).toBeTruthy();
    fireEvent.change(screen.getByPlaceholderText("verify:{{ value.user_id }}"), { target: { value: "verify:{{ value.id }}" } });
    expect((last.email as Record<string, unknown>).once).toBe("verify:{{ value.id }}");
    fireEvent.change(screen.getByDisplayValue("Is left out"), { target: { value: "fail" } });
    expect((last.email as Record<string, unknown>).on_suppressed).toBe("fail");
    expect(summaryOf("email", last)).toBe("to {{ value.email }} via postmark, once");
  });

  it("asks a provider's credential of its app, and a mail server's otherwise", () => {
    expect(emailCredentialKind("ses")).toBe("amazon_ses");
    expect(emailCredentialKind(undefined)).toBe("email");
    expect(PROVIDERS.map((p) => p.via)).toEqual(["postmark", "resend", "ses", "sendgrid", "mailgun", "brevo", "mailjet"]);
  });

  it("keeps the suppression list from delivery events, or by hand", () => {
    expect(KINDS.some((k) => k.kind === "suppression")).toBe(true);
    const made = fresh("suppression", new Set());
    expect(made).toMatchObject({ name: "suppression_1", suppression: { event: "{{ value }}" } });
    expect(summaryOf("suppression", made)).toBe("kept up with delivery events");
    let last: Record<string, unknown> = {};
    render(<Card start={made} seen={(s) => (last = s)} />);
    fireEvent.change(screen.getByDisplayValue("Keep up with a delivery event"), { target: { value: "add" } });
    expect(last.suppression).toEqual({ add: "" });
    fireEvent.change(screen.getByDisplayValue("Added by hand"), { target: { value: "complaint" } });
    expect(last.suppression).toEqual({ add: "", reason: "complaint" });
    expect(summaryOf("suppression", { suppression: { remove: "bo@example.com" } })).toBe("take off bo@example.com");
  });
});

describe("the suppression list and the sending domain, on the settings page", () => {
  it("lists addresses as kept, takes one off, and says a domain's checks in plain words", async () => {
    const asked: string[] = [];
    vi.stubGlobal(
      "fetch",
      vi.fn(async (url: string, init?: RequestInit) => {
        asked.push(`${init?.method ?? "GET"} ${url}`);
        const body = url.startsWith("/api/suppressions/")
          ? { removed: true }
          : url.startsWith("/api/email/domain")
            ? { domain: "mail.example.com", ok: false, checks: [{ name: "SPF", ok: false, said: "No SPF record: add one.", records: [] }] }
            : {
                listed: [
                  { digest: "a1b2c3d4e5f6a7b8", address: "bo@example.com", reason: "hard_bounce", source: "postmark", at: "2026-12-14T10:00:00Z" },
                  { digest: "ffeeddccbbaa9988", address: null, reason: "complaint", source: "resend", at: "2026-12-13T10:00:00Z" },
                ],
                total: 2,
                soft_bounces_counted: 1,
                addresses_kept: true,
                change: true,
              };
        return new Response(JSON.stringify(body), { status: 200, headers: { "content-type": "application/json" } });
      }),
    );
    render(<EmailSettings workspace="w1" />);
    expect(await screen.findByText("bo@example.com")).toBeTruthy();
    expect(screen.getByRole("cell", { name: "It bounced" })).toBeTruthy();
    expect(screen.getByText("ffeeddccbbaa…")).toBeTruthy();
    expect(screen.getByText("1 more bounced for a moment, and are counted.")).toBeTruthy();
    fireEvent.click(screen.getAllByText("Take off")[0]!);
    await waitFor(() => expect(asked).toContain("DELETE /api/suppressions/a1b2c3d4e5f6a7b8"));
    fireEvent.change(screen.getByLabelText("Domain"), { target: { value: "mail.example.com" } });
    fireEvent.click(screen.getByText("Check"));
    expect(await screen.findByText(/No SPF record: add one./)).toBeTruthy();
    expect(asked).toContain("GET /api/email/domain?name=mail.example.com");
  });
});
