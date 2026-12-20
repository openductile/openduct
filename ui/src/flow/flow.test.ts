// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The canvas's workings without a page: changing a step wherever it is, and the diagram's layout - where each
// step sits, which arrows join them, and where a step added on each arrow goes.

import { describe, expect, it } from "vitest";
import type { Definition, Step } from "../api";
import { EMPTY_W, layout, NODE_W } from "./layout";
import { insertAt, listAt, moveAt, removeAt, replaceAt, stepAt } from "./paths";
import { summaryOf } from "./look";

const steps: Step[] = [
  { name: "order", set: { total: "value.qty * value.price" } },
  {
    name: "big",
    if: {
      when: "steps.order.total > 100",
      then: [{ name: "tell", http: { method: "POST", url: "https://x" } }],
      else: [],
    },
  },
  { name: "each", for_each: { items: "value.lines", steps: [{ name: "w", wait: "1s" }] } },
  { name: "keep", topic: { name: "out" } },
];

describe("a step's place", () => {
  it("is found, changed, added to and taken away in branches and loops alike", () => {
    expect(stepAt(steps, { list: [1, "then"], index: 0 })?.name).toBe("tell");
    expect(stepAt(steps, { list: [2, "steps"], index: 0 })?.name).toBe("w");
    const added = insertAt(steps, { list: [1, "else"], index: 0 }, { name: "quiet", stop: {} });
    expect(listAt(added, [1, "else"]).map((s) => s.name)).toEqual(["quiet"]);
    // The workflow it came from is not changed.
    expect(listAt(steps, [1, "else"])).toEqual([]);
    const renamed = replaceAt(added, { list: [2, "steps"], index: 0 }, { name: "pause", wait: "2s" });
    expect(stepAt(renamed, { list: [2, "steps"], index: 0 })?.name).toBe("pause");
    const gone = removeAt(renamed, { list: [1, "then"], index: 0 });
    expect(listAt(gone, [1, "then"])).toEqual([]);
    expect(gone.map((s) => s.name)).toEqual(["order", "big", "each", "keep"]);
    expect(moveAt(steps, { list: [], index: 3 }, -1).map((s) => s.name)).toEqual(["order", "big", "keep", "each"]);
    // Nothing moves out of its list.
    expect(moveAt(steps, { list: [], index: 0 }, -1)).toEqual(steps);
  });
});

describe("the diagram", () => {
  const definition: Definition = { name: "Big orders", trigger: { webhook: {} }, steps };
  const laid = layout(definition);
  const node = (id: string) => laid.nodes.find((n) => n.id === id)!;

  it("runs from what starts it, through each step, to its end", () => {
    const top = laid.nodes.filter((n) => n.kind === "step" && n.at?.list.length === 0).map((n) => n.step?.name);
    expect(top).toEqual(["order", "big", "each", "keep"]);
    expect(node("trigger").y).toBeLessThan(node("step:0").y);
    expect(node("step:0").y).toBeLessThan(node("step:1").y);
    expect(node("step:3").y).toBeLessThan(node("end").y);
    expect(laid.edges.find((e) => e.source === "trigger")?.target).toBe("step:0");
  });

  it("stands an if's branches side by side, joined again, and an empty branch says a step can go there", () => {
    const then = node("step:1/then/0");
    const empty = node("empty:1/else");
    expect(then.y).toBe(empty.y);
    expect(then.x + NODE_W).toBeLessThanOrEqual(empty.x);
    expect(laid.edges.filter((e) => e.target === "join:1").map((e) => e.source).sort()).toEqual(["empty:1/else", "step:1/then/0"]);
    expect(laid.edges.find((e) => e.source === "join:1")?.target).toBe("step:2");
    expect(laid.edges.find((e) => e.target === "empty:1/else")?.insert).toEqual({ list: [1, "else"], index: 0 });
  });

  it("boxes a loop's steps, with the way back to the next item", () => {
    const box = node("box:2");
    const inner = node("step:2/steps/0");
    expect(inner.y).toBeGreaterThan(box.y);
    expect(inner.y + inner.height).toBeLessThan(box.y + box.height);
    const back = laid.edges.find((e) => e.back);
    expect(back).toMatchObject({ source: "join:2", target: "step:2" });
    expect(back?.insert).toBeUndefined();
  });

  it("says where a step added on each arrow goes", () => {
    const into = (target: string) => laid.edges.find((e) => e.target === target && !e.back)?.insert;
    expect(into("step:0")).toEqual({ list: [], index: 0 });
    expect(into("step:3")).toEqual({ list: [], index: 3 });
    expect(into("end")).toEqual({ list: [], index: 4 });
    expect(into("step:2/steps/0")).toEqual({ list: [2, "steps"], index: 0 });
  });

  it("is a trigger and an end for a workflow with no steps", () => {
    const bare = layout({ name: "x", steps: [] });
    expect(bare.nodes.map((n) => n.kind)).toEqual(["trigger", "end"]);
    expect(bare.edges[0]?.insert).toEqual({ list: [], index: 0 });
  });
});

