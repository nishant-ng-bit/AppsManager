import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "./lib/api";
import type { Action, Item, Scan, Update } from "./lib/types";
import { Sidebar, type View } from "./components/Sidebar";
import { DetailPanel } from "./components/DetailPanel";
import { useInstaller } from "./components/InstallDialog";
import { Icon } from "./components/Controls";
import { MyAppsView } from "./views/MyAppsView";
import { DevView } from "./views/DevView";
import { CleanerView } from "./views/CleanerView";
import { SystemPackagesView } from "./views/SystemPackagesView";
import { Updates } from "./views/Updates";
import { Services, isRuntimeItem } from "./views/Services";
import "./App.css";

export function App() {
  const [scan, setScan] = useState<Scan | null>(null);
  const [updates, setUpdates] = useState<Update[] | null>(null);
  const [view, setView] = useState<View>("apps");
  const [selection, setSelection] = useState<{ item: Item; action?: Action }>();
  const [scanning, setScanning] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [updateError, setUpdateError] = useState("");
  const [interval, setIntervalMinutes] = useState(() =>
    api.IN_APP ? Number(localStorage.getItem("scanMinutes") ?? 5) : 0,
  );
  const lock = useRef(false);
  const generation = useRef(0);
  const refresh = useCallback(async () => {
    if (lock.current || document.querySelector('dialog[open], [role="dialog"]'))
      return;
    lock.current = true;
    setScanning(true);
    setError("");
    const id = ++generation.current;
    try {
      const result = await api.scan();
      setScan(result);
      // Only published sample data can open an example on first load.
      if (
        import.meta.env.MODE === "demo" &&
        id === 1 &&
        new URLSearchParams(location.search).get("try") === "library"
      ) {
        const library = result.items.find((item) => item.id === "apt:libui");
        if (library) setSelection({ item: library });
      }
      setUpdates(null);
      setUpdateError("");
      void api
        .updates()
        .then(([data, errors]) => {
          if (id !== generation.current) return;
          setUpdates(data);
          if (errors.length)
            setUpdateError("Couldn’t check " + errors.join(", "));
        })
        .catch((e) => {
          if (id === generation.current) {
            setUpdates([]);
            setUpdateError(String(e));
          }
        });
    } catch (e) {
      setError(String(e));
    } finally {
      lock.current = false;
      setScanning(false);
    }
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh]);
  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => setNotice(""), 4000);
    return () => clearTimeout(t);
  }, [notice]);
  useEffect(() => {
    function key(e: KeyboardEvent) {
      if (!e.ctrlKey) return;
      if (e.key === "r") {
        e.preventDefault();
        void refresh();
      }
      if (e.key === "f") {
        const input = document.querySelector<HTMLInputElement>(
          document.querySelector("dialog[open]")
            ? 'dialog[open] input[type="search"]'
            : 'input[type="search"]',
        );
        if (input) {
          e.preventDefault();
          input.focus();
          input.select();
        }
      }
    }
    window.addEventListener("keydown", key);
    const timer =
      interval > 0
        ? window.setInterval(() => {
            if (!document.hidden) void refresh();
          }, interval * 60000)
        : undefined;
    return () => {
      clearInterval(timer);
      window.removeEventListener("keydown", key);
    };
  }, [interval, refresh]);
  const items = scan?.items ?? [];
  const installed = items.filter((i) => !isRuntimeItem(i));
  const problems =
    scan?.backends.filter(
      (b) =>
        !["systemd", "docker", "podman"].includes(b.id) &&
        b.health.state !== "ready" &&
        b.health.state !== "absent",
    ) ?? [];
  function onSelect(item: Item, action?: Action) {
    setSelection({ item, action });
  }
  function changed(message: string) {
    setNotice(message);
    setSelection(undefined);
    setUpdates(null);
    window.setTimeout(refresh, 60);
  }
  const { choose, dialog } = useInstaller(changed);
  return (
    <div className="app">
      <Sidebar
        view={view}
        onView={setView}
        count={updates?.length ?? 0}
        scanControls={
          api.IN_APP ? (
            <div className="scan-controls">
              <button
                className="btn"
                disabled={scanning}
                title={
                  scan
                    ? "Last scan " +
                      new Date(scan.scanned_at * 1000).toLocaleTimeString() +
                      " · Ctrl+R"
                    : "Ctrl+R"
                }
                onClick={refresh}
              >
                <Icon name="refresh" />
                {scanning ? "Scanning…" : "Scan now"}
              </button>
              <label>
                Auto-scan
                <select
                  aria-label="Auto-scan"
                  value={interval}
                  onChange={(e) => {
                    localStorage.setItem("scanMinutes", e.target.value);
                    setIntervalMinutes(Number(e.target.value));
                  }}
                >
                  <option value="0">Off</option>
                  {[1, 5, 15, 30].map((n) => (
                    <option key={n} value={n}>
                      {n} min
                    </option>
                  ))}
                </select>
              </label>
            </div>
          ) : (
            <a
              className="demo-source"
              href="https://github.com/nishant-ng-bit/AppsManager"
              target="_blank"
              rel="noopener noreferrer"
            >
              View on GitHub ↗
            </a>
          )
        }
      />
      <main className="main">
        {error && (
          <p className="banner banner-error" role="alert">
            {error}
          </p>
        )}
        {!!problems.length && (
          <details className="banner scan-issues">
            <summary>
              Incomplete scan · {problems.map((b) => b.label).join(", ")}
            </summary>
            {problems.map((b) => (
              <p key={b.id}>{"detail" in b.health && b.health.detail}</p>
            ))}
          </details>
        )}
        {!scan && !error && (
          <div className="empty">
            <div className="spinner" />
            <h2>Finding your apps…</h2>
          </div>
        )}
        {scan && (
          <>
            {view === "apps" && (
              <MyAppsView
                items={installed}
                onSelect={onSelect}
                install={choose}
                updates={updates}
              />
            )}
            {view === "updates" && (
              <Updates
                updates={updates}
                items={items}
                onSelect={onSelect}
                install={choose}
                error={updateError}
                refresh={refresh}
                scanning={scanning}
              />
            )}
            {view === "dev" && (
              <DevView
                items={installed}
                onSelect={onSelect}
                scannedAt={scan.scanned_at}
              />
            )}
            {view === "cleaner" && <CleanerView onRefreshed={refresh} />}
            {view === "services" && (
              <Services
                items={items}
                backends={scan.backends}
                onSelect={onSelect}
              />
            )}
            {view === "system" && (
              <SystemPackagesView
                items={installed}
                selectedId={selection?.item.id ?? null}
                onSelect={onSelect}
              />
            )}
          </>
        )}
        {notice && (
          <div className="toast" role="status">
            <Icon name="check" />
            {notice}
          </div>
        )}
      </main>
      {selection && (
        <DetailPanel
          inventory={installed}
          item={selection.item}
          initial={selection.action}
          onClose={() => setSelection(undefined)}
          onChanged={changed}
          install={choose}
          update={updates?.find((u) => u.item_id === selection.item.id)}
        />
      )}
      {dialog}
    </div>
  );
}
