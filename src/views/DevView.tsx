import { useEffect, useState } from "react";
import type { DevRuntimeInfo, Item } from "../lib/types";
import * as api from "../lib/api";
import { Icon, Search } from "../components/Controls";
import {
  display,
  locked,
  matches,
  source,
  type SelectItem,
} from "../lib/items";
import "./DevView.css";

export function DevView({
  items,
  onSelect,
  scannedAt,
}: {
  items: Item[];
  onSelect: SelectItem;
  scannedAt: number;
}) {
  const [tab, setTab] = useState("Languages & tools");
  const [query, setQuery] = useState("");
  const [runtimes, setRuntimes] = useState<DevRuntimeInfo[]>();
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    setError("");
    api
      .getDevRuntimes()
      .then((data) => {
        if (active) setRuntimes(data);
      })
      .catch((e) => {
        if (active) setError(String(e));
      });
    return () => {
      active = false;
    };
  }, [scannedAt]);
  const globalTools = items.filter((i) =>
    ["npm", "pnpm", "pipx", "cargo"].includes(i.backend),
  );
  const packages = items.filter(
    (i) =>
      i.backend === "apt" &&
      i.install_reason !== "residual" &&
      /^(nodejs|npm|python3(\.\d+)?|python3-pip|openjdk-\d+-(jdk|jre)(-headless)?|default-jdk|docker-ce|docker\.io|rustc|cargo|git|gcc)$/.test(
        i.name,
      ),
  );
  const rows = (tab === "Ubuntu tools" ? packages : globalTools).filter((i) =>
    matches(i, query),
  );
  return (
    <div className="view">
      <header className="view-header">
        <h1 className="view-title">Developer tools</h1>
      </header>
      <div className="tabs">
        {["Languages & tools", "Global tools", "Ubuntu tools"].map((name) => (
          <button
            key={name}
            className="tab"
            aria-pressed={tab === name}
            onClick={() => {
              setTab(name);
              setQuery("");
            }}
          >
            {name}
          </button>
        ))}
      </div>
      {tab !== "Languages & tools" && (
        <div className="filters">
          <Search label="Search tools" value={query} onChange={setQuery} />
        </div>
      )}
      <div className="view-body" key={tab}>
        {tab === "Languages & tools" ? (
          error ? (
            <p className="notice">{error}</p>
          ) : !runtimes ? (
            <p className="empty">Checking installed tools…</p>
          ) : !runtimes.length ? (
            <p className="empty">No language tools found</p>
          ) : (
            <div className="inventory">
              {runtimes.map((rt) => (
                <details key={rt.id} className="tool">
                  <summary>
                    <span className="tool-symbol">&lt;/&gt;</span>
                    <span className="entry-title truncate">{rt.name}</span>
                    <span className="entry-value truncate">{rt.version}</span>
                    <Icon name="next" />
                  </summary>
                  <div className="tool-info selectable">
                    <code>{rt.path}</code>
                    {rt.extra_versions.map((v, n) => (
                      <p key={n}>{v}</p>
                    ))}
                    {rt.id === "runtime:node" ||
                    rt.id === "runtime:python" ||
                    rt.id === "runtime:rust" ? (
                      <button
                        className="btn"
                        onClick={() => setTab("Global tools")}
                      >
                        Manage global tools
                      </button>
                    ) : null}
                  </div>
                </details>
              ))}
            </div>
          )
        ) : !rows.length ? (
          <p className="empty">No matching tools</p>
        ) : (
          <div className="inventory">
            {rows.map((i) => (
              <button key={i.id} className="entry" onClick={() => onSelect(i)}>
                <span className="tag">{source(i)}</span>
                <span className="entry-title truncate">{display(i)}</span>
                <span className="entry-value truncate">{i.version}</span>
                <Icon name={locked(i) ? "lock" : "next"} />
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}
