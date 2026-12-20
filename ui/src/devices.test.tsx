// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Devices on Device Connect in the builder, against a stand-in API: the device step lists the registry's devices,
// asks for the chosen function's parameters one by one and says when a function changes the device; the trigger
// writes its devices and events as lists.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { DeviceBody, DeviceTrigger, freshDevice } from "./StepsDevices";
import { KINDS, fresh } from "./Steps";

function stand_in(devices: unknown) {
  const sent: { route: string; body: unknown }[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    const route = `${init.method ?? "GET"} ${path}`;
    sent.push({ route, body: init.body ? JSON.parse(String(init.body)) : undefined });
    if (route === "POST /api/devices/discover") return new Response(JSON.stringify({ devices }), { status: 200 });
    return new Response(JSON.stringify([]), { status: 200 });
  });
  return sent;
}

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const ARM = {
  device_id: "arm-1",
  device_type: "robot_arm",
  location: "bench-2",
  online: true,
  description: "A six-axis arm",
  functions: [
    { name: "get_pose", description: "Where it is", parameters: {}, only_reads: true },
    {
      name: "move_to",
      description: "Move to a point",
      parameters: { type: "object", properties: { x: { type: "number" }, label: { type: "string" } }, required: ["x"] },
      only_reads: false,
    },
  ],
  events: ["moved"],
};

function Step(props: { seen: (f: Record<string, unknown>) => void }) {
  const [fields, setFields] = useState<Record<string, unknown>>({ credential: "lab-nats", device: "", function: "" });
  return (
    <DeviceBody
      fields={fields}
      set={(name, value) => {
        const next = { ...fields, [name]: value };
        setFields(next);
        props.seen(next);
      }}
    />
  );
}

describe("the device step", () => {
  it("is offered, and starts with tries, as a step that reaches outside", () => {
    expect(KINDS.some((k) => k.kind === "device_connect")).toBe(true);
    expect(freshDevice("d")).toEqual({ name: "d", device_connect: { credential: "", device: "", function: "" } });
    expect(fresh("device_connect", new Set()).retry).toEqual({ attempts: 3, wait: "5s" });
  });

  it("lists the registry's devices, and asks for the chosen function's parameters one by one", async () => {
    const sent = stand_in([ARM]);
    let last: Record<string, unknown> = {};
    render(<Step seen={(f) => (last = f)} />);
    fireEvent.click(screen.getByRole("button", { name: "List the devices" }));
    const device = await screen.findByRole("combobox", { name: "Device" });
    expect(sent.find((s) => s.route === "POST /api/devices/discover")?.body).toEqual({ credential: "lab-nats" });
    fireEvent.change(device, { target: { value: "arm-1" } });
    const fn = screen.getByRole("combobox", { name: "Function" });
    expect(screen.getByRole("option", { name: "get_pose (only reads)" })).toBeTruthy();
    fireEvent.change(fn, { target: { value: "move_to" } });
    expect(screen.getByText(/move_to changes the device: put an approval step before this one/)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("x"), { target: { value: "0.2" } });
    fireEvent.change(screen.getByLabelText("label (optional)"), { target: { value: "{{ value.label }}" } });
    expect(last).toEqual({
      credential: "lab-nats",
      device: "arm-1",
      function: "move_to",
      params: { x: 0.2, label: "{{ value.label }}" },
    });
  });

  it("takes a device and a function typed, where the registry lists none", async () => {
    stand_in([]);
    render(<Step seen={() => undefined} />);
    fireEvent.click(screen.getByRole("button", { name: "List the devices" }));
    expect(await screen.findByText(/The registry lists no devices/)).toBeTruthy();
    expect(screen.getByRole("textbox", { name: "Device" })).toBeTruthy();
  });
});

describe("the device trigger", () => {
  it("writes its devices and events as lists, and names the events the devices send", async () => {
    stand_in([ARM]);
    let last: Record<string, unknown> = {};
    function Trigger() {
      const [s, setS] = useState<Record<string, unknown>>({ credential: "lab-nats" });
      return (
        <DeviceTrigger
          settings={s}
          onChange={(next) => {
            setS(next);
            last = next;
          }}
        />
      );
    }
    render(<Trigger />);
    fireEvent.change(screen.getByLabelText("Devices (empty: every device)"), { target: { value: "incubator-*, freezer-1" } });
    fireEvent.change(screen.getByLabelText("Events (empty: every event)"), { target: { value: "temperature_alarm" } });
    expect(last).toEqual({ credential: "lab-nats", devices: ["incubator-*", "freezer-1"], events: ["temperature_alarm"] });
    fireEvent.change(screen.getByLabelText("Events (empty: every event)"), { target: { value: "" } });
    expect(last.events).toBeUndefined();
    fireEvent.click(screen.getByRole("button", { name: "List the devices" }));
    expect(await screen.findByText(/Events they send: moved/)).toBeTruthy();
  });
});
