import { useMemo } from "react";
import type { Item, Scan, Update } from "../lib/types";
import type { View } from "../components/Sidebar";
import { formatBytes, formatCount, formatRelative } from "../lib/format";
import { TierChip } from "../components/TierChip";
import "./Overview.css";

interface Props {
  scan: Scan | null;
  updates: Update[] | null;
  scanning: boolean;
  onRefresh: () => void;
  onView: (v: View) => void;
  onSelect: (i: Item) => void;
}

/**
 * The landing view: what is on this machine, what needs attention, and what can go.
 *
 * Built around one headline number — reclaimable space — because that is the only figure
 * here that prompts an action. The old dashboard gave equal visual weight to RAM usage, disk
 * usage, package counts and a safety breakdown, which meant none of them stood out and the
 * user had to decide what mattered.
 */
export function Overview({ scan, updates, scanning, onRefresh, onView, onSelect }: Props) {
  const items = scan?.items ?? [];

  const stats = useMemo(() => {
    const safe = items.filter((i) => i.safety.tier === "safe");

    // Group the reclaimable items by why they are reclaimable. The headline is written to
    // be short enough to be a category name, which is most of the reason it exists.
    const byKind = new Map<string, { count: number; bytes: number }>();
    for (const item of safe) {
      const key = item.safety.headline;
      const entry = byKind.get(key) ?? { count: 0, bytes: 0 };
      entry.count += 1;
      entry.bytes += item.size_bytes ?? 0;
      byKind.set(key, entry);
    }

    return {
      total: items.length,
      applications: items.filter((i) => i.is_application).length,
      protected: items.filter((i) => i.safety.tier === "protected").length,
      risky: items.filter((i) => i.safety.tier === "risky").length,
      safe: safe.length,
      reclaimable: safe.reduce((sum, i) => sum + (i.size_bytes ?? 0), 0),
      kinds: [...byKind.entries()]
        .map(([kind, v]) => ({ kind, ...v }))
        .sort((a, b) => b.bytes - a.bytes),
      largestSafe: [...safe]
        .sort((a, b) => (b.size_bytes ?? 0) - (a.size_bytes ?? 0))
        .slice(0, 6),
      // Applications the desktop has no record of ever starting. Never used to justify a
      // safety verdict — only to answer "what is taking up space that I do not use?"
      neverUsed: items
        .filter(
          (i) =>
            i.is_application &&
            i.usage.source !== null &&
            i.usage.last_used === null &&
            !i.usage.is_favourite,
        )
        .sort((a, b) => (b.size_bytes ?? 0) - (a.size_bytes ?? 0))
        .slice(0, 6),
    };
  }, [items]);

  if (!scan) {
    return (
      <div className="view">
        <div className="empty">
          <span className="empty-title">Reading the system…</span>
          <span className="empty-detail">
            Listing installed packages and working out what depends on what.
          </span>
        </div>
      </div>
    );
  }

  const attention = updates?.filter((u) => u.needs_attention).length ?? 0;

  return (
    <div className="view">
      <header className="view-header">
        <div>
          <h1 className="view-title">Overview</h1>
          <p className="view-subtitle">
            {formatCount(stats.total)} items ·{" "}
            {formatCount(stats.applications)} applications ·{" "}
            {updates === null
              ? "checking for updates…"
              : updates.length === 0
                ? "up to date"
                : `${formatCount(updates.length)} updates${attention > 0 ? `, ${attention} needing a reboot` : ""}`}{" "}
            · scanned {formatRelative(scan.scanned_at)}
          </p>
        </div>
        <div className="view-actions">
          <button
            type="button"
            className="btn"
            onClick={onRefresh}
            disabled={scanning}
          >
            {scanning ? "Scanning…" : "Rescan"}
          </button>
        </div>
      </header>

      <div className="view-body">
        <div className="overview-grid">
          <section className="panel headline">
            <p className="label">Reclaimable</p>
            <p className="headline-value tabular">{formatBytes(stats.reclaimable)}</p>
            <p className="headline-detail secondary">
              Across {formatCount(stats.safe)} items rated safe.
            </p>
            <ul className="kind-list">
              {stats.kinds.slice(0, 4).map((k) => (
                <li key={k.kind}>
                  <span className="truncate">{k.kind}</span>
                  <span className="tertiary tabular">{formatCount(k.count)}</span>
                  <span className="tabular">{formatBytes(k.bytes)}</span>
                </li>
              ))}
            </ul>
          </section>

          <section className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Safety</h2>
            </div>
            <div className="tier-bars">
              <TierBar
                tier="protected"
                count={stats.protected}
                total={stats.total}
                note="Removal is blocked"
              />
              <TierBar
                tier="risky"
                count={stats.risky}
                total={stats.total}
                note="Needs a decision"
              />
              <TierBar
                tier="safe"
                count={stats.safe}
                total={stats.total}
                note="Clear to remove"
              />
            </div>
          </section>

          <section className="panel">
            <div className="panel-header">
              <h2 className="panel-title">Sources</h2>
              {updates !== null && updates.length > 0 && (
                <button
                  type="button"
                  className="btn btn-quiet"
                  onClick={() => onView("updates")}
                >
                  {formatCount(updates.length)} updates
                </button>
              )}
            </div>
            {/* Every backend that exists on this machine, healthy or not. A broken one stays
                listed with its reason — hiding it is what made the previous version's Docker
                section vanish silently when the daemon was down. */}
            <ul className="source-list">
              {scan.backends.map((b) => (
                <li key={b.id}>
                  <span className="truncate">{b.label}</span>
                  {b.health.state === "ready" ? (
                    <span className="tertiary tabular">{formatCount(b.item_count)}</span>
                  ) : (
                    <span className="source-problem">
                      {b.health.state === "daemon_stopped"
                        ? "not running"
                        : b.health.state === "needs_permission"
                          ? "no permission"
                          : "unavailable"}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          </section>
        </div>

        <section className="panel reclaim-list">
          <div className="panel-header">
            <h2 className="panel-title">Biggest things safe to remove</h2>
            <span className="tertiary">{formatCount(stats.safe)} in total</span>
          </div>
          {stats.largestSafe.length === 0 ? (
            <div className="empty">
              <span className="empty-title">Nothing to reclaim</span>
              <span className="empty-detail">
                No superseded revisions or leftover configuration were found.
              </span>
            </div>
          ) : (
            <ul className="reclaim-rows">
              {stats.largestSafe.map((item) => (
                <li key={item.id}>
                  <button type="button" className="reclaim-row" onClick={() => onSelect(item)}>
                    <span className="reclaim-name truncate">
                      {item.display_name ?? item.name}
                    </span>
                    <span className="reclaim-reason truncate tertiary">
                      {item.safety.headline}
                    </span>
                    <span className="reclaim-size tabular secondary">
                      {formatBytes(item.size_bytes)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </section>

        {stats.neverUsed.length > 0 && (
          <section className="panel reclaim-list">
            <div className="panel-header">
              <h2 className="panel-title">Installed, but never opened</h2>
              <span className="tertiary">
                as far as your desktop has recorded
              </span>
            </div>
            {/* Deliberately not labelled "safe to remove". These are applications the user
                chose to install; the safety engine still rates them risky, and this panel
                answers a different question — what is taking up space that you do not use. */}
            <ul className="reclaim-rows">
              {stats.neverUsed.map((item) => (
                <li key={item.id}>
                  <button
                    type="button"
                    className="reclaim-row"
                    onClick={() => onSelect(item)}
                  >
                    <span className="reclaim-name truncate">
                      {item.display_name ?? item.name}
                    </span>
                    <span className="reclaim-reason truncate tertiary">
                      {item.usage.installed_at
                        ? `installed ${formatRelative(item.usage.installed_at)}`
                        : "install date unknown"}
                    </span>
                    <span className="reclaim-size tabular secondary">
                      {formatBytes(item.size_bytes)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          </section>
        )}
      </div>
    </div>
  );
}

/** One row of the safety breakdown: a count, a proportional bar, and what the tier means. */
function TierBar({
  tier,
  count,
  total,
  note,
}: {
  tier: "protected" | "risky" | "safe";
  count: number;
  total: number;
  note: string;
}) {
  const pct = total === 0 ? 0 : (count / total) * 100;
  return (
    <div className="tier-bar">
      <div className="tier-bar-head">
        <TierChip tier={tier} />
        <span className="tabular">{formatCount(count)}</span>
      </div>
      <div className="tier-bar-track">
        <div className={`tier-bar-fill fill-${tier}`} style={{ width: `${pct}%` }} />
      </div>
      <p className="tier-bar-note tertiary">{note}</p>
    </div>
  );
}
