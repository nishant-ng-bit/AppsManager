/** IPC surface. The only place the frontend talks to Rust. */

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Action,
  ActionOutcome,
  BackendStatus,
  CleanerSummary,
  DevRuntimeInfo,
  OutputLine,
  PreparedPlan,
  RemovalOptions,
  Scan,
  Update,
} from "./types";

/**
 * Whether we are running inside the real application.
 *
 * When `npm run dev` is opened in an ordinary browser there is no Tauri runtime, so the
 * read-only calls below fall back to a fixture produced from this machine by
 * `cargo run -p appsmanager-core --example dump`. Developing the UI against two thousand
 * real package names and real sizes catches layout problems that invented rows hide, and it
 * means the frontend can be worked on without a 45-second Rust rebuild in the loop.
 *
 * Anything that changes the system has no fallback and reports plainly that it needs the real
 * app — a stub that pretended to succeed would be far worse than an error.
 */
export const IN_APP =
  import.meta.env.MODE !== "demo" && "__TAURI_INTERNALS__" in window;

const needsApp = (what: string) =>
  Promise.reject(
    new Error(`${what} needs the real application, not the browser preview.`),
  );

type PreviewScan = Scan & {
  updates?: Update[];
  runtimes?: DevRuntimeInfo[];
  cleaner?: CleanerSummary;
};
let fixture: Promise<PreviewScan> | null = null;

function loadFixture(): Promise<PreviewScan> {
  if (!fixture) {
    fixture = fetch("./fixture.json")
      .then((response) => {
        if (
          !response.ok ||
          !response.headers.get("content-type")?.includes("application/json")
        ) {
          throw new Error(
            "Preview data missing. Run npm run demo, then reload the page.",
          );
        }
        return response.json() as Promise<PreviewScan>;
      })
      .catch((error) => {
        fixture = null;
        throw error;
      });
  }
  return fixture;
}

/** Re-read the system. Slow — about two seconds on a machine with 2,500 items. */
export const scan = () => (IN_APP ? invoke<Scan>("scan") : loadFixture());

/** The last scan, or a fresh one if nothing has been scanned yet. */
export const cachedScan = () =>
  IN_APP ? invoke<Scan>("cached_scan") : loadFixture();

export const updates = () =>
  IN_APP
    ? invoke<[Update[], string[]]>("updates")
    : loadFixture().then<[Update[], string[]]>((s) => [s.updates ?? [], []]);

/** The removal choices for an item, before anything is simulated. */
export const removalOptions = (itemId: string) =>
  IN_APP
    ? invoke<RemovalOptions>("removal_options", { itemId })
    : needsApp("Reading removal options");

/**
 * Simulate an action and get the plan back with the safety gate already applied.
 *
 * Check `plan.blocked_reason` before offering to proceed. `id` is the token for
 * {@link execute}; it is null exactly when the plan was blocked.
 */
export const planAction = (itemId: string, action: Action) =>
  IN_APP
    ? invoke<PreparedPlan>("plan_action", { itemId, action })
    : needsApp("Simulating an action");

/**
 * Run a plan that {@link planAction} registered.
 *
 * Takes only the token — there is deliberately no way to pass a command from here. Output
 * arrives through {@link onActionOutput} while this promise is still pending.
 */
export const execute = (planId: string) =>
  IN_APP
    ? invoke<ActionOutcome>("execute", { planId })
    : needsApp("Running an action");

/** Discard a plan the user cancelled, so its token cannot be used later. */
export const cancelPlan = (planId: string) =>
  IN_APP ? invoke<void>("cancel_plan", { planId }) : Promise.resolve();

/** Subscribe to live output from a running action. Returns an unsubscribe function. */
export function onActionOutput(handler: (line: OutputLine) => void) {
  if (!IN_APP) return () => {};
  const pending = listen<OutputLine>("action-output", (e) =>
    handler(e.payload),
  );
  return () => {
    void pending.then((unlisten) => unlisten());
  };
}

/**
 * Backend availability, without waiting for a full scan — this is what lets a stopped
 * Docker daemon be reported immediately.
 */
export const backendStatus = () =>
  IN_APP
    ? invoke<BackendStatus[]>("backend_status")
    : loadFixture().then((s) => s.backends);

/** Get installed developer runtimes (Node, Python, Java/JDKs, Rust, Docker, etc.) */
export const getDevRuntimes = () =>
  IN_APP
    ? invoke<import("./types").DevRuntimeInfo[]>("get_dev_runtimes")
    : loadFixture().then((s) => s.runtimes ?? []);

/** Get safe storage cleaner categories and reclaimable sizes */
export const getCleanerSummary = () =>
  IN_APP
    ? invoke<import("./types").CleanerSummary>("get_cleaner_summary")
    : loadFixture().then(
        (s) =>
          s.cleaner ?? {
            categories: [],
            total_safe_bytes: 0,
          },
      );

/** Execute a quick clean category */
export const executeQuickClean = (categoryId: string) =>
  IN_APP
    ? invoke<ActionOutcome>("execute_quick_clean", { categoryId })
    : needsApp("Running cleaner");

export interface InstallPreview {
  name: string;
  filename: string;
  kind: "deb" | "AppImage";
  size: number;
  sha256: string;
  destination: string;
  replacing: boolean;
  current: string | null;
  version: string | null;
  dependencies: string[];
}
export const chooseInstaller = (itemId?: string) =>
  IN_APP
    ? invoke<[string, InstallPreview] | null>("choose_installer", {
        itemId: itemId ?? null,
      })
    : needsApp("Installing files");
export const installFile = (planId: string) =>
  IN_APP
    ? invoke<void>("install_file", { planId })
    : needsApp("Installing files");
export const refreshSources = () =>
  IN_APP
    ? invoke<void>("refresh_sources")
    : needsApp("Refreshing package sources");
