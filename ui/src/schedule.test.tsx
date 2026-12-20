// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A schedule's settings in the trigger's window, against a stand-in API: each form and what a person's clicks make
// of the settings, the next runs the studio works out, and its words when something is wrong.
// @vitest-environment jsdom

import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { useState } from "react";
import { PlannedLine, Schedule, shownTime } from "./Schedule";
import { formOf, scheduleLine, startForm, type ScheduleSettings } from "./scheduleWords";
import { triggerSummary } from "./flow/look";
import { triggerShape } from "./flow/Input";

type Answer = { status?: number; body: unknown };
type Asked = { schedule: ScheduleSettings; count: number; workflow?: string };

/** A fetch that answers `POST /api/schedule` with `answer`, and keeps what was asked. */
function standIn(answer: (asked: Asked) => Answer) {
  const asked: Asked[] = [];
  vi.stubGlobal("fetch", async (path: string, init: RequestInit = {}) => {
    if (path !== "/api/schedule" || init.method !== "POST") return new Response(JSON.stringify({ error: "no such request" }), { status: 404 });
    const body = JSON.parse(String(init.body)) as Asked;
    asked.push(body);
    const a = answer(body);
    return new Response(JSON.stringify(a.body), { status: a.status ?? 200 });
  });
  return asked;
}

/** The schedule's settings as a person changes them, each change kept. */
function Harness(props: { start: ScheduleSettings; seen: ScheduleSettings[]; workflow?: string }) {
  const [settings, setSettings] = useState(props.start);
  return (
    <Schedule
      settings={settings}
      workflow={props.workflow}
      onChange={(s) => {
        props.seen.push(s);
        setSettings(s);
      }}
    />
  );
}

