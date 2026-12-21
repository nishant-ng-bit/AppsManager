/**
 * Mirror of the Rust types in `core/src/model.rs`.
 *
 * Hand-written rather than generated. The model is small and stable, and a generator would
 * be a build-step dependency for the sake of about eighty lines. The trade is that these
 * must be kept in step by hand — `serde` renames are noted against each type so the
 * mapping is checkable by reading.
 */

/** `#[serde(rename_all = "lowercase")]` on `BackendId`. */
export type BackendId =
  | "apt"
  | "dnf"
  | "pacman"
  | "flatpak"
  | "snap"
  | "local"
  | "pnpm"
  | "npm"
  | "pipx"
  | "cargo"
  | "gem"
  | "docker"
  | "podman"
  | "systemd";

/** `#[serde(rename_all = "lowercase")]` on `SafetyTier`. */
export type SafetyTier = "safe" | "risky" | "protected";

export interface Safety {
  tier: SafetyTier;
  /** Two or three words naming why, for table cells and grouping. */
  headline: string;
  /** User-facing sentences, already written for display — not debug output. */
  reasons: string[];
}

/** `#[serde(rename_all = "snake_case")]` on `ToggleKind`. */
export type ToggleKind = "none" | "start_stop" | "enable_disable" | "both";

/**
 * `#[serde(tag = "state", rename_all = "snake_case")]` on `BackendHealth`, so each variant
 * arrives as an object with a `state` discriminant.
 */
export type BackendHealth =
  | { state: "ready" }
  | { state: "absent" }
  | { state: "daemon_stopped"; detail: string; fix_unit: string | null }
  | { state: "needs_permission"; detail: string }
  | { state: "error"; detail: string };

export type InstallReason = "manual" | "auto" | "residual" | "unknown";

export interface Usage {
  /** Unix seconds. */
  last_used: number | null;
  installed_at: number | null;
  score: number | null;
  documents_opened: number | null;
  uptime_secs: number | null;
  restarts: number | null;
  is_favourite: boolean;
  /** Where `last_used` came from, so the UI can qualify its confidence. */
  source: string | null;
}

export interface Item {
  id: string;
  backend: BackendId;
  name: string;
  display_name: string | null;
  version: string | null;
  summary: string | null;
  size_bytes: number | null;
  install_reason: InstallReason;
  safety: Safety;
  toggle: ToggleKind;
  is_running: boolean | null;
  is_enabled: boolean | null;
  usage: Usage;
  depends_on: string[];
  required_by: string[];
  is_application: boolean;
  icon?: string | null;
  category?: string | null;
}

export interface DevRuntimeInfo {
  id: string;
  name: string;
  category: string;
  version: string;
  path: string;
  status: string;
  description: string;
  extra_versions: string[];
}

export interface CleanCategory {
  id: string;
  title: string;
  description: string;
  size_bytes: number;
  safe_to_clean: boolean;
  command: string[];
  requires_root: boolean;
}

export interface CleanerSummary {
  categories: CleanCategory[];
  total_safe_bytes: number;
}

export interface Update {
  item_id: string;
  backend: BackendId;
  name: string;
  current_version: string;
  new_version: string;
  download_bytes: number | null;
  tier: SafetyTier;
  /** Kernels, bootloaders and drivers: wanted, but never bundled into a bulk update. */
  needs_attention: boolean;
  is_security: boolean;
}

/** `#[serde(rename_all = "snake_case")]` on `Action`. */
export type Action =
  | "remove"
  | "purge"
  | "update"
  | "start"
  | "stop"
  | "restart"
  | "enable"
  | "disable";

export interface ActionPlan {
  action: Action;
  backend: BackendId;
  target: string;
  will_remove: string[];
  will_install: string[];
  will_upgrade: string[];
  disk_delta_bytes: number | null;
  download_bytes: number | null;
  /** Non-empty means the gate refused this plan. */
  protected_casualties: string[];
  blocked_reason: string | null;
  command: string[];
  requires_root: boolean;
  raw_output: string;
}

export interface BackendStatus {
  id: BackendId;
  label: string;
  health: BackendHealth;
  item_count: number;
}

export interface Scan {
  items: Item[];
  backends: BackendStatus[];
  /** Unix seconds, so the UI can say how stale the data is instead of implying it is live. */
  scanned_at: number;
}

/** One way of removing something, in the terms its own ecosystem uses. */
export interface RemovalOption {
  action: Action;
  label: string;
  detail: string;
}

export interface RemovalOptions {
  keep: RemovalOption;
  /** Absent when the backend draws no data distinction — the UI must not invent one. */
  purge: RemovalOption | null;
  /** What neither choice touches, stated so "remove everything" is not over-read. */
  untouched: string | null;
}

/**
 * A simulated plan plus the token needed to run it.
 *
 * `id` is null when the gate blocked the plan, which is why there is nothing to run. The
 * frontend never holds a command it can execute — only this token.
 */
export interface PreparedPlan {
  id: string | null;
  plan: ActionPlan;
  options: RemovalOptions;
}

/** A line of live output from a running action. */
export interface OutputLine {
  stream: "stdout" | "stderr" | "meta";
  text: string;
}

export interface ActionOutcome {
  exit_code: number;
  succeeded: boolean;
}
