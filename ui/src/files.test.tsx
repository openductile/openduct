// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Files between steps on the page: the steps' forms write what the engine reads, a run's files are found in its
// record and downloaded with the workspace they are of, and a test run's are said to be held for it alone.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { setWorkspace } from "./api";
import { StepCard, fresh, KINDS } from "./Steps";
import { FilesIn, SharedLink, filesIn, size } from "./StepsFiles";
import { summaryOf } from "./flow/look";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const sha = "a".repeat(64);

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

describe("files between steps", () => {
  it("offers the file steps and makes each one the engine reads", () => {
    for (const kind of ["extract_file", "convert", "file_details", "read_einvoice"]) {
      expect(KINDS.some((k) => k.kind === kind)).toBe(true);
    }
    expect(fresh("extract_file", new Set())).toEqual({ name: "extract_file_1", extract_file: { file: "{{ value.upload }}" } });
    expect(fresh("convert", new Set(["convert_1"]))).toEqual({
      name: "convert_2",
      convert: { format: "csv", rows: "{{ value.items }}", name: "items.csv" },
    });
    expect(summaryOf("extract_file", { extract_file: { file: "steps.get.body", format: "pdf" } })).toBe("pdf from steps.get.body");
    expect(summaryOf("convert", { convert: { format: "xlsx", name: "orders.xlsx" } })).toBe("xlsx file orders.xlsx");
  });

  it("a convert step's format decides what it is made of", () => {
    let last: Record<string, unknown> = {};
    render(<Card start={fresh("convert", new Set())} seen={(s) => (last = s)} />);
    fireEvent.change(screen.getByDisplayValue("csv"), { target: { value: "text" } });
    expect(last.convert).toEqual({ format: "text", text: "{{ value.items }}", name: "items.csv" });
    fireEvent.change(screen.getByDisplayValue("text"), { target: { value: "xlsx" } });
    expect(last.convert).toEqual({ format: "xlsx", rows: "{{ value.items }}", name: "items.csv" });
    fireEvent.change(screen.getByDisplayValue("xlsx"), { target: { value: "rtf" } });
    expect(last.convert).toEqual({ format: "rtf", text: "{{ value.items }}", name: "items.csv" });
    fireEvent.change(screen.getByDisplayValue("rtf"), { target: { value: "ics" } });
    expect(last.convert).toEqual({ format: "ics", rows: "{{ value.items }}", name: "items.csv" });
    expect(screen.getByText("Events")).toBeTruthy();
    expect(screen.queryByText("Columns")).toBeNull();
    fireEvent.change(screen.getByDisplayValue("ics"), { target: { value: "ods" } });
    expect(last.convert).toEqual({ format: "ods", rows: "{{ value.items }}", name: "items.csv" });
    expect(screen.getByText("Sheet")).toBeTruthy();
  });

  it("makes a PDF: offered as its own step, a document of text or a table of rows", () => {
    expect(KINDS.find((k) => k.kind === "pdf")?.label).toBe("Make a PDF");
    const made = fresh("pdf", new Set());
    expect(made.name).toBe("pdf_1");
    expect(made.convert).toMatchObject({ format: "pdf", name: "document.pdf" });
    expect(String((made.convert as { text: string }).text)).toContain("| Item | Price |");
    expect(summaryOf("convert", made)).toBe("pdf file document.pdf");
    let last: Record<string, unknown> = {};
    render(<Card start={fresh("convert", new Set())} seen={(s) => (last = s)} />);
    // Rows made into a PDF stay rows: a table, with its columns.
    fireEvent.change(screen.getByDisplayValue("csv"), { target: { value: "pdf" } });
    expect(last.convert).toEqual({ format: "pdf", rows: "{{ value.items }}", name: "items.csv" });
    expect(screen.getByText("Columns")).toBeTruthy();
    expect(screen.getByText("A table, its header row again at the top of each page.")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Made of"), { target: { value: "text" } });
    expect(last.convert).toEqual({ format: "pdf", text: "{{ value.items }}", name: "items.csv" });
    expect(screen.queryByText("Columns")).toBeNull();
    expect(screen.getByText(/# a heading, \*\*bold\*\*/)).toBeTruthy();
  });

  it("reads an e-invoice: its file, strictly or not, its documents kept or not", () => {
    expect(KINDS.find((k) => k.kind === "read_einvoice")?.label).toBe("Read an e-invoice");
    const made = fresh("read_einvoice", new Set());
    expect(made).toEqual({ name: "read_einvoice_1", read_einvoice: { file: "{{ value.upload }}" } });
    expect(summaryOf("read_einvoice", made)).toBe("of {{ value.upload }}");
    let last: Record<string, unknown> = {};
    render(<Card start={made} seen={(s) => (last = s)} />);
    fireEvent.click(screen.getByLabelText(/Fail the step when a check finds a problem/));
    expect(last.read_einvoice).toEqual({ file: "{{ value.upload }}", strict: true });
    expect(summaryOf("read_einvoice", last)).toBe("strictly, of {{ value.upload }}");
    fireEvent.click(screen.getByLabelText(/The documents the invoice carries/));
    expect(last.read_einvoice).toEqual({ file: "{{ value.upload }}", strict: true, attachments: false });
  });

  it("an HTTP step sends a file or a form with files, and says what its answer is made", () => {
    let last: Record<string, unknown> = {};
    render(<Card start={{ name: "send", http: { method: "POST", url: "https://example.com", json: {} } }} seen={(s) => (last = s)} />);
    fireEvent.change(screen.getByDisplayValue("JSON"), { target: { value: "multipart" } });
    expect(last.http).toEqual({ method: "POST", url: "https://example.com", multipart: {} });
    fireEvent.click(screen.getByText("+ Field"));
    fireEvent.change(screen.getByLabelText("Field kind"), { target: { value: "file" } });
    fireEvent.change(screen.getByLabelText("File"), { target: { value: "steps.report" } });
    expect((last.http as { multipart: unknown }).multipart).toEqual({ field_1: { file: "steps.report" } });
    fireEvent.change(screen.getByDisplayValue("a file when it is one"), { target: { value: "file" } });
    expect((last.http as { response: unknown }).response).toBe("file");
  });

  it("finds a run's files and downloads a kept one with its workspace", async () => {
    const result = {
      status: 200,
      body: { file: `12.1/${sha}`, name: "invoice.pdf", type: "application/pdf", size: 2048 },
      more: [{ file: `m/${sha}`, name: "draft.csv", type: "text/csv", size: 10 }],
      not: { file: "12.1/xyz", name: "nope" },
    };
    expect(filesIn(result).map((f) => f.name)).toEqual(["invoice.pdf", "draft.csv"]);
    expect(size(2048)).toBe("2.0 KB");
    const asked: { path: string; workspace?: string }[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      asked.push({ path, workspace: (init.headers as Record<string, string>)["x-openduct-workspace"] });
      return new Response(new Blob(["%PDF"]), { status: 200 });
    });
    URL.createObjectURL = vi.fn(() => "blob:x");
    URL.revokeObjectURL = vi.fn();
    setWorkspace("w1");
    render(<FilesIn value={result} />);
    expect(screen.getByText("held for this test only")).toBeTruthy();
    fireEvent.click(screen.getByText("download"));
    await waitFor(() => expect(asked).toHaveLength(1));
    expect(asked[0]).toEqual({ path: `/api/runs/file?file=12.1%2F${sha}&name=invoice.pdf`, workspace: "w1" });
  });

  it("shares a file by link: for how long, how many downloads, or through a store", () => {
    expect(KINDS.find((k) => k.kind === "share_file")?.label).toBe("Share a file by link");
    const made = fresh("share_file", new Set());
    expect(made).toEqual({ name: "share_file_1", share_file: { file: "{{ value.upload }}", expires: "1h" } });
    expect(summaryOf("share_file", made)).toBe("link to {{ value.upload }} for 1h");
    let last: Record<string, unknown> = {};
    render(<Card start={made} seen={(s) => (last = s)} />);
    fireEvent.change(screen.getByPlaceholderText("any until it expires"), { target: { value: "3" } });
    expect(last.share_file).toEqual({ file: "{{ value.upload }}", expires: "1h", downloads: 3 });
    // Through a store: its downloads are not counted, and a path is offered.
    fireEvent.change(screen.getByPlaceholderText("none: OpenDuct serves it"), { target: { value: "media" } });
    expect(screen.queryByPlaceholderText("any until it expires")).toBeNull();
    fireEvent.change(screen.getByPlaceholderText("openduct-links/..."), { target: { value: "posts/a.jpg" } });
    expect(last.share_file).toMatchObject({ via: "media", path: "posts/a.jpg" });
    expect(summaryOf("share_file", last)).toBe("link to {{ value.upload }} via media for 1h");
  });

  it("revokes a shared file's link from the run, and offers none for a store's or an expired one", async () => {
    const asked: { method?: string; path: string }[] = [];
    vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
      asked.push({ method: init.method, path });
      return new Response(JSON.stringify({ id: "5f2c0a9e1b7d4c3a", revoked: true }), { status: 200 });
    });
    const later = new Date(Date.now() + 3_600_000).toISOString();
    const result = { url: "https://flows.example.com/links/odl_•••/a.png", id: "5f2c0a9e1b7d4c3a", expires_at: later };
    render(<SharedLink result={result} />);
    fireEvent.click(screen.getByText("revoke"));
    await waitFor(() => expect(screen.getByText(/Link revoked/)).toBeTruthy());
    expect(asked).toEqual([{ method: "DELETE", path: "/api/links/5f2c0a9e1b7d4c3a" }]);
    cleanup();
    render(<SharedLink result={{ ...result, via: "media" }} />);
    render(<SharedLink result={{ ...result, expires_at: "2020-01-01T00:00:00Z" }} />);
    expect(screen.queryByText("revoke")).toBeNull();
    expect(screen.getByText(/Link expired/)).toBeTruthy();
  });
});
