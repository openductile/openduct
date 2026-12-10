// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// How a kind of credential is named: an app's sign-in by its app's name (HubSpot), never by its id (hubspot), on the
// Credentials page and among the kinds to choose from.

import { describe, expect, it } from "vitest";
import { kindLook } from "./credentialLook";

describe("a credential's kind", () => {
  it("is an app's sign-in, named by its app", () => {
    const look = kindLook("hubspot", "A private app's access token", "hubspot", "HubSpot");
    expect(look.name).toBe("HubSpot");
    expect(look.blurb).toBe("A private app's access token");
    expect(look.icon).toBe("hubspot");
  });

  it("is named by its id only when nothing names its app", () => {
    expect(kindLook("acme_key", "A key", null, null).name).toBe("acme_key");
    expect(kindLook("acme_key", "A key", null, "").name).toBe("acme_key");
  });

  it("of OpenDuct's own keeps its own name", () => {
    expect(kindLook("slack_webhook", undefined, "slack", "Slack").name).toBe("Slack webhook");
  });
});