describe("a step's card", () => {
  it("says in one line what the step does", () => {
    expect(summaryOf("http", { http: { method: "POST", url: "https://example.com/hook" } })).toBe("POST https://example.com/hook");
    expect(summaryOf("set", { set: { a: "1", b: "2" } })).toBe("2 fields");
    expect(summaryOf("python", { python: "x = 1\n\nresult = x" })).toBe("2 lines of code");
    expect(summaryOf("email", { email: { to: "{{ value.email }}" } })).toBe("to {{ value.email }}");
  });
});

describe("a switch", () => {
  const routed: Step[] = [
    {
      name: "size",
      switch: {
        cases: [
          { label: "big", when: "value.total > 500", steps: [{ name: "tell", stop: {} }] },
          { label: "middling", when: "value.total > 100", steps: [] },
        ],
        default: [{ name: "file", wait: "1s" }],
      },
    },
  ];

  it("keeps each case's steps, and its default's, at their own places", () => {
    expect(stepAt(routed, { list: [0, "case0"], index: 0 })?.name).toBe("tell");
    expect(stepAt(routed, { list: [0, "default"], index: 0 })?.name).toBe("file");
    const added = insertAt(routed, { list: [0, "case1"], index: 0 }, { name: "note", set: {} });
    expect(listAt(added, [0, "case1"]).map((s) => s.name)).toEqual(["note"]);
    // The cases' conditions stay as they were.
    expect((added[0]?.switch as { cases: { when: string }[] }).cases.map((c) => c.when)).toEqual(["value.total > 500", "value.total > 100"]);
  });

  it("lays its cases and default side by side, each labelled, joined again after", () => {
    const laid = layout({ name: "x", steps: routed });
    const labels = laid.edges.filter((e) => e.source === "step:0" && e.label).map((e) => e.label);
    expect(labels).toEqual(["big", "middling", "default"]);
    const tell = laid.nodes.find((n) => n.id === "step:0/case0/0")!;
    const file = laid.nodes.find((n) => n.id === "step:0/default/0")!;
    expect(tell.x).toBeLessThan(file.x);
    // Two cases with a step each, and one empty - as wide as its "+ add a step" only.
    expect(laid.width).toBeGreaterThanOrEqual(NODE_W * 2 + EMPTY_W);
    const empty = laid.nodes.find((n) => n.id === "empty:0/case1")!;
    expect(empty.width).toBe(EMPTY_W);
    expect(empty.x).toBeGreaterThanOrEqual(tell.x + NODE_W);
    expect(empty.x + EMPTY_W).toBeLessThanOrEqual(file.x);
    expect(laid.edges.filter((e) => e.target === "join:0")).toHaveLength(3);
    expect(summaryOf("switch", routed[0]!)).toBe("2 cases and a default");
  });
});

describe("a parallel step", () => {
  const together: Step[] = [
    {
      name: "both",
      parallel: { branches: { prices: [{ name: "price", http: { url: "https://x/p" } }], stock: [] } },
    },
  ];

  it("keeps each branch's steps at their own places, by the branch's place", () => {
    expect(stepAt(together, { list: [0, "case0"], index: 0 })?.name).toBe("price");
    const added = insertAt(together, { list: [0, "case1"], index: 0 }, { name: "count", set: { n: "1" } });
    expect(listAt(added, [0, "case1"]).map((s) => s.name)).toEqual(["count"]);
    expect(Object.keys((added[0]!.parallel as { branches: object }).branches)).toEqual(["prices", "stock"]);
  });

  it("lays its branches side by side, each named, joined again after", () => {
    const laid = layout({ name: "Both", trigger: { webhook: {} }, steps: together });
    expect(laid.edges.filter((e) => e.target === "join:0")).toHaveLength(2);
    expect(laid.edges.map((e) => e.label)).toContain("stock");
    expect(summaryOf("parallel", together[0]!)).toBe("2 branches at once");
    expect(summaryOf("for_each", { name: "each", for_each: { items: "value.lines", at_once: 4 } })).toBe("each of value.lines, 4 at once");
  });
});

describe("a repeat step", () => {
  const tried: Step[] = [
    {
      name: "finished",
      repeat: { steps: [{ name: "job", http: { url: "https://x/job" } }], until: "steps.job.body.done", max: 5 },
    },
  ];

  it("keeps its steps at their places, as a loop's", () => {
    expect(stepAt(tried, { list: [0, "steps"], index: 0 })?.name).toBe("job");
    const added = insertAt(tried, { list: [0, "steps"], index: 1 }, { name: "wait_a_bit", set: { n: "1" } });
    expect(listAt(added, [0, "steps"]).map((s) => s.name)).toEqual(["job", "wait_a_bit"]);
    expect((added[0]!.repeat as { until: string }).until).toBe("steps.job.body.done");
    expect(added[0]!.for_each).toBeUndefined();
  });

  it("boxes its steps, with the way back to try again", () => {
    const laid = layout({ name: "Poll", trigger: { webhook: {} }, steps: tried });
    expect(laid.nodes.some((n) => n.kind === "loop-box")).toBe(true);
    expect(laid.edges.map((e) => e.label)).toContain("until good");
    expect(summaryOf("repeat", tried[0]!)).toBe("until steps.job.body.done, 5 tries at most");
  });
});

