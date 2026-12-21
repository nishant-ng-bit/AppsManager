import { useState } from "react";
import type { Item } from "../lib/types";
import { formatBytes } from "../lib/format";
import { Icon, Search } from "./Controls";

export function Relations({
  item,
  inventory,
  visit,
}: {
  item: Item;
  inventory: Item[];
  visit: (item: Item) => void;
}) {
  const [reverse, setReverse] = useState(item.required_by.length > 0);
  const [query, setQuery] = useState("");
  if (
    item.backend !== "apt" ||
    !(item.required_by.length || item.depends_on.length)
  )
    return null;
  const names = reverse ? item.required_by : item.depends_on;
  const matches = names.filter((name) =>
    name.toLowerCase().includes(query.trim().toLowerCase()),
  );
  const packages = new Map(
    inventory
      .filter((i) => i.backend === "apt" && i.install_reason !== "residual")
      .map((i) => [i.name, i]),
  );
  return (
    <section className="relations" aria-label="Package relationships">
      <h3>Package dependencies</h3>
      <div className="segmented" role="group" aria-label="Dependency direction">
        {[true, false].map((by) => (
          <button
            key={String(by)}
            className="segment"
            aria-pressed={reverse === by}
            onClick={() => {
              setReverse(by);
              setQuery("");
            }}
          >
            {by ? "Needed by" : "Uses"} (
            {by ? item.required_by.length : item.depends_on.length})
          </button>
        ))}
      </div>
      {names.length > 6 && (
        <Search label="Find a dependency" value={query} onChange={setQuery} />
      )}
      <div className="relation-list" key={String(reverse) + query}>
        {matches.map((name) => {
          const next = packages.get(name);
          return (
            <button
              key={name}
              disabled={!next || next.id === item.id}
              onClick={() => next && visit(next)}
            >
              <span className="truncate" title={name}>
                {name}
              </span>
              <small>
                {next ? formatBytes(next.size_bytes) : "Not in scan"}
              </small>
              {next && <Icon name="next" size={14} />}
            </button>
          );
        })}
        {!matches.length && (
          <p>{query ? "No matching packages" : "No direct links recorded"}</p>
        )}
      </div>
      <p>
        Direct links may include alternatives. APT checks the actual impact
        before removal.
      </p>
    </section>
  );
}
