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
import { IN_APP } from "../lib/api";
import { AppStorage } from "../components/AppStorage";
import {
  sourceKey,
  sources,
  summarize,
  type SourceKey,
} from "../lib/inventory";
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
  const [filter, setFilter] = useState(() =>
    import.meta.env.MODE === "demo" &&
    new URLSearchParams(location.search).get("try") === "compare"
      ? "repeated"
      : "",
  );
  const [sort, setSort] = useState("name");
  const [origin, setOrigin] = useState<SourceKey | null>(null);
  const available = new Map(updates?.map((u) => [u.item_id, u]));
  const apps = items.filter((i) => i.is_application);
  const broken = apps.filter((i) => i.safety.headline === "Broken shortcut");
  const summary = summarize(apps);
  const active = origin && summary.groups.has(origin) ? origin : null;
  const rows = apps
    .filter((i) => {
      if (active && sourceKey(i) !== active) return false;
      if (!matches(i, query)) return false;
      if (!query.trim() && !filter && broken.includes(i)) return false;
      switch (filter) {
        case "repeated":
          return summary.repeated(i);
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
    <div className="view my-apps">
      <header className="view-header">
        <h1 className="view-title">
          My apps <span className="amount">{rows.length}</span>
        </h1>
        {IN_APP ? (
          <button
            className="btn btn-primary"
            title="Choose a .deb or AppImage"
            onClick={() => install()}
          >
            <Icon name="plus" />
            Install file
          </button>
        ) : (
          <a
            className="btn btn-primary"
            href="https://github.com/nishant-ng-bit/AppsManager/releases/latest"
            target="_blank"
            rel="noopener noreferrer"
          >
            <Icon name="update" />
            Download
          </a>
        )}
      </header>
      {import.meta.env.MODE === "demo" && (
        <nav aria-label="Demo examples" className="examples">
          <span>Try an example</span>
          <a href={filter === "repeated" ? "./" : "?try=compare"}>
            {filter === "repeated" ? "All apps" : "Compare copies"}
          </a>
          <a href="?try=library">Shared library</a>
          <a
            className="feedback-link"
            href="https://github.com/nishant-ng-bit/AppsManager/issues/new?template=feedback.yml"
            target="_blank"
            rel="noopener noreferrer"
          >
            Feedback ↗
          </a>
        </nav>
      )}
      <AppStorage summary={summary} active={active} select={setOrigin} />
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
          <option value="repeated">Same name</option>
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
      <div className="view-body" key={query + filter + sort + active}>
        {rows.length === 0 ? (
          <div className="empty">
            <h2 className="empty-title">No matches</h2>
            <button
              className="btn"
              onClick={() => {
                setOrigin(null);
                setFilter("");
                setQuery("");
              }}
            >
              Show all apps
            </button>
          </div>
        ) : (
          <div className="inventory">
            <div className="app-columns" aria-hidden="true">
              <span>Application</span>
              <span>Source</span>
              <span className="app-activity">Last activity</span>
              <span>Size</span>
            </div>
            {rows.map((i) => {
              const name = display(i);
              const update = available.get(i.id);
              const kind = sourceKey(i);
              const label = kind === "other" ? source(i) : sources[kind].label;
              const info = [
                i.version,
                i.backend === "flatpak"
                  ? i.id.slice("flatpak:".length).split("/")[0]
                  : null,
                summary.repeated(i) ? i.name : null,
                i.is_enabled === false ? "Disabled" : null,
              ]
                .filter(Boolean)
                .join(" · ");
              return (
                <div key={i.id} className="entry">
                  <button
                    className="entry-open"
                    aria-label={name + " · " + source(i)}
                    onClick={() => onSelect(i)}
                  >
                    <AppIcon icon={i.icon} name={name} size={34} />
                    <span className="app-heading">
                      <span className="entry-title truncate" title={name}>
                        {name}
                      </span>
                      <small
                        data-source={label + (info ? " · " : "")}
                        className="truncate"
                        title={info}
                      >
                        {info}
                      </small>
                    </span>
                    <span className="app-source truncate" title={source(i)}>
                      <span
                        className="source-dot"
                        style={{ background: sources[kind].color }}
                      />
                      {label}
                    </span>
                    <span className="app-activity truncate">
                      {i.usage.last_used
                        ? formatRelative(i.usage.last_used)
                        : "—"}
                    </span>
                    <span className="entry-value">
                      {formatBytes(i.size_bytes)}
                    </span>
                  </button>
                  {update && canUpdate(i, update) ? (
                    <button
                      className="btn icon-btn has-update"
                      title={"Update available for " + name}
                      aria-label={"Update available for " + name}
                      onClick={() => onSelect(i, IN_APP ? "update" : undefined)}
                    >
                      <Icon name="update" />
                    </button>
                  ) : IN_APP && removable(i) ? (
                    <button
                      className="btn icon-btn trash"
                      title={removalLabel(i)}
                      aria-label={removalLabel(i) + " " + name}
                      onClick={() => onSelect(i, "remove")}
                    >
                      <Icon name="trash" />
                    </button>
                  ) : !removable(i) ? (
                    <span
                      className="entry-lock"
                      title={locked(i) ? "Protected" : "Managed elsewhere"}
                    >
                      <Icon name="lock" size={15} />
                    </span>
                  ) : (
                    <span className="entry-lock" />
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
