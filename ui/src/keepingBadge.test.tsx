// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Keep nothing: the badge every page shows says what the installation keeps, in its words, with what that means.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import { KeepingBadge, keepingDetail } from "./KeepingBadge";

afterEach(cleanup);

describe("the keeping badge", () => {
  it("says the installation keeps no record values, and what that means", () => {
    render(<KeepingBadge keeping={{ mode: "none", words: "This workspace keeps no record values" }} />);
    const badge = screen.getByRole("status");
    expect(badge.textContent).toBe("This workspace keeps no record values");
    expect(badge.className).toContain("keeping-none");
    expect(badge.getAttribute("title")).toContain("outline only");
  });

  it("says it keeps run data and tables when keeping is on", () => {
    render(<KeepingBadge keeping={{ mode: "all", words: "This workspace keeps run data and tables" }} />);
    expect(screen.getByRole("status").className).toContain("keeping-all");
    expect(keepingDetail("all")).toContain("data tables");
  });

  it("shows nothing for a studio that does not say", () => {
    const { container } = render(<KeepingBadge />);
    expect(container.innerHTML).toBe("");
  });
});
