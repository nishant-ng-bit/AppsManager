import { useEffect, useState } from "react";
import type { CleanerSummary } from "../lib/types";
import { Dialog } from "../components/Controls";
import * as api from "../lib/api";
import { formatBytes } from "../lib/format";
import "./CleanerView.css";

interface Props {
  onRefreshed: () => void;
}

export function CleanerView({ onRefreshed }: Props) {
  const [pending, setPending] = useState<{ id: string; title: string } | null>(
    null,
  );
  const [summary, setSummary] = useState<CleanerSummary | null>(null);
  const [loading, setLoading] = useState(true);
  const [cleaningId, setCleaningId] = useState<string | null>(null);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const loadCleaner = async () => {
    setLoading(true);
    try {
      const data = await api.getCleanerSummary();
      setSummary(data);
    } catch (e) {
      setStatusMessage("Could not check disk space. " + String(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    void loadCleaner();
  }, []);

  const handleCleanCategory = async (id: string, title: string) => {
    setCleaningId(id);
    setStatusMessage(`Cleaning ${title}…`);
    try {
      const res = await api.executeQuickClean(id);
      if (res.succeeded) {
        setStatusMessage(`Successfully cleaned ${title}!`);
      } else {
        setStatusMessage(`Could not clear ${title}. Check permissions.`);
      }
      await loadCleaner();
      onRefreshed();
    } catch (e) {
      setStatusMessage(`Error: ${e}`);
    } finally {
      setCleaningId(null);
      setTimeout(() => setStatusMessage(null), 5000);
    }
  };

  const handleCleanAll = async () => {
    if (!summary || summary.categories.length === 0) return;
    setCleaningId("all");
    setStatusMessage("Cleaning all safe caches…");
    try {
      for (const cat of summary.categories) {
        if (cat.safe_to_clean && cat.size_bytes > 0) {
          setStatusMessage(`Cleaning ${cat.title}…`);
          if (!(await api.executeQuickClean(cat.id)).succeeded)
            throw new Error("Could not clear " + cat.title);
        }
      }
      setStatusMessage("Caches cleared.");
      await loadCleaner();
      onRefreshed();
    } catch (e) {
      setStatusMessage(`Error during batch cleaning: ${e}`);
    } finally {
      setCleaningId(null);
      setTimeout(() => setStatusMessage(null), 6000);
    }
  };

  const totalSafeBytes = summary?.total_safe_bytes ?? 0;

  return (
    <div className="view cleaner-view">
      <header className="view-header">
        <div>
          <h1 className="view-title">Free up space</h1>
        </div>
        <div className="view-actions">
          <button
            type="button"
            className="btn"
            onClick={loadCleaner}
            disabled={loading || cleaningId !== null}
          >
            {loading ? "Checking…" : "Check again"}
          </button>
        </div>
      </header>

      {pending && (
        <Dialog label="Confirm cleanup" close={() => setPending(null)}>
          <div className="sheet">
            <header className="sheet-header">
              <h2>Clear {pending.title}?</h2>
            </header>
            <p className="sheet-body">
              This cannot be undone. Future builds or installs may require
              downloading files again.
            </p>
            <footer className="sheet-footer">
              <button className="btn" onClick={() => setPending(null)}>
                Cancel
              </button>
              <button
                className="btn btn-danger"
                onClick={() => {
                  setPending(null);
                  void (pending.id === "all"
                    ? handleCleanAll()
                    : handleCleanCategory(pending.id, pending.title));
                }}
              >
                Clear
              </button>
            </footer>
          </div>
        </Dialog>
      )}
      {statusMessage && (
        <div className="banner banner-cleaner" role="status">
          {statusMessage}
        </div>
      )}

      <div className="view-body">
        {/* Hero Card */}
        <div className="panel cleaner-hero">
          <div className="cleaner-hero-content">
            <span className="cleaner-hero-label">Estimated space</span>
            <h2 className="cleaner-hero-size tabular">
              {formatBytes(totalSafeBytes)}
            </h2>
            <p className="cleaner-hero-note secondary">
              Temporary downloads and previews.
            </p>
          </div>
          <button
            type="button"
            className="btn btn-primary cleaner-hero-btn"
            disabled={
              !api.IN_APP || totalSafeBytes === 0 || cleaningId !== null
            }
            onClick={() =>
              setPending({ id: "all", title: "all listed caches" })
            }
          >
            {cleaningId === "all" ? "Cleaning All…" : "Clear all caches"}
          </button>
        </div>

        {/* Categories List */}
        <div className="cleaner-categories">
          {summary?.categories.map((cat) => (
            <div key={cat.id} className="panel cleaner-card">
              <div className="cleaner-card-info">
                <div className="cleaner-card-top">
                  <h3 className="cleaner-card-title">{cat.title}</h3>
                  <span className="cleaner-card-size tabular">
                    {formatBytes(cat.size_bytes)}
                  </span>
                </div>

                <p className="secondary">{cat.description}</p>
                {cat.requires_root && (
                  <span className="cleaner-card-perm tertiary">
                    Needs administrator approval
                  </span>
                )}
              </div>
              <button
                type="button"
                className="btn btn-quiet"
                disabled={
                  !api.IN_APP ||
                  !cat.safe_to_clean ||
                  cat.size_bytes === 0 ||
                  cleaningId !== null
                }
                onClick={() => setPending(cat)}
              >
                {cleaningId === cat.id
                  ? "Cleaning…"
                  : cat.size_bytes === 0
                    ? "Clean"
                    : "Clear"}
              </button>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
