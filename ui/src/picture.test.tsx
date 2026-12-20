// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// The picture step on the page: offered by its plain name, its form writing the actions the engine reads, and what
// it says on the canvas.
// @vitest-environment jsdom

import { afterEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { StepCard, fresh, KINDS } from "./Steps";
import { summaryOf } from "./flow/look";

afterEach(cleanup);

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

describe("the picture step", () => {
  it("is offered by its plain name and starts as a resize and a convert", () => {
    expect(KINDS.find((k) => k.kind === "picture")?.label).toBe("Change a picture");
    expect(fresh("picture", new Set())).toEqual({
      name: "picture_1",
      picture: { file: "{{ value.photo }}", actions: [{ resize: { width: 1080 } }, { convert: "jpeg" }] },
    });
  });

  it("says its actions on the canvas", () => {
    expect(summaryOf("picture", { picture: "{{ value.photo }}" })).toBe("its details");
    expect(summaryOf("picture", { picture: { file: "x", actions: ["info"] } })).toBe("its details");
    expect(
      summaryOf("picture", { picture: { file: "x", actions: [{ crop: "1:1" }, { convert: "webp" }, { compress: "1 MB" }] } }),
    ).toBe("crop, to webp, under 1 MB");
    expect(summaryOf("picture", { picture: { file: "x", actions: [{ preset: "instagram" }, "strip_metadata"] } })).toBe(
      "instagram, no metadata",
    );
  });

  it("writes each action as the engine reads it", () => {
    let last: Record<string, unknown> = {};
    render(<Card start={fresh("picture", new Set())} seen={(s) => (last = s)} />);
    const picture = () => last.picture as { actions: unknown[]; keep_metadata?: boolean; name?: string };
    // The width typed is a number.
    fireEvent.change(screen.getByDisplayValue("1080"), { target: { value: "640" } });
    expect(picture().actions[0]).toEqual({ resize: { width: 640 } });
    fireEvent.change(screen.getAllByLabelText("Fit")[0]!, { target: { value: "fill" } });
    expect(picture().actions[0]).toEqual({ resize: { width: 640, fit: "fill" } });
    // A different action starts as its own.
    fireEvent.change(screen.getAllByLabelText("Action")[1]!, { target: { value: "preset" } });
    expect(picture().actions[1]).toEqual({ preset: "instagram" });
    fireEvent.change(screen.getByLabelText("Platform"), { target: { value: "linkedin" } });
    expect(picture().actions[1]).toEqual({ preset: "linkedin" });
    fireEvent.click(screen.getByText("Add an action"));
    fireEvent.change(screen.getAllByLabelText("Action")[2]!, { target: { value: "compress" } });
    expect(picture().actions[2]).toEqual({ compress: "1 MB" });
    fireEvent.change(screen.getAllByLabelText("Action")[2]!, { target: { value: "info" } });
    expect(picture().actions[2]).toBe("info");
    fireEvent.click(screen.getAllByLabelText("Remove the action")[2]!);
    expect(picture().actions).toHaveLength(2);
    fireEvent.click(screen.getByText(/Keep its metadata/));
    expect(picture().keep_metadata).toBe(true);
  });

  it("a crop is a shape or a box, a convert to JPEG can say its quality", () => {
    let last: Record<string, unknown> = {};
    const start = { name: "p", picture: { file: "{{ value.photo }}", actions: [{ crop: { x: 0, y: 0, width: 10, height: 10 } }, { convert: "jpeg" }] } };
    render(<Card start={start} seen={(s) => (last = s)} />);
    const actions = () => (last.picture as { actions: unknown[] }).actions;
    fireEvent.change(screen.getAllByLabelText("Width")[0]!, { target: { value: "200" } });
    expect(actions()[0]).toEqual({ crop: { x: 0, y: 0, width: 200, height: 10 } });
    fireEvent.change(screen.getByPlaceholderText("90"), { target: { value: "75" } });
    expect(actions()[1]).toEqual({ convert: { format: "jpeg", quality: 75 } });
  });
});
