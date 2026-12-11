// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A line's + is out of sight until the pointer is on its line (the canvas marks the line's tools "hot"): read from the
// studio's own style sheets, as the page gets them.
// @vitest-environment jsdom

import { beforeAll, describe, expect, it } from "vitest";

beforeAll(async () => {
  const fs = (await import(/* @vite-ignore */ `node:${"fs"}`)) as { readFileSync: (file: URL, encoding: "utf8") => string };
  for (const file of ["../styles.css", "../styles-look.css"]) {
    const el = document.createElement("style");
    el.textContent = fs.readFileSync(new URL(file, import.meta.url), "utf8");
    document.head.appendChild(el);
  }
});

const plusOn = (tools: string) => {
  document.body.innerHTML = `<div class="${tools}"><span class="edge-label">bills</span><button class="edge-add"></button></div>`;
  return getComputedStyle(document.querySelector(".edge-add")!).opacity;
};

describe("a line's +", () => {
  it("is out of sight on a line the pointer is not on", () => {
    expect(plusOn("edge-tools")).toBe("0");
    expect(plusOn("edge-tools stacked")).toBe("0");
  });

  it("shows while the pointer is on its line, under a branch's name too", () => {
    expect(plusOn("edge-tools hot")).toBe("1");
    expect(plusOn("edge-tools stacked hot")).toBe("1");
  });

  it("keeps the branch's name in sight either way", () => {
    plusOn("edge-tools stacked");
    expect(getComputedStyle(document.querySelector(".edge-label")!).opacity).not.toBe("0");
  });
});
