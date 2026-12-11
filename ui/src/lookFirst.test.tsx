// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// What to look at before a workflow goes live takes no room of its own: a red count, said in words, and a list that
// opens beside the count pressed and closes with Escape.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { createRef } from "react";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { LookButton, LookCount, LookList, lookKey, lookWords, lookWorkflowsWords } from "./LookFirst";

afterEach(cleanup);

describe("what to look at before it goes live", () => {
  it("is said in words, one being one", () => {
    expect(lookWords(1)).toBe("1 thing to look at before it goes live");
    expect(lookWords(3)).toBe("3 things to look at before it goes live");
    expect(lookWorkflowsWords(1)).toBe("1 workflow has things to look at before it goes live");
    expect(lookWorkflowsWords(2)).toBe("2 workflows have things to look at before they go live");
  });

  it("shows a count read out in words", () => {
    render(<LookCount n={2} label={lookWords(2)} />);
    expect(screen.getByRole("img", { name: "2 things to look at before it goes live" }).textContent).toBe("2");
  });

  it("opens the list from the toolbar's button, which says whether it is open", () => {
    const pressed = vi.fn();
    render(<LookButton n={1} open={false} button={createRef()} onPress={pressed} />);
    const button = screen.getByRole("button", { name: "1 thing to look at before it goes live" });
    expect(button.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(button);
    expect(pressed).toHaveBeenCalledOnce();
  });

  it("lists every thing and closes with Escape", () => {
    const closed = vi.fn();
    const look = [
      { code: "open-webhook", step: null, text: "Anyone with the address can start it." },
      { code: "no-failure-plan", step: "tell", text: "tell has no plan for when it fails." },
    ];
    render(<LookList look={look as never} anchor={() => null} onClose={closed} />);
    const list = screen.getByRole("dialog", { name: "2 things to look at before it goes live" });
    expect(list.querySelectorAll("li")).toHaveLength(2);
    fireEvent.keyDown(list, { key: "Escape" });
    expect(closed).toHaveBeenCalledOnce();
  });

  it("lets one be ignored, and those set aside be said again", () => {
    const ignored = vi.fn(), again = vi.fn();
    const look = [{ code: "long-workflow", step: null, text: "This workflow has 53 steps." }];
    render(<LookList look={look as never} anchor={() => null} onClose={() => undefined} onIgnore={ignored} setAside={2} onShowAgain={again} />);
    fireEvent.click(screen.getByRole("button", { name: "Ignore" }));
    expect(ignored).toHaveBeenCalledWith(look[0]);
    expect(screen.getByText(/2 set aside/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "show again" }));
    expect(again).toHaveBeenCalledOnce();
    expect(lookKey({ code: "no-failure-plan", step: "tell", text: "" } as never)).toBe("no-failure-plan:tell");
  });
});
