// Copyright 2026 Ductile AI, Inc
// SPDX-License-Identifier: Apache-2.0

// A cURL command read into an HTTP step: its method, address, query, headers and body (JSON, a form, text, or a form
// with files), and its certificate, proxy and time limit. What a step should not hold - a password, a token - is left
// out and said, so it goes in a credential; so is what a step cannot take as it is (a file on the computer that ran
// curl, an option of curl's own).

/** The longest command read. */
const MAX_COMMAND = 100_000;

/** curl's options that take a value, by their long and short names. */
const WITH_VALUE = new Set([
  "-X", "--request", "-H", "--header", "-d", "--data", "--data-raw", "--data-binary", "--data-ascii", "--data-urlencode",
  "--json", "-F", "--form", "--form-string", "-u", "--user", "-x", "--proxy", "-A", "--user-agent", "-e", "--referer",
  "-b", "--cookie", "-m", "--max-time", "--url", "-o", "--output", "--connect-timeout", "--retry", "--retry-delay",
  "--retry-max-time", "-w", "--write-out", "--cacert", "--cert", "--key", "-E", "-c", "--cookie-jar", "--resolve",
  "--limit-rate", "-T", "--upload-file", "--proxy-user", "-U", "--oauth2-bearer", "-K", "--config", "--max-redirs",
]);

/** curl's options with no value that change nothing a step sends. */
const QUIET = new Set([
  "-s", "--silent", "-S", "--show-error", "-L", "--location", "-v", "--verbose", "-i", "--include", "--compressed",
  "-f", "--fail", "--fail-with-body", "-#", "--progress-bar", "-N", "--no-buffer", "--http1.1", "--http2", "-g", "--globoff",
  "-O", "--remote-name", "-j", "--junk-session-cookies", "-n", "--netrc", "--location-trusted", "-q",
]);

export type FromCurl = { fields: Record<string, unknown>; notes: string[] } | { error: string };

/** The words of a command as a shell reads them: quotes ('...', "...", $'...'), backslashes, lines joined. */
export function words(command: string): string[] | string {
  const out: string[] = [];
  let word: string | null = null;
  const text = command.replace(/\\\r?\n/g, " ");
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    if (/\s/.test(c)) {
      if (word !== null) out.push(word);
      word = null;
      continue;
    }
    word ??= "";
    if (c === "'") {
      const end = text.indexOf("'", i + 1);
      if (end < 0) return "a quote (') is not closed";
      word += text.slice(i + 1, end);
      i = end;
    } else if (c === "$" && text[i + 1] === "'") {
      let j = i + 2;
      for (; j < text.length && text[j] !== "'"; j++) {
        if (text[j] === "\\" && j + 1 < text.length) {
          const e = text[++j]!;
          word += ({ n: "\n", t: "\t", r: "\r" } as Record<string, string>)[e] ?? e;
        } else word += text[j];
      }
      if (j >= text.length) return "a quote ($') is not closed";
      i = j;
    } else if (c === '"') {
      let j = i + 1;
      for (; j < text.length && text[j] !== '"'; j++) {
        if (text[j] === "\\" && j + 1 < text.length && '"\\$`'.includes(text[j + 1]!)) word += text[++j];
        else word += text[j];
      }
      if (j >= text.length) return 'a quote (") is not closed';
      i = j;
    } else if (c === "\\" && i + 1 < text.length) {
      word += text[++i];
    } else {
      word += c;
    }
  }
  if (word !== null) out.push(word);
  return out;
}

/** Options as curl reads them: `-XPOST` and `-sSL` apart, `--name=value` apart. */
function options(args: string[]): { name: string; value?: string }[] | string {
  const out: { name: string; value?: string }[] = [];
  for (let i = 0; i < args.length; i++) {
    const a = args[i]!;
    const takeValue = (name: string, attached?: string) => {
      if (attached !== undefined && attached !== "") return out.push({ name, value: attached });
      if (i + 1 >= args.length) return `${name}: its value is missing`;
      out.push({ name, value: args[++i]! });
    };
    if (a.startsWith("--")) {
      const at = a.indexOf("=");
      const name = at > 0 ? a.slice(0, at) : a;
      if (WITH_VALUE.has(name)) {
        const wrong = takeValue(name, at > 0 ? a.slice(at + 1) : undefined);
        if (typeof wrong === "string") return wrong;
      } else out.push({ name });
    } else if (a.startsWith("-") && a.length > 1) {
      // Short ones together: each without a value, but the last may take one (-sX POST, -XPOST).
      for (let k = 1; k < a.length; k++) {
        const name = `-${a[k]}`;
        if (WITH_VALUE.has(name)) {
          const wrong = takeValue(name, a.slice(k + 1));
          if (typeof wrong === "string") return wrong;
          break;
        }
        out.push({ name });
      }
    } else {
      out.push({ name: "", value: a });
    }
  }
  return out;
}

