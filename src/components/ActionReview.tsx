import { useEffect, useState } from "react";
import type { Action, Item, PreparedPlan, Update } from "../lib/types";
import {
  display,
  portable,
  shortcut,
  removalLabel,
  isContainer,
} from "../lib/items";
import { Dialog } from "./Controls";
import * as api from "../lib/api";
import "./PlanSheet.css";

function consequence(item: Item, action: Action) {
  const purge = action === "purge";
  if (action === "remove" || purge) {
    if (item.install_reason === "residual")
      return "The program has already been removed. This clears its remaining system settings.";
    if (shortcut(item))
      return "Only the menu shortcut moves to Trash. The program stays installed.";
    if (portable(item))
      return "The AppImage and its matching menu shortcuts move to Trash. Your settings stay on disk.";
    if (item.backend === "apt")
      return purge
        ? "Removes the app and its system settings."
        : "System settings are kept for a future reinstall.";
    if (item.backend === "snap")
      return item.toggle === "none"
        ? "You’ll lose the option to roll back to this copy."
        : purge
          ? "Deletes the app and its data without a backup."
          : "Snap will request a backup of the app’s data before removal.";
    if (isContainer(item))
      return item.is_running === null
        ? "Deletes the image from this computer."
        : purge
          ? "Deletes the container, its internal files and anonymous volumes."
          : "Deletes files inside the container. Mounted volumes are kept.";
    return "Scripts and projects using this tool may stop working.";
  }
  if (action === "update") return "Save your work and close the app first.";
  if (item.backend === "snap")
    return action === "enable"
      ? "You can open the app again."
      : "You won’t be able to open this app until you enable it again.";
  if (action === "start") return "Runs now. Startup preferences stay the same.";
  if (action === "stop")
    return item.name === "docker.service"
      ? "Running containers may stop. Save your work first."
      : "This may interrupt work that depends on it. Startup preferences stay the same.";
  if (isContainer(item))
    return action === "enable"
      ? "Sets the restart policy to restart unless manually stopped."
      : "Stops automatic restarts. The current session stays as it is.";
  return action === "enable"
    ? "Allows automatic startup. It won’t start immediately."
    : "Turns off automatic startup. Other services can still start it.";
}
export function ActionReview({
  item,
  action: initial,
  close,
  changed,
  update,
}: {
  item: Item;
  action: Action;
  close: () => void;
  changed: (message: string) => void;
  update?: Update;
}) {
  const [action, setAction] = useState<Action>(
    item.install_reason === "residual" ? "purge" : initial,
  );
  const [preview, setPreview] = useState<PreparedPlan>();
  const [error, setError] = useState("");
  const [running, setRunning] = useState(false);
  const [log, setLog] = useState<string[]>([]);
  const removing = action === "remove" || action === "purge";
  const label = removing
    ? removalLabel(item)
    : action.charAt(0).toUpperCase() + action.slice(1);
  const name = display(item);
  const title =
    item.install_reason === "residual"
      ? "Clear settings for " + name + "?"
      : shortcut(item)
        ? "Remove shortcut for " + name + "?"
        : label + " " + name + "?";
  useEffect(() => {
    let alive = true;
    let token: string | null = null;
    api
      .planAction(item.id, action)
      .then((result) => {
        token = result.id;
        if (alive) setPreview(result);
        else if (token) void api.cancelPlan(token);
      })
      .catch((e) => {
        if (alive) setError(String(e));
      });
    return () => {
      alive = false;
      if (token) void api.cancelPlan(token);
    };
  }, [item.id, action]);
  async function apply() {
    if (!preview?.id) return;
    setRunning(true);
    const off = api.onActionOutput((line) =>
      setLog((lines) => [...lines.slice(-75), line.text]),
    );
    try {
      const outcome = await api.execute(preview.id);
      if (outcome.succeeded)
        changed(
          name +
            " · " +
            (removing
              ? shortcut(item)
                ? "Shortcut removed"
                : "Removed"
              : (
                  {
                    start: "Started",
                    stop: "Stopped",
                    update: "Updated",
                    enable: "Enabled",
                    disable: "Disabled",
                    restart: "Restarted",
                  } as Record<string, string>
                )[action]),
        );
      else
        setError(
          outcome.exit_code === 126
            ? "Approval cancelled."
            : "The change didn’t finish. Check the details and scan again.",
        );
    } catch (e) {
      setError(String(e));
    } finally {
      off();
      setRunning(false);
    }
  }
  const plan = preview?.plan;
  const extra =
    item.backend === "apt"
      ? "Also delete system settings"
      : item.backend === "snap"
        ? "Skip the backup and delete app data"
        : "Also delete anonymous volumes";
  const blocked = error || plan?.blocked_reason;
  return (
    <Dialog label={title} close={close} busy={running}>
      <div className="sheet">
        <header className="sheet-header">
          <h2 className="sheet-title">
            {blocked ? "Change unavailable" : title}
          </h2>
        </header>
        <div className="sheet-body">
          {blocked ? (
            <p role="alert">{blocked}</p>
          ) : running ? (
            <p role="status">Applying changes…</p>
          ) : !plan ? (
            <p role="status">Checking what will change…</p>
          ) : (
            <>
              {action === "update" && update?.new_version && (
                <strong>
                  {update.current_version} → {update.new_version}
                </strong>
              )}
              <p>{consequence(item, action)}</p>
              {item.backend === "local" && (
                <div className="file-list selectable">
                  {plan.will_remove.map((path) => (
                    <p key={path}>{path}</p>
                  ))}
                </div>
              )}
              {removing &&
                item.install_reason !== "residual" &&
                preview?.options.purge && (
                  <label className="extra-option">
                    <input
                      type="checkbox"
                      checked={action === "purge"}
                      onChange={(e) => {
                        setPreview(undefined);
                        setAction(e.target.checked ? "purge" : "remove");
                      }}
                    />
                    {extra}
                  </label>
                )}
              {plan.will_install.length > 0 && (
                <p>Also installs {plan.will_install.join(", ")}</p>
              )}
              {plan.will_upgrade.length > 1 && (
                <p>Updates {plan.will_upgrade.join(", ")}</p>
              )}
              {plan.requires_root && (
                <small className="secondary">
                  Ubuntu may ask for your password.
                </small>
              )}
            </>
          )}
          {plan && (
            <details className="sheet-raw">
              <summary>Technical details</summary>
              <pre className="selectable">
                {plan.command.join(" ")}
                {"\n"}
                {log.length ? log.join("\n") : plan.raw_output}
              </pre>
            </details>
          )}
        </div>
        <footer className="sheet-footer">
          <button disabled={running} className="btn" onClick={close}>
            {blocked ? "Close" : "Cancel"}
          </button>
          {preview?.id && !blocked && (
            <button
              disabled={running}
              className={"btn " + (removing ? "btn-danger" : "btn-primary")}
              onClick={apply}
            >
              {running ? "Working…" : label}
            </button>
          )}
        </footer>
      </div>
    </Dialog>
  );
}
