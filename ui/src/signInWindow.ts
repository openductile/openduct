// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// Signing in at a service from a step's window, without leaving it: the service's sign-in opens in a window of its
// own, and the step's window waits for it. A service's sign-in pages may cut the tie between a window and the one
// that opened it (Google's do), so nothing here leans on it: the Credentials page the service sends the person back
// to says how it went to every window of the studio (a broadcast channel, marked in local storage as awaited), and
// closes itself; and the step's window also asks the studio, every two seconds, whether the credential now holds a
// sign-in - which alone is enough, should the word never come.

import { api, type CredentialSummary } from "./api";

const CHANNEL = "openduct-sign-in";
/** Set while a step's window waits for a sign-in: the Credentials page it ends on then knows it is that window. */
const AWAITED = "openduct-sign-in-awaited";
/** How long a step's window waits for a sign-in before it stops asking. */
const LONGEST_MS = 10 * 60 * 1000;

export type SignedIn = { ok: boolean; text: string };

/** Whether a credential holds a sign-in: a token a service gave. */
export function connected(c: CredentialSummary | undefined): boolean {
  return !!c && (c.fields.includes("refresh_token") || c.fields.includes("access_token"));
}

/** A sign-in window for the credential `name`, opened at once - while the click that asked for it still counts, so
 * the browser lets it open - and sent to the service's sign-in by `go` once its address is known; `done` says how it
 * went, `stop` gives up waiting, and `cancel` closes it when there is no address to send it to. */
export type SignInWindow = { go: (url: string) => void; cancel: () => void; stop: () => void; done: Promise<SignedIn> };

export function signInWindow(name: string): SignInWindow {
  const opened = window.open("about:blank", CHANNEL, "popup,width=560,height=720");
  let end: (said: SignedIn) => void = () => undefined;
  let wait = () => undefined as void;
  const done = new Promise<SignedIn>((resolve) => {
    let ended = false;
    let asking: ReturnType<typeof setInterval> | undefined;
    let channel: BroadcastChannel | null = null;
    end = (said) => {
      if (ended) return;
      ended = true;
      clearInterval(asking);
      channel?.close();
      localStorage.removeItem(AWAITED);
      resolve(said);
    };
    if (!opened) return end({ ok: false, text: "The browser blocked the sign-in window: allow pop-ups for this page, then connect again." });
    wait = () => {
      const before = Date.now();
      localStorage.setItem(AWAITED, JSON.stringify({ name, at: before }));
      channel = "BroadcastChannel" in window ? new BroadcastChannel(CHANNEL) : null;
      if (channel) channel.onmessage = (e: MessageEvent<SignedIn & { name?: string | null }>) => {
        if (!e.data?.name || e.data.name === name) end({ ok: !!e.data.ok, text: String(e.data.text ?? "") });
      };
      asking = setInterval(() => {
        if (Date.now() - before > LONGEST_MS) return end({ ok: false, text: "No sign-in came back in ten minutes: connect again." });
        api
          .credentials()
          .then((all) => {
            const c = all.find((x) => x.name === name);
            if (connected(c) && (c?.updated ?? 0) * 1000 >= before - 1000) end({ ok: true, text: `Connected: ${name}` });
          })
          .catch(() => undefined);
      }, 2000);
    };
  });
  return {
    go: (url) => {
      if (!opened) return;
      opened.location.href = url;
      wait();
    },
    cancel: () => {
      opened?.close();
      end({ ok: false, text: "" });
    },
    stop: () => end({ ok: false, text: "Stopped waiting for the sign-in." }),
    done,
  };
}

/** On the Credentials page, back from a service: when a step's window is waiting for this sign-in, it is told how it
 * went and this window closes. */
export function saidBack(back: SignedIn | null, name: string | null) {
  if (!back || !localStorage.getItem(AWAITED)) return;
  localStorage.removeItem(AWAITED);
  if ("BroadcastChannel" in window) {
    const channel = new BroadcastChannel(CHANNEL);
    channel.postMessage({ ...back, name });
    channel.close();
  }
  // Closed only when a script opened it; any other window stays as it is.
  setTimeout(() => window.close(), 300);
}
