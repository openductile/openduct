// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A long list in pages (Pager.tsx): no pager while the list fits on one page; past it, the rows of one page, where
// they are among all, and a move either way that stops at the ends; a new search starts again from the first page.
// @vitest-environment jsdom

import { useState } from "react";
import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { PAGE_SIZE, usePages } from "./Pager";

function List(props: { count: number; size?: number }) {
  const [query, setQuery] = useState("");
  const items = Array.from({ length: props.count }, (_, i) => `row ${i + 1}`).filter((r) => r.includes(query));
  const { rows, pager } = usePages(items, query, props.size);
  return (
    <div>
      <input aria-label="Search" value={query} onChange={(e) => setQuery(e.target.value)} />
      {pager}
      <ul>
        {rows.map((r) => (
          <li key={r}>{r}</li>
        ))}
      </ul>
    </div>
  );
}

describe("a list in pages", () => {
  afterEach(cleanup);

  it("shows no pager while the list fits on one page", () => {
    render(<List count={PAGE_SIZE} />);
    expect(screen.queryByRole("navigation", { name: "Pages" })).toBeNull();
    expect(screen.getAllByRole("listitem")).toHaveLength(PAGE_SIZE);
  });

  it("shows one page at a time, says where it is, and stops at either end", () => {
    render(<List count={120} />);
    expect(screen.getAllByRole("listitem")).toHaveLength(50);
    expect(screen.getByText("1-50 of 120")).toBeTruthy();
    expect(screen.getByText("1 / 3")).toBeTruthy();
    const back = screen.getByLabelText("Previous page") as HTMLButtonElement;
    const next = screen.getByLabelText("Next page") as HTMLButtonElement;
    expect(back.disabled).toBe(true);
    fireEvent.click(next);
    fireEvent.click(next);
    expect(screen.getByText("101-120 of 120")).toBeTruthy();
    expect(screen.getAllByRole("listitem")).toHaveLength(20);
    expect(screen.getByText("row 101")).toBeTruthy();
    expect(next.disabled).toBe(true);
    fireEvent.click(back);
    expect(screen.getByText("51-100 of 120")).toBeTruthy();
  });

  it("starts again from the first page when the list is searched anew", () => {
    render(<List count={300} />);
    fireEvent.click(screen.getByLabelText("Next page"));
    fireEvent.click(screen.getByLabelText("Next page"));
    expect(screen.getByText("3 / 6")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Search"), { target: { value: "1" } });
    expect(screen.getByText(/^1-50 of /)).toBeTruthy();
    expect(screen.getByText("row 1")).toBeTruthy();
  });

  it("a gallery's page is as large as it is asked to be", () => {
    render(<List count={30} size={24} />);
    expect(screen.getAllByRole("listitem")).toHaveLength(24);
    expect(screen.getByText("1-24 of 30")).toBeTruthy();
  });
});
