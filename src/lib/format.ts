/** Formatting helpers. Presentation only — no system knowledge belongs here. */

/**
 * Human-readable byte size.
 *
 * Decimal units, matching what package managers report and what disk manufacturers print,
 * so a number here can be compared against `apt`'s own output without a mental conversion.
 * One decimal place below 100, none above: `4.1 GB` is useful, `4.09 GB` is noise and
 * `412.7 MB` is false precision.
 */
export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined) return "—";
  if (bytes === 0) return "0 B";

  const units = ["B", "kB", "MB", "GB", "TB"];
  const exponent = Math.min(
    Math.floor(Math.log10(Math.abs(bytes)) / 3),
    units.length - 1,
  );
  const value = bytes / 1000 ** exponent;
  const decimals = exponent === 0 ? 0 : value < 100 ? 1 : 0;
  return `${value.toFixed(decimals)} ${units[exponent]}`;
}

/**
 * Coarse relative time, e.g. `4 minutes ago`, `8 months ago`.
 *
 * Intentionally imprecise. This is used for "last used" and "scanned", where the honest
 * resolution of the underlying data is a day at best — `atime` under `relatime` only
 * updates once every 24 hours — so anything finer would overstate what we know.
 */
export function formatRelative(unixSeconds: number | null | undefined): string {
  if (!unixSeconds) return "never";

  const seconds = Math.floor(Date.now() / 1000) - unixSeconds;
  if (seconds < 0) return "just now";

  const steps: [number, string][] = [
    [60, "second"],
    [60, "minute"],
    [24, "hour"],
    [7, "day"],
    [4.345, "week"],
    [12, "month"],
    [Number.POSITIVE_INFINITY, "year"],
  ];

  let value = seconds;
  for (const [divisor, unit] of steps) {
    if (value < divisor) {
      const n = Math.floor(value);
      if (unit === "second") return n < 10 ? "just now" : `${n} seconds ago`;
      return `${n} ${unit}${n === 1 ? "" : "s"} ago`;
    }
    value /= divisor;
  }
  return "a long time ago";
}

/** `1,983` — grouped so a four-digit count is readable at a glance. */
export function formatCount(n: number): string {
  return n.toLocaleString("en-US");
}