/** `a=1&b=2` as its names and values, decoded; null when it is not one (or a name comes twice). */
function pairs(text: string): Record<string, string> | null {
  const out: Record<string, string> = {};
  if (!text) return out;
  for (const part of text.split("&")) {
    const at = part.indexOf("=");
    if (at <= 0) return null;
    try {
      const name = decodeURIComponent(part.slice(0, at).replace(/\+/g, " "));
      if (name in out) return null;
      out[name] = decodeURIComponent(part.slice(at + 1).replace(/\+/g, " "));
    } catch {
      return null;
    }
  }
  return out;
}

/** A cURL command as an HTTP step's fields, and what was left out of it; or why it cannot be read. */
export function fromCurl(command: string): FromCurl {
  if (command.length > MAX_COMMAND) return { error: "too long to read: at most 100,000 characters" };
  const all = words(command.trim());
  if (typeof all === "string") return { error: all };
  if (!all.length || !/(^|\/)curl(\.exe)?$/.test(all[0]!)) return { error: "a cURL command starts with curl" };
  const read = options(all.slice(1));
  if (typeof read === "string") return { error: read };

  const notes: string[] = [];
  const headers: [string, string][] = [];
  const data: string[] = [];
  const encoded: string[] = [];
  const multipart: Record<string, unknown> = {};
  let url = "";
  let method = "";
  let json: string | undefined;
  let get = false;
  let head = false;
  const fields: Record<string, unknown> = {};

  for (const { name, value = "" } of read) {
    switch (name) {
      case "":
      case "--url":
        if (url) notes.push(`Only the first address is used: ${value} was left out.`);
        else url = value;
        break;
      case "-X":
      case "--request":
        method = value.toUpperCase();
        break;
      case "-H":
      case "--header": {
        const at = value.indexOf(":");
        if (at > 0) headers.push([value.slice(0, at).trim(), value.slice(at + 1).trim()]);
        else notes.push(`The header ${value} has no value: left out.`);
        break;
      }
      case "-A":
      case "--user-agent":
        headers.push(["User-Agent", value]);
        break;
      case "-e":
      case "--referer":
        headers.push(["Referer", value]);
        break;
      case "-b":
      case "--cookie":
        if (value.includes("=")) headers.push(["Cookie", value]);
        else notes.push("Cookies from a file are left out.");
        break;
      case "-d":
      case "--data":
      case "--data-raw":
      case "--data-binary":
      case "--data-ascii":
        if (value.startsWith("@") && name !== "--data-raw") notes.push(`The body from the file ${value.slice(1)} is left out: choose a step's file as the body.`);
        else data.push(value);
        break;
      case "--data-urlencode":
        encoded.push(value);
        break;
      case "--json":
        json = (json ?? "") + value;
        break;
      case "-F":
      case "--form":
      case "--form-string": {
        const at = value.indexOf("=");
        if (at <= 0) {
          notes.push(`The form field ${value} has no value: left out.`);
          break;
        }
        const field = value.slice(0, at);
        const given = value.slice(at + 1);
        if (name !== "--form-string" && (given.startsWith("@") || given.startsWith("<"))) {
          multipart[field] = { file: "" };
          notes.push(`${field} sends a file of the computer that ran curl (${given.slice(1).split(";")[0]}): choose a step's file for it.`);
        } else multipart[field] = given;
        break;
      }
      case "-u":
      case "--user":
        notes.push("The user name and password are left out: keep them as a credential (a user name and password) and choose it.");
        break;
      case "--oauth2-bearer":
        notes.push("The token is left out: keep it as a credential (a bearer token) and choose it.");
        break;
      case "-k":
      case "--insecure":
        fields.certificate = "unchecked";
        notes.push("The server's certificate is taken unchecked, as -k asked: keep that for a device or a test server of your own.");
        break;
      case "-x":
      case "--proxy":
        if (/^https?:\/\/[^@/]+@/.test(value)) notes.push("The proxy's user name and password are left out: give the proxy a credential (a user name and password).");
        fields.proxy = value.replace(/^(https?:\/\/)[^@/]+@/, "$1");
        break;
      case "-m":
      case "--max-time": {
        const seconds = Math.ceil(Number(value));
        if (seconds > 0 && seconds <= 300) fields.timeout = `${seconds}s`;
        else notes.push(`The time limit ${value} is left out: a step waits 30s unless it says, at most 5m.`);
        break;
      }
      case "-G":
      case "--get":
        get = true;
        break;
      case "-I":
      case "--head":
        head = true;
        break;
      default:
        if (QUIET.has(name)) break;
        notes.push(`${name} is left out: it is curl's own.`);
    }
  }
  if (!url) return { error: "the command names no address" };
  if (!/^[a-z]+:\/\//i.test(url)) url = `https://${url}`;

  // What a step should not hold: the sign-in.
  const kept = headers.filter(([k, v]) => {
    if (k.toLowerCase() !== "authorization") return true;
    const how = v.split(" ")[0]!.toLowerCase();
    notes.push(
      how === "bearer"
        ? "The Authorization header is left out: keep its token as a credential (a bearer token) and choose it."
        : how === "basic"
          ? "The Authorization header is left out: keep its user name and password as a credential and choose it."
          : "The Authorization header is left out: keep it as a credential (a header) and choose it.",
    );
    return false;
  });
  const type = kept.find(([k]) => k.toLowerCase() === "content-type")?.[1].toLowerCase() ?? "";
  const withoutType = () => kept.filter(([k]) => k.toLowerCase() !== "content-type");

  let body = data.join("&");
  for (const e of encoded) {
    // --data-urlencode name=value: the value encoded; =value and value alone, the whole.
    const at = e.indexOf("=");
    const part = at < 0 ? encodeURIComponent(e) : at === 0 ? encodeURIComponent(e.slice(1)) : `${e.slice(0, at)}=${encodeURIComponent(e.slice(at + 1))}`;
    body = body ? `${body}&${part}` : part;
  }
  const hasBody = body !== "" || json !== undefined || Object.keys(multipart).length > 0;
  method ||= head ? "HEAD" : hasBody && !get ? "POST" : "GET";

  // The address's query as the step's own, when each name comes once.
  let query: Record<string, string> = {};
  const q = url.indexOf("?");
  if (q >= 0) {
    const parsed = pairs(url.slice(q + 1).split("#")[0]!);
    if (parsed) {
      query = parsed;
      url = url.slice(0, q);
    }
  }
  let headersOut = kept;
  if (get && body) {
    const parsed = pairs(body);
    if (parsed) Object.assign(query, parsed);
    else url += (url.includes("?") ? "&" : "?") + body;
  } else if (json !== undefined || (type.includes("json") && body)) {
    const text = json ?? body;
    try {
      fields.json = JSON.parse(text);
      headersOut = withoutType();
    } catch {
      fields.body = text;
      if (json !== undefined && !type) headersOut = [...kept, ["Content-Type", "application/json"]];
      notes.push("The body is not JSON as it stands: kept as text.");
    }
  } else if (Object.keys(multipart).length) {
    fields.multipart = multipart;
    headersOut = withoutType();
    if (body) notes.push("A form with files and a body together: the body is left out.");
  } else if (body) {
    const parsed = !type || type.startsWith("application/x-www-form-urlencoded") ? pairs(body) : null;
    if (parsed) {
      fields.form = parsed;
      headersOut = withoutType();
    } else {
      fields.body = body;
      if (!type) headersOut = [...kept, ["Content-Type", "application/x-www-form-urlencoded"]];
    }
  }
  const out: Record<string, unknown> = { method, url };
  if (Object.keys(query).length) out.query = query;
  if (headersOut.length) out.headers = Object.fromEntries(headersOut);
  return { fields: { ...out, ...fields }, notes };
}

/** The HTTP step's settings that describe its request: what an imported command replaces. */
export const REQUEST_FIELDS = ["method", "url", "headers", "query", "json", "body", "form", "file", "multipart", "certificate", "proxy", "timeout"];
