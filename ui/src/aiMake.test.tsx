// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Transcribe audio, make a picture, read a text aloud and make a video in the builder: each form writes the step as the engine reads
// it, and each is found and shown among the AI steps.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { Step } from "./api";
import { fresh, KINDS, StepCard, TAKES } from "./Steps";
import { FAMILY, summaryOf } from "./flow/look";

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const card = (step: Step) => {
  const changed = vi.fn();
  render(<StepCard step={step} taken={new Set()} onChange={changed} onRemove={() => {}} onUp={() => {}} onDown={() => {}} />);
  return changed;
};

const last = (changed: ReturnType<typeof vi.fn>, kind: string) => (changed.mock.calls.at(-1)![0] as Step)[kind] as Record<string, unknown>;

describe("the model steps that are not a conversation", () => {
  it("are AI steps that take an AI credential and start with a few tries", () => {
    for (const kind of ["transcribe", "make_image", "speak", "make_video"]) {
      expect(KINDS.some((k) => k.kind === kind)).toBe(true);
      expect(TAKES[kind]).toEqual(["ai"]);
      expect(FAMILY[kind]).toBe("ai");
      // A video tried again would be asked for, and paid for, again.
      expect(Boolean(fresh(kind, new Set()).retry)).toBe(kind !== "make_video");
    }
  });

  it("asks a transcription for timestamps by word", () => {
    const changed = card(fresh("transcribe", new Set()));
    fireEvent.change(screen.getByDisplayValue("none"), { target: { value: "words" } });
    expect(last(changed, "transcribe").timestamps).toBe("words");
    expect(last(changed, "transcribe").file).toBe("{{ value.recording }}");
  });

  it("makes several pictures, and reads a text aloud in a format", () => {
    let changed = card(fresh("make_image", new Set()));
    fireEvent.change(screen.getByLabelText("Pictures"), { target: { value: "3" } });
    expect(last(changed, "make_image").count).toBe(3);
    cleanup();
    changed = card(fresh("speak", new Set()));
    fireEvent.change(screen.getByLabelText("Format"), { target: { value: "wav" } });
    expect(last(changed, "speak").format).toBe("wav");
  });

  it("is summed up on the canvas by what it makes", () => {
    expect(summaryOf("transcribe", { name: "w", transcribe: { timestamps: "segments" } })).toBe("words, by segment");
    expect(summaryOf("make_image", { name: "p", make_image: { count: 2 } })).toBe("2 pictures");
    expect(summaryOf("speak", { name: "s", speak: { voice: "calm" } })).toBe("read aloud by calm");
    expect(summaryOf("make_video", { name: "v", make_video: { duration: 8 } })).toBe("a video, 8 seconds");
  });

  it("makes a silent portrait video of a set length", () => {
    const changed = card(fresh("make_video", new Set()));
    fireEvent.change(screen.getByLabelText("Shape"), { target: { value: "9:16" } });
    expect(last(changed, "make_video").aspect_ratio).toBe("9:16");
    fireEvent.change(screen.getByLabelText("Seconds"), { target: { value: "8" } });
    expect(last(changed, "make_video").duration).toBe(8);
    fireEvent.change(screen.getByLabelText("Sound"), { target: { value: "false" } });
    expect(last(changed, "make_video").audio).toBe(false);
    expect(last(changed, "make_video").prompt).toBe("A slow turn of {{ value.product }} on a stand");
  });
});
