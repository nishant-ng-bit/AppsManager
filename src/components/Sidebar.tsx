import { useState, type ReactNode } from "react";
import { rebuild } from "../lib/api";
import "./Sidebar.css";

const sections = [
  ["apps", "My apps", "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z"],
  ["updates", "Updates", "M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4"],
  ["cleaner", "Free up space", "M3 14h18v6H3z M3 14l3-10h12l3 10M7 17h2"],
  [
    "services",
    "Services & Docker",
    "M3 7h7m4 0h7M3 17h12m4 0h2M10 4h4v6h-4zM15 14h4v6h-4z",
  ],
  ["dev", "Developer tools", "M7 7l-5 5 5 5m10-10 5 5-5 5M14 4l-4 16"],
  ["system", "Packages", "M3 7l9-5 9 5v10l-9 5-9-5zM3 7l9 5 9-5m-9 5v10"],
] as const;
export type View = (typeof sections)[number][0] | "overview";

export function Sidebar({
  view,
  onView,
  count,
  busy,
  scanControls,
}: {
  view: View;
  onView: (v: View) => void;
  count: number;
  busy: boolean;
  scanControls: ReactNode;
}) {
  const [building, setBuilding] = useState(false);
  const [error, setError] = useState("");
  async function update() {
    setBuilding(true);
    setError("");
    try {
      await rebuild();
    } catch (e) {
      setError(String(e));
      setBuilding(false);
    }
  }
  return (
    <nav className="sidebar" aria-label="Sections">
      <div className="sidebar-brand">
        <span className="sidebar-mark">
          <span />
          <span />
          <span />
        </span>
        AppsManager
      </div>
      <ul className="sidebar-nav">
        {sections.map(([id, label, path]) => (
          <li key={id}>
            {id === "services" && <div className="nav-label">Tools</div>}
            <button
              className="sidebar-item"
              aria-current={view === id ? "page" : undefined}
              onClick={() => onView(id)}
            >
              <svg
                width="17"
                height="17"
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                strokeWidth="1.7"
                strokeLinejoin="round"
                strokeLinecap="round"
                aria-hidden
              >
                <path d={path} />
              </svg>
              {label}
              {id === "updates" && count > 0 && (
                <span className="sidebar-badge">{count}</span>
              )}
            </button>
          </li>
        ))}
      </ul>
      <div className="build">
        {scanControls}
        <button
          className="btn"
          disabled={busy || building}
          onClick={update}
          title="Build your saved code and restart AppsManager"
        >
          Update AppsManager
        </button>
        <small>v0.4.0</small>
      </div>
      {(building || error) && (
        <div className="sheet-backdrop" role="dialog" aria-modal="true">
          <div className="sheet">
            <header className="sheet-header">
              <h2>{building ? "Updating AppsManager…" : "Update failed"}</h2>
            </header>
            <div className="sheet-body selectable">
              {building
                ? "Building your saved changes. This window will restart automatically."
                : error}
            </div>
            {!building && (
              <footer className="sheet-footer">
                <button className="btn" onClick={() => setError("")}>
                  Close
                </button>
              </footer>
            )}
          </div>
        </div>
      )}
    </nav>
  );
}
