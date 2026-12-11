// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// `npm run dev` serves the page with live reloading and sends the API's requests to an `openduct start` on this
// machine, with the studio's other addresses: webhooks, chat and form pages, and the way back from an app sign-in
// (start OpenDuct with --studio-url http://127.0.0.1:5481 so vendors send people back here, signed in).
// `npm run build` writes dist/, which building OpenDuct puts inside the program.
const STUDIO = "http://127.0.0.1:5480";

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5481,
    proxy: Object.fromEntries(["/api", "/health", "/hooks", "/chat", "/forms", "/oauth"].map((p) => [p, STUDIO])),
  },
  build: { outDir: "dist", emptyOutDir: true, sourcemap: false },
});
