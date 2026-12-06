// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A cURL command read into an HTTP step: as an API's documentation and a browser's "Copy as cURL" write them, what is
// left out (a password, a token, a file of the computer that ran it), and what cannot be read.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { fromCurl, words } from "./curl";
import { HttpFromCurl } from "./StepsHttp";

afterEach(cleanup);

const read = (command: string) => {
  const got = fromCurl(command);
  if ("error" in got) throw new Error(got.error);
  return got;
};

describe("a cURL command", () => {
  it("reads quotes, backslashes and lines as a shell does", () => {
    expect(words(`curl -H 'a: b c' "x \\"y\\"" $'line\\none' plain\\ word \\\n -s`)).toEqual(["curl", "-H", "a: b c", 'x "y"', "line\none", "plain word", "-s"]);
    expect(words("curl 'open")).toBe("a quote (') is not closed");
    expect(words('curl "open')).toBe('a quote (") is not closed');
  });

  it("becomes the step's method, address, query, headers and JSON body", () => {
    const got = read(`curl -X POST 'https://api.example.com/v1/orders?shop=7&lang=en' \\
      -H 'Content-Type: application/json' -H 'X-Request-Id: r-1' \\
      -d '{"id": "A-100", "lines": [1, 2]}'`);
    expect(got.fields).toEqual({
      method: "POST",
      url: "https://api.example.com/v1/orders",
      query: { shop: "7", lang: "en" },
      headers: { "X-Request-Id": "r-1" },
      json: { id: "A-100", lines: [1, 2] },
    });
    expect(got.notes).toEqual([]);
    // --json, -XPUT together, --data=..., a bare address.
    expect(read(`curl -sSL -XPUT api.example.com/items/3 --json '{"qty":2}'`).fields).toEqual({ method: "PUT", url: "https://api.example.com/items/3", json: { qty: 2 } });
  });

  it("reads a form, a text body, a query sent with -G, and a form with files", () => {
    expect(read("curl https://api.example.com/token -d grant_type=client_credentials -d 'scope=read write'").fields).toEqual({
      method: "POST",
      url: "https://api.example.com/token",
      form: { grant_type: "client_credentials", scope: "read write" },
    });
    expect(read("curl https://api.example.com/q --data-urlencode 'q=a&b c'").fields).toMatchObject({ form: { q: "a&b c" } });
    expect(read("curl https://api.example.com/x -H 'Content-Type: text/csv' --data-binary $'id,qty\\nA-1,3'").fields).toEqual({
      method: "POST",
      url: "https://api.example.com/x",
      headers: { "Content-Type": "text/csv" },
      body: "id,qty\nA-1,3",
    });
    expect(read("curl -G https://api.example.com/search -d q=mugs -d limit=5").fields).toEqual({
      method: "GET",
      url: "https://api.example.com/search",
      query: { q: "mugs", limit: "5" },
    });
    const files = read("curl https://api.example.com/upload -F note=Q3 -F 'file=@/home/ann/report.pdf;type=application/pdf'");
    expect(files.fields).toEqual({ method: "POST", url: "https://api.example.com/upload", multipart: { note: "Q3", file: { file: "" } } });
    expect(files.notes[0]).toContain("report.pdf");
    expect(read("curl -I https://api.example.com/health").fields.method).toBe("HEAD");
  });

  it("leaves a sign-in out, for a credential, and says what else it left out", () => {
    const got = read(
      "curl https://api.example.com/me -u ann:made-up-pass -H 'Authorization: Bearer made-up-token' -k --max-time 20 -x http://ann:pw@proxy.example.com:3128 --trace-ascii x",
    );
    expect(got.fields).toEqual({
      method: "GET",
      url: "https://api.example.com/me",
      certificate: "unchecked",
      timeout: "20s",
      proxy: "http://proxy.example.com:3128",
    });
    expect(JSON.stringify(got.fields)).not.toMatch(/made-up|pw@/);
    expect(got.notes.join("\n")).toMatch(/user name and password are left out/);
    expect(got.notes.join("\n")).toMatch(/bearer token/);
    expect(got.notes.join("\n")).toMatch(/unchecked/);
    expect(got.notes.join("\n")).toMatch(/--trace-ascii is left out/);
  });

  it("says what it cannot read", () => {
    expect(fromCurl("wget https://example.com")).toEqual({ error: "a cURL command starts with curl" });
    expect(fromCurl("curl -s")).toEqual({ error: "the command names no address" });
    expect(fromCurl("curl https://example.com -H")).toEqual({ error: "-H: its value is missing" });
    expect(fromCurl(`curl ${"x".repeat(100_001)}`)).toEqual({ error: "too long to read: at most 100,000 characters" });
  });

  it("is pasted into the step, its other settings kept", () => {
    let fields: Record<string, unknown> = { method: "GET", url: "https://old.example.com", credential: "shop", pages: { next: "{{ page.links.next }}" } };
    render(<HttpFromCurl fields={fields} setBody={(v) => (fields = v as Record<string, unknown>)} />);
    fireEvent.change(screen.getByLabelText(/cURL command/), { target: { value: "curl https://api.example.com/items -H 'Authorization: Bearer t'" } });
    fireEvent.click(screen.getByText("Use it"));
    expect(fields).toEqual({ credential: "shop", pages: { next: "{{ page.links.next }}" }, method: "GET", url: "https://api.example.com/items" });
    expect(screen.getByText(/keep its token as a credential/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText(/cURL command/), { target: { value: "http https://api.example.com" } });
    fireEvent.click(screen.getByText("Use it"));
    expect(screen.getByRole("alert").textContent).toBe("a cURL command starts with curl");
  });
});
