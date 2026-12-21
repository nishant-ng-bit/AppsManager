import { useState } from "react";
import * as api from "../lib/api";
import { Dialog, Icon } from "./Controls";
import { formatBytes } from "../lib/format";
import type { Item } from "../lib/types";

export function useInstaller(changed: (message: string) => void) {
  const [plan, setPlan] = useState<[string, api.InstallPreview] | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  async function choose(item?: Item) {
    setError("");
    setBusy("Choose a file to review…");
    try {
      setPlan(await api.chooseInstaller(item?.id));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
    }
  }
  function close() {
    if (plan) void api.cancelPlan(plan[0]);
    setPlan(null);
    setError("");
  }
  async function apply() {
    if (!plan) return;
    const [token, p] = plan;
    setBusy(p.replacing ? "Updating…" : "Installing…");
    try {
      await api.installFile(token);
      changed(p.name + (p.replacing ? " updated" : " installed"));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy("");
      setPlan(null);
    }
  }
  const p = plan?.[1];
  const deb = p?.kind === "deb";
  const verb = p?.replacing ? (deb ? "Update" : "Replace") : "Install";
  const title = error
    ? "Couldn’t install"
    : p
      ? verb + " " + p.name + "?"
      : "Install file";
  const dialog =
    p || busy || error ? (
      <Dialog label={title} busy={!!busy} close={close}>
        <div className="sheet">
          <header className="sheet-header">
            <h2 className="sheet-title">{title}</h2>
          </header>
          <div className="sheet-body">
            {busy ? (
              <p role="status">{busy}</p>
            ) : error ? (
              <p role="alert">{error}</p>
            ) : (
              p && (
                <>
                  <div className="file">
                    <Icon name="box" size={24} />
                    <div>
                      <strong>{p.filename}</strong>
                      <p className="secondary">
                        {formatBytes(p.size)}{" "}
                        {p.current && " · " + p.current + " → "}
                        {p.version && (p.current ? "" : " · ") + p.version}
                      </p>
                    </div>
                  </div>
                  {deb ? (
                    <p>
                      Only continue if you trust the publisher. This package can
                      make changes across your computer.
                    </p>
                  ) : (
                    <p>
                      {p.replacing
                        ? "Close the app first. This replaces the existing file. Check that it’s the right app and version."
                        : "Adds a copy to Applications and a shortcut to your app menu."}{" "}
                      Only use a file you trust.
                    </p>
                  )}
                  {!deb && (
                    <code className="secondary selectable">
                      {p.destination}
                    </code>
                  )}
                  {!!p.dependencies.length && (
                    <details>
                      <summary>
                        Also installs {p.dependencies.length} required packages
                      </summary>
                      {p.dependencies.join(", ")}
                    </details>
                  )}
                  <details>
                    <summary>File details</summary>
                    <p className="selectable">
                      {deb ? p.destination + " · " : ""}SHA-256
                    </p>
                    <code className="selectable">{p.sha256}</code>
                  </details>
                </>
              )
            )}
          </div>
          {!busy && (
            <footer className="sheet-footer">
              <button className="btn" onClick={close}>
                {error ? "Close" : "Cancel"}
              </button>
              {p && !error && (
                <button className="btn btn-primary" onClick={apply}>
                  {verb}
                </button>
              )}
            </footer>
          )}
        </div>
      </Dialog>
    ) : null;
  return { choose, dialog };
}
