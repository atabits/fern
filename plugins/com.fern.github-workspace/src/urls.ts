import type { FernHost } from "./types.ts";

export const MAX_EXTERNAL_URL_LEN = 2048;

function utf8ByteLength(str: string): number {
  let bytes = 0;
  for (let i = 0; i < str.length; i += 1) {
    const code = str.charCodeAt(i);
    if (code <= 0x7f) {
      bytes += 1;
    } else if (code <= 0x7ff) {
      bytes += 2;
    } else if (code >= 0xd800 && code <= 0xdbff) {
      // Surrogate pair encodes a 4-byte UTF-8 scalar value.
      const next = i + 1 < str.length ? str.charCodeAt(i + 1) : 0;
      if (next >= 0xdc00 && next <= 0xdfff) {
        bytes += 4;
        i += 1;
      } else {
        return Number.POSITIVE_INFINITY;
      }
    } else if (code >= 0xdc00 && code <= 0xdfff) {
      // Unpaired low surrogate.
      return Number.POSITIVE_INFINITY;
    } else {
      bytes += 3;
    }
  }
  return bytes;
}

function hasDisallowedUrlChar(url: string): boolean {
  for (let i = 0; i < url.length; i += 1) {
    const code = url.charCodeAt(i);
    // Reject ASCII control characters, space, DEL, C1 controls (0x80..=0x9f),
    // Unicode line/bidi/BOM controls, and characters rejected by RFC 3986 / ureq::http::Uri.
    if (
      code <= 0x20 ||
      (code >= 0x7f && code <= 0x9f) ||
      code === 0x22 || // "
      code === 0x3c || // <
      code === 0x3e || // >
      code === 0x5c || // \
      code === 0x60 || // `
      code === 0x7b || // {
      code === 0x7d || // }
      code === 0x2028 ||
      code === 0x2029 ||
      (code >= 0x202a && code <= 0x202e) ||
      (code >= 0x2066 && code <= 0x2069) ||
      code === 0xfeff
    ) {
      return true;
    }
  }
  return false;
}

function isValidHostname(host: string): boolean {
  if (!host || host.length > 253 || host.startsWith(".") || host.endsWith(".") || host.includes("..")) {
    return false;
  }
  const labels = host.split(".");
  for (const label of labels) {
    if (!/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/i.test(label)) {
      return false;
    }
  }
  return true;
}

/**
 * Validates that `raw` is a safe `https://github.com` (or `*.github.com`) URL without
 * userinfo, port overrides, whitespace, or control characters.
 */
export function isAllowedGitHubUrl(raw: string | null | undefined): boolean {
  if (typeof raw !== "string") return false;
  const url = raw.trim();
  if (!url || utf8ByteLength(url) > MAX_EXTERNAL_URL_LEN || hasDisallowedUrlChar(url)) {
    return false;
  }
  const match = /^https:\/\/([^/?#\\]+)(?:[/?#]|$)/i.exec(url);
  if (!match) return false;
  const authority = match[1];
  if (authority.includes("@") || authority.includes(":")) {
    return false;
  }
  const host = authority.toLowerCase();
  if (!isValidHostname(host)) {
    return false;
  }
  return host === "github.com" || host.endsWith(".github.com");
}

/**
 * Validates that `raw` is a safe `https://` or `http://` external URL (e.g. third-party CI
 * status links) without control characters, whitespace, userinfo spoofing, or overlong length.
 */
export function isSafeHttpUrl(raw: string | null | undefined): boolean {
  if (typeof raw !== "string") return false;
  const url = raw.trim();
  if (!url || utf8ByteLength(url) > MAX_EXTERNAL_URL_LEN || hasDisallowedUrlChar(url)) {
    return false;
  }
  const match = /^https?:\/\/([^/?#\\]+)(?:[/?#]|$)/i.exec(url);
  if (!match) return false;
  const authority = match[1];
  if (authority.includes("@")) {
    return false;
  }
  const colonIdx = authority.indexOf(":");
  if (colonIdx >= 0) {
    // Reject multiple colons (malformed authority) and validate numeric port 1..=65535.
    if (authority.indexOf(":", colonIdx + 1) >= 0) {
      return false;
    }
    const host = authority.slice(0, colonIdx);
    const portStr = authority.slice(colonIdx + 1);
    if (!isValidHostname(host) || !/^\d{1,5}$/.test(portStr)) {
      return false;
    }
    const port = Number(portStr);
    return Number.isInteger(port) && port >= 1 && port <= 65535;
  }
  return isValidHostname(authority);
}

/**
 * Validates an external URL and opens it via `host.system.openExternal`, catching any host-side
 * error (such as URI parser rejection or rate limits) and surfacing a warning toast instead of
 * throwing an uncaught QuickJS exception.
 */
export function safeOpenExternal(
  host: Pick<FernHost, "system" | "ui">,
  rawUrl: string | null | undefined,
  options: { githubOnly?: boolean } = {},
): boolean {
  const url = typeof rawUrl === "string" ? rawUrl.trim() : "";
  const githubOnly = Boolean(options.githubOnly);
  const valid = githubOnly ? isAllowedGitHubUrl(url) : isSafeHttpUrl(url);
  if (!valid) {
    host.ui.toast(
      githubOnly
        ? "Only valid https://github.com URLs can be opened"
        : "Cannot open invalid external URL",
      "warning",
    );
    return false;
  }
  try {
    host.system.openExternal(url);
    return true;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    console.warn("Failed to open external URL:", msg);
    host.ui.toast(`Could not open external URL: ${msg}`, "warning");
    return false;
  }
}
