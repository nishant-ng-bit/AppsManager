import { formatBytes } from "../lib/format";
import { sources, type SourceKey, type summarize } from "../lib/inventory";
import "./AppStorage.css";

export function AppStorage({
  summary,
  active,
  select,
}: {
  summary: ReturnType<typeof summarize>;
  active: SourceKey | null;
  select: (key: SourceKey | null) => void;
}) {
  const { groups, total, unknown } = summary;
  const entries = [...groups].sort((a, b) => b[1].bytes - a[1].bytes);
  if (!entries.length) return null;
  return (
    <section className="app-storage" aria-label="App storage by source">
      <div className="storage-heading">
        <strong>
          {formatBytes(entries.some(([, group]) => group.known) ? total : null)}
        </strong>
        <span title="Reported app sizes may include shared files. This is not a free space estimate.">
          Reported app sizes{unknown ? " · " + unknown + " unknown" : ""}
        </span>
        {active && (
          <button className="clear-source" onClick={() => select(null)}>
            All sources
          </button>
        )}
      </div>
      {total > 0 && (
        <div className="storage-bar" aria-hidden="true">
          {entries.map(
            ([key, group]) =>
              group.bytes > 0 && (
                <span
                  key={key}
                  style={{
                    flex: group.bytes / total,
                    background: sources[key].color,
                    opacity: active && active !== key ? 0.24 : 1,
                  }}
                />
              ),
          )}
        </div>
      )}
      <div className="storage-legend">
        {entries.map(([key, group]) => (
          <button
            key={key}
            aria-pressed={key === active}
            onClick={() => select(key === active ? null : key)}
            title={group.count + " entries · Filter by " + sources[key].label}
          >
            <span style={{ background: sources[key].color }} />
            {sources[key].label}
            <small>{formatBytes(group.known ? group.bytes : null)}</small>
          </button>
        ))}
      </div>
    </section>
  );
}
