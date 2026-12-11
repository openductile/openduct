// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Folders and tags, as the page calls them: where a workflow is kept and how it is found. Moving or tagging a
// workflow saves no version of it and changes none of its runs.

import { call } from "./api";

export type Folder = { id: string; name: string; parent: string | null; path: string; depth: number; workflows: number; folders: number };
export type TagCount = { tag: string; workflows: number; credentials: number };
export type Organised = {
  folders: Folder[];
  tags: TagCount[];
  /** Whether this member may change them. */
  change: boolean;
  limits: { depth: number; folders: number; tags: number; workspace_tags: number };
};

const at = (id: string) => encodeURIComponent(id);

export const organiseApi = {
  folders: () => call<Organised>("GET", "/api/folders"),
  addFolder: (name: string, parent: string | null) => call<Folder>("POST", "/api/folders", { name, parent }),
  renameFolder: (id: string, name: string) => call<Folder>("PUT", `/api/folders/${at(id)}`, { name }),
  moveFolder: (id: string, parent: string | null) => call<Folder>("PUT", `/api/folders/${at(id)}`, { parent }),
  removeFolder: (id: string) => call<{ moved_up: { folders: number; workflows: number } }>("DELETE", `/api/folders/${at(id)}`),
  moveWorkflow: (id: string, folder: string | null) => call("PUT", `/api/workflows/${at(id)}/folder`, { folder }),
  tagWorkflow: (id: string, tags: string[]) => call<{ tags: string[] }>("PUT", `/api/workflows/${at(id)}/tags`, { tags }),
  tagCredential: (name: string, tags: string[]) => call<{ tags: string[] }>("PUT", `/api/credentials/${at(name)}/tags`, { tags }),
  renameTag: (tag: string, name: string) => call("PUT", `/api/tags/${at(tag)}`, { name }),
  removeTag: (tag: string) => call("DELETE", `/api/tags/${at(tag)}`),
};

/** Tags as a person types them: split on commas, trimmed, each once. */
export function tagsFrom(text: string): string[] {
  const out: string[] = [];
  for (const raw of text.split(",")) {
    const tag = raw.trim().replace(/\s+/g, " ");
    if (tag && !out.some((t) => t.toLowerCase() === tag.toLowerCase())) out.push(tag);
  }
  return out;
}

/** What is wrong with a tag, as the studio would say it; "" when nothing is. */
export function tagProblem(tag: string): string {
  if (tag.length > 40) return `${tag}: at most 40 characters`;
  if (!/^[\p{L}\p{N} ._-]+$/u.test(tag)) return `${tag}: letters, digits, spaces, - _ and . only`;
  return "";
}
