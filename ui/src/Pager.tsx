// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A long list in pages, its pager at the top right of the page's toolbar (2026-12-08: "wherever more contents to
// display add pagination", "add pagination on top right corner"). A list that fits on one page shows no pager.

import { useEffect, useState, type ReactNode } from "react";

/** How many rows a page of a list shows. */
export const PAGE_SIZE = 50;
/** How many cards a page of a gallery shows: whole rows of two, three or four. */
export const CARDS_PAGE_SIZE = 24;

/** Where a page is and how to move: rows `first` to `last` of `total`, page `at` (from 0) of `pages`. */
export function Pager(props: { first: number; last: number; total: number; at: number; pages: number; onPage: (at: number) => void }) {
  const { at, pages } = props;
  return (
    <nav className="pager" aria-label="Pages">
      <span className="hint">
        {props.first.toLocaleString()}-{props.last.toLocaleString()} of {props.total.toLocaleString()}
      </span>
      <button className="quiet" disabled={at === 0} onClick={() => props.onPage(at - 1)} aria-label="Previous page" title="Previous page">
        ‹
      </button>
      <span className="pager-at">
        {at + 1} / {pages}
      </span>
      <button className="quiet" disabled={at >= pages - 1} onClick={() => props.onPage(at + 1)} aria-label="Next page" title="Next page">
        ›
      </button>
    </nav>
  );
}

/**
 * A list read whole, shown a page at a time: the rows of the page shown, and its pager - null when the list fits on
 * one page. A new `fresh` (a search, a filter, another folder) starts again from the first page; a list that grew
 * shorter keeps its page in range.
 */
export function usePages<T>(items: readonly T[], fresh: string | number | null = null, size = PAGE_SIZE): { rows: T[]; pager: ReactNode } {
  const [at, setAt] = useState(0);
  useEffect(() => setAt(0), [fresh]);
  const pages = Math.max(1, Math.ceil(items.length / size));
  const page = Math.min(at, pages - 1);
  const rows = items.slice(page * size, page * size + size);
  const pager =
    items.length > size ? (
      <Pager first={page * size + 1} last={page * size + rows.length} total={items.length} at={page} pages={pages} onPage={setAt} />
    ) : null;
  return { rows, pager };
}
