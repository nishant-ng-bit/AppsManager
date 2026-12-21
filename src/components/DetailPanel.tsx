import { useState } from "react";
import type { Action, Item, Update } from "../lib/types";
import { formatBytes, formatRelative } from "../lib/format";
import {
  canUpdate,
  serviceState,
  display,
  explanation,
  isContainer,
  isRuntimeItem,
  locked,
  removable,
  removalLabel,
  source,
  supportsFile,
  type InstallFile,
} from "../lib/items";
import { ActionReview } from "./ActionReview";
import { AppIcon } from "./AppIcon";
import { Icon, Dialog } from "./Controls";
import "./DetailPanel.css";

export function DetailPanel({
  item: i,
  update,
  onClose,
  onChanged,
  install,
  initial,
}: {
  item: Item;
  update?: Update;
  initial?: Action;
  onClose: () => void;
  onChanged: (message: string) => void;
  install: InstallFile;
}) {
  const [action, setAction] = useState(initial);
  const name = display(i);
  const note = explanation(i);
  const runtime = isRuntimeItem(i);
  const uptime = i.usage.uptime_secs;
  const running = i.is_running;
  const enabled = i.is_enabled;
  const appToggle = i.backend === "snap";
  const review = action && (
    <ActionReview
      item={i}
      action={action}
      update={update}
      close={initial ? onClose : () => setAction(undefined)}
      changed={onChanged}
    />
  );
  if (initial) return review;
  return (
    <Dialog label={"Details for " + name} drawer close={onClose}>
      <aside className="detail">
        <header className="detail-header">
          {runtime ? (
            <span className="service-icon">
              <Icon name={isContainer(i) ? "box" : "service"} size={23} />
            </span>
          ) : (
            <AppIcon icon={i.icon} name={name} size={46} />
          )}
          <div className="detail-heading">
            <h2 className="selectable">{name}</h2>
            <span className="secondary">{source(i)}</span>
          </div>
          <button aria-label="Close" className="btn icon-btn" onClick={onClose}>
            <Icon name="close" size={20} />
          </button>
        </header>
        <div className="detail-body">
          {i.toggle !== "none" && (
            <div className="switches">
              {running !== null && (
                <div>
                  <span className={"state " + (running ? "on" : "")}>
                    {serviceState(i)}
                  </span>
                  {!locked(i) && (
                    <button
                      className="btn"
                      onClick={() => setAction(running ? "stop" : "start")}
                    >
                      {running ? "Stop" : "Start"}
                    </button>
                  )}
                </div>
              )}
              {enabled !== null && i.toggle !== "start_stop" && (
                <div>
                  <span>
                    {appToggle
                      ? "App enabled"
                      : isContainer(i)
                        ? "Auto-restart"
                        : i.id.startsWith("systemd:user:")
                          ? "Start at sign-in"
                          : "Start at boot"}
                  </span>
                  {locked(i) ? (
                    <span>{enabled ? "On" : "Off"}</span>
                  ) : (
                    <button
                      className="switch"
                      role="switch"
                      aria-checked={enabled}
                      aria-label={
                        appToggle ? "App enabled" : "Automatic startup"
                      }
                      onClick={() => setAction(enabled ? "disable" : "enable")}
                    >
                      <span />
                    </button>
                  )}
                </div>
              )}
            </div>
          )}
          {note && (
            <p className="notice">
              {locked(i) && <Icon name="lock" />}
              {note}
            </p>
          )}
          <dl className="facts">
            {i.version && (
              <>
                <dt>{runtime ? "Image" : "Version"}</dt>
                <dd>{i.version}</dd>
              </>
            )}
            {i.size_bytes != null && (
              <>
                <dt>Size</dt>
                <dd>{formatBytes(i.size_bytes)}</dd>
              </>
            )}
            {i.is_application && (
              <>
                <dt>Last activity</dt>
                <dd>
                  {i.usage.last_used
                    ? formatRelative(i.usage.last_used)
                    : "No record"}
                </dd>
              </>
            )}
            {uptime != null && (
              <>
                <dt>Uptime</dt>
                <dd>
                  {uptime < 60
                    ? "Under a minute"
                    : Math.floor(uptime / 60) + " min"}
                </dd>
              </>
            )}
          </dl>
          {canUpdate(i, update) && (
            <button
              className="btn btn-primary"
              onClick={() => setAction("update")}
            >
              <Icon name="update" />
              Update{update?.new_version ? " to " + update.new_version : ""}
            </button>
          )}
          {update && !canUpdate(i, update) && (
            <p>Use Ubuntu Software Updater for this update.</p>
          )}
          {supportsFile(i) && (
            <button className="btn" onClick={() => install(i)}>
              <Icon name="box" />
              Update from {i.backend === "apt" ? ".deb" : "AppImage"}
            </button>
          )}
          <details className="more">
            <summary>More details</summary>
            <div className="selectable">
              <code>{i.name}</code>
              {i.summary && i.summary !== name && <p>{i.summary}</p>}
              {i.usage.installed_at && (
                <p>
                  Installed or updated {formatRelative(i.usage.installed_at)}
                </p>
              )}
              {i.usage.source && <p>Activity source · {i.usage.source}</p>}
              {i.usage.documents_opened != null && (
                <p>Documents opened · {i.usage.documents_opened}</p>
              )}
              {i.usage.restarts != null && <p>Restarts · {i.usage.restarts}</p>}
              {i.safety.reasons.map((r) => (
                <p key={r}>{r}</p>
              ))}
              {!!i.required_by.length && (
                <details>
                  <summary>Needed by ({i.required_by.length})</summary>
                  {i.required_by.join(", ")}
                </details>
              )}
              {!!i.depends_on.length && (
                <details>
                  <summary>Uses ({i.depends_on.length})</summary>
                  {i.depends_on.join(", ")}
                </details>
              )}
            </div>
          </details>
        </div>
        {removable(i) && (
          <footer className="detail-footer">
            <button
              className="btn btn-danger"
              onClick={() => setAction("remove")}
            >
              <Icon name="trash" />
              {removalLabel(i)}
            </button>
          </footer>
        )}
        {review}
      </aside>
    </Dialog>
  );
}
