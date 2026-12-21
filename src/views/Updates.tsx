import type { Item, Update } from "../lib/types";
import {
  canUpdate,
  display,
  portable,
  type SelectItem,
  type InstallFile,
} from "../lib/items";
import { AppIcon } from "../components/AppIcon";
import { useState } from "react";
import { IN_APP, refreshSources } from "../lib/api";
import { Dialog, Icon } from "../components/Controls";
import "./Updates.css";
export function Updates({
  updates,
  items,
  onSelect,
  install,
  error,
  refresh,
  scanning,
}: {
  updates: Update[] | null;
  items: Item[];
  onSelect: SelectItem;
  install: InstallFile;
  error: string;
  refresh: () => void;
  scanning: boolean;
}) {
  const [checking, setChecking] = useState(false);
  const [confirm, setConfirm] = useState(false);
  const [failure, setFailure] = useState("");
  function close() {
    setConfirm(false);
    setFailure("");
  }
  async function check() {
    setChecking(true);
    try {
      await refreshSources();
      close();
      window.setTimeout(refresh, 60);
    } catch (e) {
      setFailure(String(e));
    } finally {
      setChecking(false);
    }
  }
  const byId = new Map(items.map((i) => [i.id, i]));
  const apps =
    updates?.filter((u) => byId.get(u.item_id)?.is_application) ?? [];
  const others =
    updates?.filter((u) => !byId.get(u.item_id)?.is_application) ?? [];
  const images = items.filter(portable);
  function row(u: Update) {
    const i = byId.get(u.item_id);
    if (!i) return null;
    const label = display(i);
    const allowed = IN_APP && canUpdate(i, u);
    return (
      <button
        key={i.id}
        className="entry"
        onClick={() => onSelect(i, allowed ? "update" : undefined)}
      >
        <AppIcon icon={i.icon} name={label} size={32} />
        <span className="entry-title truncate">{label}</span>
        <span className="entry-value truncate">
          {u.current_version} → {u.new_version || "New version"}
        </span>
        <span className="action-link">{allowed ? "Update" : "Details"}</span>
      </button>
    );
  }
  return (
    <div className="view">
      <header className="view-header">
        <h1 className="view-title">Updates</h1>
        {IN_APP && (
          <button
            className="btn"
            disabled={scanning || updates === null}
            onClick={() => setConfirm(true)}
          >
            <Icon name="refresh" />
            {scanning ? "Checking…" : "Check online"}
          </button>
        )}
      </header>
      {confirm && (
        <Dialog busy={checking} label="Check online" close={close}>
          <div className="sheet">
            <header className="sheet-header">
              <h2 className="sheet-title">
                {checking ? "Refreshing…" : "Check online"}
              </h2>
            </header>
            <p className="sheet-body">
              {failure ||
                "Ubuntu will refresh its list of available versions. This needs administrator approval. No apps will be installed."}
            </p>
            {!checking && (
              <footer className="sheet-footer">
                <button className="btn" onClick={close}>
                  {failure ? "Close" : "Cancel"}
                </button>
                {!failure && (
                  <button className="btn btn-primary" onClick={check}>
                    Refresh
                  </button>
                )}
              </footer>
            )}
          </div>
        </Dialog>
      )}
      <div className="view-body">
        {error && <p className="notice">{error}</p>}
        {updates === null ? (
          <p className="empty">Checking for updates…</p>
        ) : (
          <>
            {apps.length ? (
              <div className="inventory">{apps.map(row)}</div>
            ) : (
              <p className="no-updates">
                {error ? "Some checks failed." : "No app updates found."}
              </p>
            )}
            <p className="source-note">
              Checks Ubuntu’s saved package list and Snap.
            </p>
            {others.length > 0 && (
              <details className="more">
                <summary>System packages ({others.length})</summary>
                <div className="inventory">{others.map(row)}</div>
              </details>
            )}
          </>
        )}
        {IN_APP && (
          <>
            {" "}
            <h2 className="group-label">Update from a file</h2>
            <div className="inventory">
              {images.map((i) => (
                <button key={i.id} className="entry" onClick={() => install(i)}>
                  <AppIcon name={display(i)} icon={i.icon} size={32} />
                  <span className="entry-title truncate">{display(i)}</span>
                  <span className="tag">AppImage</span>
                  <span className="action-link">Choose file</span>
                </button>
              ))}
              <button className="entry" onClick={() => install()}>
                <Icon name="plus" />
                <span>Choose a .deb or AppImage</span>
              </button>
            </div>
          </>
        )}
      </div>
    </div>
  );
}
