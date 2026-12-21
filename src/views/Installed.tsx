import { useMemo, useState } from "react";
import type { BackendStatus, Item, SafetyTier } from "../lib/types";
import { formatBytes, formatCount } from "../lib/format";
import { TierChip } from "../components/TierChip";
import { useVirtualList } from "../lib/useVirtualList";
import "./Installed.css";

/** Must match `--row-h` in Installed.css; the virtualiser needs it as a number. */
const ROW_HEIGHT = 38;

type Group = "applications" | "supporting" | "all";

interface Props {
  items: Item[];
  backends: BackendStatus[];
  selectedId: string | null;
  onSelect: (i: Item) => void;
}

/**
 * The full inventory.
 *
 * Two things make two thousand rows usable. First, the applications/supporting split:
 * almost nobody browsing their software wants to wade through `libgcc-s1`, so the default
 * is the ~600 things a person would recognise. Second, virtualisation — rendering all of
 * it makes every keystroke in the filter box stutter.
 */
export function Installed({ items, backends, selectedId, onSelect }: Props) {
  const [query, setQuery] = useState("");
  const [group, setGroup] = useState<Group>("applications");
  const [tier, setTier] = useState<SafetyTier | "any">("any");
  const [backend, setBackend] = useState<string>("any");

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    const result = items.filter((i) => {
      if (group === "applications" && !i.is_application) return false;
      if (group === "supporting" && i.is_application) return false;
      if (tier !== "any" && i.safety.tier !== tier) return false;
      if (backend !== "any" && i.backend !== backend) return false;
      if (!q) return true;
      return (
        i.name.toLowerCase().includes(q) ||
        (i.display_name?.toLowerCase().includes(q) ?? false) ||
        (i.summary?.toLowerCase().includes(q) ?? false)
      );
    });
    // Largest first: the reason to open this view is usually to find what is taking up
    // space, and alphabetical order buries that.
    return result.sort((a, b) => (b.size_bytes ?? 0) - (a.size_bytes ?? 0));
  }, [items, query, group, tier, backend]);

  const { ref, onScroll, window } = useVirtualList(filtered.length, ROW_HEIGHT);
  const visible = filtered.slice(window.start, window.end);
  const totalSize = useMemo(
    () => filtered.reduce((sum, i) => sum + (i.size_bytes ?? 0), 0),
    [filtered],
  );

  return (
    <div className="view">
      <header className="view-header">
        <div>
          <h1 className="view-title">Installed</h1>
          <p className="view-subtitle">
            {formatCount(filtered.length)} of {formatCount(items.length)} items ·{" "}
            {formatBytes(totalSize)}
          </p>
        </div>
      </header>

      <div className="filters">
        <input
          type="search"
          className="search"
          placeholder="Filter by name or description"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Filter installed items"
        />

        <div className="segmented" role="group" aria-label="Kind">
          {(
            [
              ["applications", "Applications"],
              ["supporting", "Supporting"],
              ["all", "All"],
            ] as const
          ).map(([id, label]) => (
            <button
              key={id}
              type="button"
              className="segment"
              aria-pressed={group === id}
              onClick={() => setGroup(id)}
            >
              {label}
            </button>
          ))}
        </div>

        <select
          className="select"
          value={tier}
          onChange={(e) => setTier(e.target.value as SafetyTier | "any")}
          aria-label="Safety tier"
        >
          <option value="any">Any safety</option>
          <option value="safe">Safe</option>
          <option value="risky">Risky</option>
          <option value="protected">Protected</option>
        </select>

        <select
          className="select"
          value={backend}
          onChange={(e) => setBackend(e.target.value)}
          aria-label="Source"
        >
          <option value="any">Any source</option>
          {backends
            .filter((b) => b.health.state === "ready")
            .map((b) => (
              <option key={b.id} value={b.id}>
                {b.label}
              </option>
            ))}
        </select>
      </div>

      <div className="table-head" aria-hidden="true">
        <span>Name</span>
        <span>Version</span>
        <span>Safety</span>
        <span className="right">Size</span>
      </div>

      <div className="table-scroll" ref={ref} onScroll={onScroll}>
        {filtered.length === 0 ? (
          <div className="empty">
            <span className="empty-title">Nothing matches</span>
            <span className="empty-detail">
              {query
                ? `No installed item matches “${query}” with the current filters.`
                : "No items match the current filters."}
            </span>
          </div>
        ) : (
          <div style={{ height: window.totalHeight, position: "relative" }}>
            <div style={{ transform: `translateY(${window.offsetY}px)` }}>
              {visible.map((item) => (
                <Row
                  key={item.id}
                  item={item}
                  selected={item.id === selectedId}
                  onSelect={onSelect}
                />
              ))}
            </div>
          </div>
        )}
      </div>
    </div>
  );
}

function Row({
  item,
  selected,
  onSelect,
}: {
  item: Item;
  selected: boolean;
  onSelect: (i: Item) => void;
}) {
  return (
    <button
      type="button"
      className="row"
      aria-current={selected ? "true" : undefined}
      onClick={() => onSelect(item)}
    >
      <span className="row-name truncate">
        {item.display_name ?? item.name}
        {item.summary && <span className="row-summary truncate"> — {item.summary}</span>}
      </span>
      <span className="row-version mono tertiary truncate">{item.version ?? "—"}</span>
      <span>
        <TierChip tier={item.safety.tier} />
      </span>
      <span className="row-size tabular secondary">{formatBytes(item.size_bytes)}</span>
    </button>
  );
}