const weekdays = {
  says: "every weekday at 08:30 (Europe/Berlin)",
  timezone: "Europe/Berlin",
  next: ["2026-11-30T07:30:00Z", "2026-12-01T07:30:00Z"],
  local: ["2026-11-30T08:30:00+01:00", "2026-12-01T08:30:00+01:00"],
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("a schedule", () => {
  it("runs on weekdays at a time in a time zone, and shows its next runs on that clock", async () => {
    const asked = standIn(() => ({ body: weekdays }));
    const seen: ScheduleSettings[] = [];
    render(<Harness start={{ every: "1h" }} seen={seen} />);
    const how = screen.getByRole("radiogroup", { name: "How often" });
    expect(within(how).getByRole("radio", { name: "Every so often" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(within(how).getByRole("radio", { name: "Weekdays" }));
    expect(seen.at(-1)).toEqual({ every: "weekday", at: "09:00" });
    fireEvent.change(screen.getByLabelText("Time"), { target: { value: "08:30" } });
    fireEvent.change(screen.getByLabelText("Time zone"), { target: { value: "Europe/Berlin" } });
    expect(seen.at(-1)).toEqual({ every: "weekday", at: "08:30", timezone: "Europe/Berlin" });
    expect(await screen.findByText("Mon 30 Nov 2026, 08:30")).toBeTruthy();
    expect(screen.getByText("Tue 1 Dec 2026, 08:30")).toBeTruthy();
    expect(screen.getByText(/Runs every weekday at 08:30 \(Europe\/Berlin\)/)).toBeTruthy();
    // The studio is asked about the settings as they are, once they stop changing.
    await waitFor(() => expect(asked.at(-1)).toEqual({ schedule: { every: "weekday", at: "08:30", timezone: "Europe/Berlin" }, count: 5 }));
  });

  it("chooses days of the week, dates of the month and several times", () => {
    standIn(() => ({ body: weekdays }));
    const seen: ScheduleSettings[] = [];
    render(<Harness start={{ every: "week", on: ["monday"], at: "09:00", timezone: "America/New_York" }} seen={seen} />);
    const days = screen.getByRole("group", { name: "Days" });
    expect(within(days).getByRole("checkbox", { name: "monday" }).getAttribute("aria-checked")).toBe("true");
    fireEvent.click(within(days).getByRole("checkbox", { name: "thursday" }));
    expect(seen.at(-1)?.on).toEqual(["monday", "thursday"]);
    fireEvent.click(within(days).getByRole("checkbox", { name: "monday" }));
    expect(seen.at(-1)?.on).toEqual(["thursday"]);
    fireEvent.click(screen.getByText("+ Add a time"));
    expect(seen.at(-1)?.at).toEqual(["09:00", "17:00"]);
    fireEvent.click(screen.getByLabelText("Remove time 1"));
    expect(seen.at(-1)?.at).toBe("17:00");
    // Monthly keeps the time and the time zone, and starts on the 1st.
    fireEvent.click(screen.getByRole("radio", { name: "Monthly" }));
    expect(seen.at(-1)).toEqual({ every: "month", on: [1], at: "17:00", timezone: "America/New_York" });
    const dates = screen.getByRole("group", { name: "Dates" });
    fireEvent.click(within(dates).getByRole("checkbox", { name: "the 15" }));
    fireEvent.click(within(dates).getByRole("checkbox", { name: "the last day" }));
    expect(seen.at(-1)?.on).toEqual([1, 15, "last"]);
  });

  it("runs every hour at a minute past it", () => {
    standIn(() => ({ body: weekdays }));
    const seen: ScheduleSettings[] = [];
    render(<Harness start={{ every: "15m" }} seen={seen} />);
    fireEvent.click(screen.getByRole("radio", { name: "Every hour" }));
    expect(seen.at(-1)).toEqual({ every: "hour", at: ":00" });
    fireEvent.change(screen.getByLabelText("Minutes past the hour"), { target: { value: "5" } });
    expect(seen.at(-1)).toEqual({ every: "hour", at: ":05" });
  });

  it("takes a cron expression, and says what is wrong with one in the studio's words", async () => {
    const wrong = 'schedule.cron: "0 9 * *" has 4 fields: a cron expression has 5 (minute hour day month weekday, as 0 9 * * 1-5) or 6 (with the second first)';
    standIn((asked) => (String(asked.schedule.cron).split(" ").length === 4 ? { status: 422, body: { error: wrong } } : { body: weekdays }));
    const seen: ScheduleSettings[] = [];
    render(<Harness start={{ every: "day", at: "09:00" }} seen={seen} />);
    fireEvent.click(screen.getByRole("radio", { name: "Cron" }));
    expect(seen.at(-1)).toEqual({ cron: "0 9 * * 1-5" });
    fireEvent.change(screen.getByLabelText("Cron expression"), { target: { value: "0 9 * *" } });
    expect(await screen.findByText(wrong)).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Cron expression"), { target: { value: "0 9 * * 1-5" } });
    expect(await screen.findByText("Mon 30 Nov 2026, 08:30")).toBeTruthy();
    expect(screen.queryByText(wrong)).toBeNull();
  });

  it("is said in a few words on the canvas", () => {
    expect(formOf({ every: "15m" })).toBe("interval");
    expect(formOf({ every: "Weekly" })).toBe("week");
    expect(formOf({ cron: "* * * * *" })).toBe("cron");
    expect(startForm("interval", { every: "day", at: "09:00", timezone: "Asia/Tokyo" })).toEqual({ every: "1h" });
    expect(startForm("day", { every: "week", on: ["monday"], at: ["07:00", "19:00"], timezone: "Asia/Tokyo" })).toEqual({
      every: "day",
      at: ["07:00", "19:00"],
      timezone: "Asia/Tokyo",
    });
    expect(scheduleLine({ every: "15m" })).toBe("every 15m");
    expect(scheduleLine({ every: "week", on: ["monday", "thu"], at: "08:00" })).toBe("Mon, Thu at 08:00");
    expect(scheduleLine({ every: "month", on: [1, "last"], at: "06:00", timezone: "UTC" })).toBe("monthly on 1, last at 06:00 (UTC)");
    expect(scheduleLine({ cron: "0 9 * * 1-5", timezone: "Europe/Paris" })).toBe("cron 0 9 * * 1-5 (Europe/Paris)");
    expect(triggerSummary({ schedule: { every: "weekday", at: "09:00", timezone: "Europe/Berlin" } }).line).toBe("weekdays at 09:00 (Europe/Berlin)");
    expect(triggerSummary({ schedule: { every: "1h" } }).line).toBe("every 1h");
    expect(shownTime("2026-11-30T09:00:00+01:00")).toBe("Mon 30 Nov 2026, 09:00");
    expect(shownTime("2026-11-30T09:00:30Z")).toBe("Mon 30 Nov 2026, 09:00:30");
  });
});

describe("give or take", () => {
  const planned = {
    says: "every weekday at 08:30 (Europe/Berlin), each run up to 15m after its time",
    timezone: "Europe/Berlin",
    next: ["2026-11-30T07:37:12Z", "2026-12-01T07:31:05Z"],
    local: ["2026-11-30T08:37:12+01:00", "2026-12-01T08:31:05+01:00"],
    due: ["2026-11-30T07:30:00Z", "2026-12-01T07:30:00Z"],
    due_local: ["2026-11-30T08:30:00+01:00", "2026-12-01T08:30:00+01:00"],
  };

  it("is set in plain words, and kept as the schedule changes", () => {
    standIn(() => ({ body: weekdays }));
    const seen: ScheduleSettings[] = [];
    render(<Harness start={{ every: "4h" }} seen={seen} />);
    const usual = screen.getByRole("group", { name: "Usual give or take" });
    expect(within(usual).getByText("None").className).toBe("here");
    fireEvent.click(within(usual).getByText("15m"));
    expect(seen.at(-1)).toEqual({ every: "4h", spread: "15m" });
    // Changing how often keeps it.
    fireEvent.click(within(screen.getByRole("group", { name: "Usual intervals" })).getByText("6h"));
    expect(seen.at(-1)).toEqual({ every: "6h", spread: "15m" });
    fireEvent.click(screen.getByRole("radio", { name: "Weekdays" }));
    expect(seen.at(-1)).toEqual({ every: "weekday", at: "09:00", spread: "15m" });
    fireEvent.change(screen.getByLabelText("Give or take"), { target: { value: "10m" } });
    expect(seen.at(-1)).toEqual({ every: "weekday", at: "09:00", spread: "10m" });
    fireEvent.click(within(usual).getByText("None"));
    expect(seen.at(-1)).toEqual({ every: "weekday", at: "09:00" });
    expect(screen.getByText(/never before it, and always in order/)).toBeTruthy();
  });

  it("shows the times planned for this workflow, each with the time it is due", async () => {
    const asked = standIn(() => ({ body: planned }));
    render(<Harness start={{ every: "weekday", at: "08:30", timezone: "Europe/Berlin", spread: "15m" }} seen={[]} workflow="daily-report" />);
    expect(await screen.findByText("Mon 30 Nov 2026, 08:37:12")).toBeTruthy();
    expect(screen.getAllByText(/- due 08:30/)).toHaveLength(2);
    expect(screen.getByText(/each run up to 15m after its time/)).toBeTruthy();
    await waitFor(() => expect(asked.at(-1)).toEqual({ schedule: { every: "weekday", at: "08:30", timezone: "Europe/Berlin", spread: "15m" }, count: 5, workflow: "daily-report" }));
  });

  it("is said on the canvas, offered to the steps, and shown in a run's record", () => {
    expect(scheduleLine({ every: "4h", spread: "15m" })).toBe("every 4h, up to 15m later");
    expect(scheduleLine({ every: "day", at: "09:30", spread: "10m", timezone: "UTC" })).toBe("every day at 09:30 (UTC), up to 10m later");
    expect(startForm("cron", { every: "1h", spread: "5m" })).toEqual({ cron: "0 9 * * 1-5", spread: "5m" });
    expect(triggerShape({ schedule: { every: "4h", spread: "15m" } }).planned_at).toBeTruthy();
    expect(triggerShape({ schedule: { every: "4h" } }).planned_at).toBeUndefined();
    const { container } = render(<PlannedLine trigger={{ trigger: "schedule", at: "2026-11-30T07:30:00Z", planned_at: "2026-11-30T07:37:12Z" }} />);
    expect(container.textContent).toMatch(/^Due .*; started at .*, the time its give or take planned\.$/);
    cleanup();
    expect(render(<PlannedLine trigger={{ trigger: "schedule", at: "2026-11-30T07:30:00Z" }} />).container.textContent).toBe("");
    expect(render(<PlannedLine trigger={{ trigger: "webhook", at: "2026-11-30T07:30:00Z" }} />).container.textContent).toBe("");
  });
});
