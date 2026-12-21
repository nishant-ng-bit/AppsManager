import { useLayoutEffect, useMemo, useState } from "react";
import type { Item, SafetyTier } from "../lib/types";
import { formatBytes, formatCount } from "../lib/format";
import { TierChip } from "../components/TierChip";
import { useVirtualList } from "../lib/useVirtualList";
import "./SystemPackagesView.css";

/** Must match `--row-h` in SystemPackagesView.css; the virtualiser needs it as a number. */
const ROW_HEIGHT = 38;

type Group = "applications" | "supporting" | "all";

interface Props {
  items: Item[];

  selectedId: string | null;
  onSelect: (i: Item) => void;
}

/**
 * Advanced package inventory for power users.
 *
 * Provides a virtualized list of low-level packages and libraries across
 * APT, Snap, Flatpak, and language ecosystems.
 */
export function SystemPackagesView({ items, selectedId, onSelect }: Props) {
  const [query, setQuery] = useState("");
  const [group, setGroup] = useState<Group>("all");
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
    // Largest first
    return result.sort((a, b) => (b.size_bytes ?? 0) - (a.size_bytes ?? 0));
  }, [items, query, group, tier, backend]);

  const { ref, onScroll, window } = useVirtualList(filtered.length, ROW_HEIGHT);
  useLayoutEffect(() => {
    if (ref.current) ref.current.scrollTop = 0;
    onScroll();
  }, [query, group, tier, backend, ref, onScroll]);
  const visible = filtered.slice(window.start, window.end);
  const totalSize = useMemo(
    () => filtered.reduce((sum, i) => sum + (i.size_bytes ?? 0), 0),
    [filtered],
  );

  return (
    <div className="view">
      <header className="view-header">
        <div>
          <h1 className="view-title">Packages</h1>
          <p className="view-subtitle">
            {formatCount(filtered.length)} of {formatCount(items.length)} items
            · {formatBytes(totalSize)}
          </p>
        </div>
      </header>

      <div className="filters">
        <input
          type="search"
          className="search"
          placeholder="Search packages"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Filter installed items"
        />

        <div className="segmented" role="group" aria-label="Kind">
          {(
            [
              ["applications", "Apps"],
              ["supporting", "Other"],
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
          <option value="safe">Lower risk</option>
          <option value="risky">Review first</option>
          <option value="protected">Protected</option>
        </select>

        <select
          className="select"
          value={backend}
          onChange={(e) => setBackend(e.target.value)}
          aria-label="Source"
        >
          <option value="any">Any source</option>
          {[...new Set(items.map((i) => i.backend))].sort().map((id) => (
            <option key={id} value={id}>
              {id}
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
      </span>
      <span className="row-version mono tertiary truncate">
        {item.version ?? "—"}
      </span>
      <span>
        <TierChip tier={item.safety.tier} />
      </span>
      <span className="row-size tabular secondary">
        {formatBytes(item.size_bytes)}
      </span>
    </button>
  );
}