describe("rounds of changes", () => {
  const rounds: Step[] = [
    {
      name: "video",
      rounds: { max: 4, steps: [{ name: "render", http: { url: "https://x/render" } }, { name: "ok", approval: { title: "Post it?" } }] },
    },
  ];

  it("keep their steps at their places and box them, the way back taken when a change is asked", () => {
    expect(stepAt(rounds, { list: [0, "steps"], index: 1 })?.name).toBe("ok");
    const added = insertAt(rounds, { list: [0, "steps"], index: 1 }, { name: "caption", set: {} });
    expect(listAt(added, [0, "steps"]).map((s) => s.name)).toEqual(["render", "caption", "ok"]);
    expect((added[0]!.rounds as { max: number }).max).toBe(4);
    expect(added[0]!.repeat).toBeUndefined();
    const laid = layout({ name: "Shorts", trigger: { webhook: {} }, steps: rounds });
    expect(laid.nodes.find((n) => n.kind === "loop-box")?.label).toBe("rounds of changes");
    expect(laid.edges.find((e) => e.back)?.label).toBe("a change asked");
    expect(summaryOf("rounds", rounds[0]!)).toBe("until approved, 4 rounds at most");
  });
});

describe("a branch's name and its +", () => {
  it("stand on the branch's own line, over its step, never on the bar the branches share", async () => {
    const { edgePlaces } = await import("./Canvas");
    // Out: the bar runs just under the branching step; the name sits on the drop over the step it leads to.
    const out = edgePlaces({ sourceX: 300, sourceY: 100, targetX: 80, targetY: 168, joins: false });
    expect(out).toEqual({ centerY: 110, x: 80, y: 144 });
    // Back: the bar runs just over the join; the + sits on the drop under the branch's last step.
    const back = edgePlaces({ sourceX: 80, sourceY: 200, targetX: 300, targetY: 260, joins: true });
    expect(back).toEqual({ centerY: 250, x: 80, y: 225 });
    // Two rows close together: the bar never passes below the middle.
    expect(edgePlaces({ sourceX: 0, sourceY: 0, targetX: 50, targetY: 12, joins: false }).centerY).toBe(6);
  });
});

describe("a loop's box", () => {
  const repeats: Step[] = [{ name: "poll_until", repeat: { steps: [{ name: "poll", set: {} }], until: "steps.poll.ok", max: 3 } }];
  const each: Step[] = [{ name: "each", for_each: { items: "{{ value }}", steps: [{ name: "one", set: {} }] } }];

  it("says what kind of loop it is, and its way back runs past its right edge", () => {
    for (const [steps, kind, back] of [[repeats, "repeat until good", "until good"], [each, "for each", "next item"]] as const) {
      const laid = layout({ name: "x", steps: [...steps] });
      const box = laid.nodes.find((n) => n.kind === "loop-box")!;
      expect(box.label).toBe(kind);
      const way = laid.edges.find((e) => e.back)!;
      expect(way.label).toBe(back);
      // The column's middle is the box's: the way back runs further right than the box reaches.
      expect(way.around).toBeGreaterThan(box.width / 2);
    }
  });

  it("keeps its way back and that way's name clear of a branch beside it", () => {
    const laid = layout({
      name: "x",
      steps: [{ name: "pick", switch: { cases: [{ when: "{{ true }}", steps: [...each] }], default: [{ name: "next_door", set: {} }] } }],
    });
    const box = laid.nodes.find((n) => n.kind === "loop-box")!;
    const loop = laid.nodes.find((n) => n.step?.name === "each")!;
    const way = laid.edges.find((e) => e.back)!;
    const door = laid.nodes.find((n) => n.step?.name === "next_door")!;
    const line = loop.x + loop.width / 2 + way.around!;
    expect(line - 36).toBeGreaterThan(box.x + box.width);
    expect(line + 36).toBeLessThan(door.x);
  });

  it("leaves room inside its top for the first line's name, and above its join for a +", () => {
    const laid = layout({ name: "x", steps: each });
    const box = laid.nodes.find((n) => n.kind === "loop-box")!;
    const first = laid.nodes.find((n) => n.step?.name === "one")!;
    const again = laid.nodes.find((n) => n.kind === "join")!;
    expect(first.y - box.y).toBeGreaterThanOrEqual(40);
    expect(again.y - (first.y + first.height)).toBeGreaterThanOrEqual(40);
    expect(box.y + box.height).toBeGreaterThan(again.y + again.height);
  });
});

