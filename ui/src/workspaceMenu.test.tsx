// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A workspace's menu in the side (…): rename, for the workspace's admins; delete, for the installation's admin while
// another workspace remains, asked first, and the server's word shown when the workspace stays.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { Sidebar } from "./Sidebar";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

type Row = { id: string; name: string; role: string };

function side(workspaces: Row[], canMake: boolean, more: { onRenamed?: () => void; onRemoved?: (id: string) => void } = {}) {
  render(
    <Sidebar
      workspaces={workspaces}
      workspace={workspaces[0]?.id ?? ""}
      onChoose={() => {}}
      canMake={canMake}
      onMade={() => {}}
      onRenamed={more.onRenamed ?? (() => {})}
      onRemoved={more.onRemoved ?? (() => {})}
      installationAdmin={canMake}
      account="Ada"
      page="workflows"
      inWorkflow={false}
      admin
      canEdit
      folded={false}
      onFold={() => {}}
      onGo={() => {}}
      onNewWorkflow={() => {}}
    />,
  );
}

/** The studio's API, answering each request with `answer`, and the requests it was sent. */
function server(answer: (method: string, url: string) => { status: number; body: unknown }) {
  const sent: { method: string; url: string; body: unknown }[] = [];
  vi.stubGlobal(
    "fetch",
    vi.fn(async (url: string, init?: RequestInit) => {
      const method = init?.method ?? "GET";
      sent.push({ method, url, body: init?.body ? JSON.parse(String(init.body)) : undefined });
      const { status, body } = answer(method, url);
      return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
    }),
  );
  return sent;
}

const two: Row[] = [
  { id: "w1", name: "Mine", role: "admin" },
  { id: "w2", name: "Acme", role: "admin" },
];

describe("a workspace's menu", () => {
  it("offers rename to the workspace's admins and delete to the installation's admin, while another remains", () => {
    side(two, true);
    fireEvent.click(screen.getByLabelText("More for Acme"));
    expect(screen.getByRole("menuitem", { name: "Rename" })).toBeTruthy();
    expect(screen.getByRole("menuitem", { name: "Delete…" })).toBeTruthy();
    cleanup();

    // A workspace's admin who is not the installation's: rename alone.
    side(two, false);
    fireEvent.click(screen.getByLabelText("More for Acme"));
    expect(screen.getByRole("menuitem", { name: "Rename" })).toBeTruthy();
    expect(screen.queryByRole("menuitem", { name: "Delete…" })).toBeNull();
    cleanup();

    // The last workspace is not deleted; a viewer or editor has no menu.
    side([{ id: "w1", name: "Mine", role: "admin" }], true);
    fireEvent.click(screen.getByLabelText("More for Mine"));
    expect(screen.queryByRole("menuitem", { name: "Delete…" })).toBeNull();
    cleanup();
    side(
      [
        { id: "w1", name: "Mine", role: "editor" },
        { id: "w2", name: "Acme", role: "viewer" },
      ],
      false,
    );
    expect(screen.queryByLabelText("More for Acme")).toBeNull();
  });

  it("renames a workspace in its row: Enter saves, Escape leaves it as it was", async () => {
    const sent = server(() => ({ status: 200, body: { id: "w2", name: "Acme Ltd" } }));
    const onRenamed = vi.fn();
    side(two, true, { onRenamed });
    fireEvent.click(screen.getByLabelText("More for Acme"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Rename" }));
    const input = screen.getByLabelText("The workspace's new name") as HTMLInputElement;
    expect(input.value).toBe("Acme");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByLabelText("The workspace's new name")).toBeNull();
    expect(sent).toEqual([]);

    fireEvent.click(screen.getByLabelText("More for Acme"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Rename" }));
    fireEvent.change(screen.getByLabelText("The workspace's new name"), { target: { value: " Acme Ltd " } });
    fireEvent.submit(screen.getByLabelText("The workspace's new name").closest("form")!);
    await waitFor(() => expect(onRenamed).toHaveBeenCalled());
    expect(sent).toEqual([{ method: "PUT", url: "/api/workspaces/w2", body: { name: "Acme Ltd" } }]);
  });

  it("deletes a workspace once asked, and shows why when it stays", async () => {
    let refuse = true;
    const sent = server(() =>
      refuse ? { status: 409, body: { error: "make the workspace's workflows drafts first" } } : { status: 200, body: { removed: "w2" } },
    );
    const onRemoved = vi.fn();
    side(two, true, { onRemoved });
    fireEvent.click(screen.getByLabelText("More for Acme"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete…" }));
    expect(screen.getByRole("dialog", { name: "Delete the workspace" })).toBeTruthy();
    expect(screen.getByText("Delete “Acme”?")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Delete it" }));
    expect(await screen.findByText("make the workspace's workflows drafts first")).toBeTruthy();
    expect(onRemoved).not.toHaveBeenCalled();

    refuse = false;
    fireEvent.click(screen.getByRole("button", { name: "Delete it" }));
    await waitFor(() => expect(onRemoved).toHaveBeenCalledWith("w2"));
    expect(sent.map((s) => `${s.method} ${s.url}`)).toEqual(["DELETE /api/workspaces/w2", "DELETE /api/workspaces/w2"]);
    expect(screen.queryByRole("dialog", { name: "Delete the workspace" })).toBeNull();

    // Kept: Keep it closes the question and sends nothing.
    fireEvent.click(screen.getByLabelText("More for Acme"));
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete…" }));
    fireEvent.click(screen.getByRole("button", { name: "Keep it" }));
    expect(screen.queryByRole("dialog", { name: "Delete the workspace" })).toBeNull();
    expect(sent.length).toBe(2);
  });
});

describe("one thing open at a time", () => {
  it("a new workspace's row closes a row's menu, and the menu closes the row", () => {
    side(two, true);
    fireEvent.click(screen.getByRole("button", { name: "More for Mine" }));
    expect(screen.getByRole("menu")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "New workspace" }));
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.getByLabelText("New workspace's name")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "More for Acme" }));
    expect(screen.getByRole("menu")).toBeTruthy();
    expect(screen.queryByLabelText("New workspace's name")).toBeNull();
  });

  it("a new workspace's row: its mark takes the name's first letter as it is typed; ✓ only with a name; Esc leaves", () => {
    side(two, true);
    fireEvent.click(screen.getByRole("button", { name: "New workspace" }));
    const input = screen.getByLabelText("New workspace's name");
    const add = screen.getByRole("button", { name: "Add" }) as HTMLButtonElement;
    expect(add.disabled).toBe(true);
    fireEvent.change(input, { target: { value: "bakery" } });
    expect(input.closest("form")?.querySelector(".ws-mark")?.textContent).toBe("B");
    expect(add.disabled).toBe(false);
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByLabelText("New workspace's name")).toBeNull();
  });
});

