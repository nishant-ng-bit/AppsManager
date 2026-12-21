import { useState } from "react";
import type { Item, Update } from "../lib/types";
import {
  canUpdate,
  display,
  locked,
  matches,
  portable,
  removable,
  removalLabel,
  shortcut,
  source,
  type InstallFile,
  type SelectItem,
} from "../lib/items";
import { formatBytes, formatRelative } from "../lib/format";
import { AppIcon } from "../components/AppIcon";
import { Icon, Search } from "../components/Controls";
import "./MyAppsView.css";

const categories: Record<string, RegExp> = {
  Internet: /network|webbrowser|email|chat|browser/i,
  Development: /development|programming|texteditor|\bide\b/i,
  Media: /audio|video|player/i,
  Graphics: /graphics|photo|image/i,
  Utilities: /utility|system|settings|tools/i,
};
export function MyAppsView({
  items,
  onSelect,
  install,
  updates,
}: {
  items: Item[];
  onSelect: SelectItem;
  install: InstallFile;
  updates: Update[] | null;
}) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState("name");
  const available = new Map(updates?.map((u) => [u.item_id, u]));
  const apps = items.filter((i) => i.is_application);
  const broken = apps.filter((i) => i.safety.headline === "Broken shortcut");
  const names = new Set<string>();
  const duplicates = new Set<string>();
  for (const i of apps) {
    const name = display(i);
    if (names.has(name)) duplicates.add(name);
    names.add(name);
  }
  const rows = apps
    .filter((i) => {
      if (!matches(i, query)) return false;
      if (!query.trim() && !filter && broken.includes(i)) return false;
      switch (filter) {
        case "broken":
          return broken.includes(i);
        case "remove":
          return removable(i) && !shortcut(i);
        case "updates":
          return available.has(i.id);
        case "locked":
          return locked(i);
        case "images":
          return portable(i);
        case "shortcuts":
          return shortcut(i);
        case "safe":
          return i.safety.tier === "safe";
        default:
          return !filter || categories[filter]?.test(i.category || "");
      }
    })
    .sort((a, b) => {
      const delta =
        sort === "size"
          ? (b.size_bytes ?? 0) - (a.size_bytes ?? 0)
          : sort === "used"
            ? (b.usage.last_used ?? 0) - (a.usage.last_used ?? 0)
            : 0;
      return (
        delta ||
        display(a).localeCompare(display(b), undefined, { numeric: true })
      );
    });
  return (
    <div className="view">
      <header className="view-header">
        <h1 className="view-title">
          My apps <span className="amount">{rows.length}</span>
        </h1>
        <button
          className="btn btn-primary"
          title="Choose a .deb or AppImage"
          onClick={() => install()}
        >
          <Icon name="plus" />
          Install file
        </button>
      </header>
      <div className="filters">
        <Search label="Search apps" value={query} onChange={setQuery} />
        <select
          className="select"
          aria-label="Filter apps"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        >
          <option value="">My apps</option>
          <option value="remove">Can uninstall</option>
          <option value="updates">Has update</option>
          <option value="images">AppImages</option>
          <option value="shortcuts">Shortcuts</option>
          {broken.length > 0 && (
            <option value="broken">Broken shortcuts ({broken.length})</option>
          )}
          <option value="locked">Protected</option>
          {apps.some((i) => i.safety.tier === "safe") && (
            <option value="safe">Lower risk</option>
          )}
          <optgroup label="Category">
            {Object.keys(categories).map((c) => (
              <option key={c}>{c}</option>
            ))}
          </optgroup>
        </select>
        <select
          className="select"
          aria-label="Sort apps"
          value={sort}
          onChange={(e) => setSort(e.target.value)}
        >
          <option value="name">Name A–Z</option>
          <option value="size">Largest first</option>
          <option value="used">Last activity</option>
        </select>
      </div>
      <div className="view-body" key={query + filter + sort}>
        {rows.length === 0 ? (
          <div className="empty">
            <h2 className="empty-title">No matches</h2>
            <button
              className="btn"
              onClick={() => {
                setFilter("");
                setQuery("");
              }}
            >
              Show all apps
            </button>
          </div>
        ) : (
          <div className="inventory">
            {rows.map((i) => {
              const name = display(i);
              const update = available.get(i.id);
              const tag = duplicates.has(name)
                ? i.name
                : shortcut(i) || portable(i)
                  ? source(i)
                  : i.is_enabled === false
                    ? "Disabled"
                    : null;
              return (
                <div key={i.id} className="entry">
                  <button
                    className="entry-open"
                    aria-label={name}
                    onClick={() => onSelect(i)}
                  >
                    <AppIcon icon={i.icon} name={name} size={34} />
                    <span className="entry-title truncate" title={name}>
                      {name}
                    </span>
                    {tag && (
                      <span className="tag truncate" title={tag}>
                        {tag}
                      </span>
                    )}
                    <span className="entry-value">
                      {sort === "used"
                        ? i.usage.last_used
                          ? formatRelative(i.usage.last_used)
                          : "—"
                        : formatBytes(i.size_bytes)}
                    </span>
                  </button>
                  {update && canUpdate(i, update) && (
                    <button
                      className="btn small-link"
                      onClick={() => onSelect(i, "update")}
                    >
                      Update
                    </button>
                  )}
                  {removable(i) ? (
                    <button
                      className="btn icon-btn trash"
                      title={removalLabel(i)}
                      aria-label={removalLabel(i) + " " + name}
                      onClick={() => onSelect(i, "remove")}
                    >
                      <Icon name="trash" />
                    </button>
                  ) : (
                    <span
                      className="entry-lock"
                      title={locked(i) ? "Protected" : "Managed elsewhere"}
                    >
                      <Icon name="lock" size={15} />
                    </span>
                  )}
                  <button
                    className="btn icon-btn"
                    aria-label={"Details for " + name}
                    onClick={() => onSelect(i)}
                  >
                    <Icon name="next" />
                  </button>
                </div>
              );
            })}
          </div>
        )}
        {!query && !filter && broken.length > 0 && (
          <button
            className="btn broken-link"
            onClick={() => setFilter("broken")}
          >
            Broken shortcuts ({broken.length})<Icon name="next" />
          </button>
        )}
      </div>
    </div>
  );
}
