import { useState } from "react";
import type { BackendStatus, Item } from "../lib/types";
import {
  commonService,
  serviceState,
  display,
  isContainer,
  isRuntimeItem,
  locked,
  matches,
  source,
  type SelectItem,
} from "../lib/items";
import { Icon, Search } from "../components/Controls";
import "./Services.css";

export { isRuntimeItem };
export function Services({
  items,
  backends,
  onSelect,
}: {
  items: Item[];
  backends: BackendStatus[];
  onSelect: SelectItem;
}) {
  const [query, setQuery] = useState("");
  const [tab, setTab] = useState("Common");
  const [state, setState] = useState("");
  const runtime = items.filter(isRuntimeItem);
  const list = runtime
    .filter((i) => {
      if (tab === "Common" && !query.trim() && !commonService(i)) return false;
      if (
        tab === "Docker & Podman" &&
        !isContainer(i) &&
        !/(docker|podman|containerd)/i.test(i.name)
      )
        return false;
      if (
        (state === "running" && !i.is_running) ||
        (state === "stopped" && serviceState(i) !== "Stopped") ||
        (state === "failed" && serviceState(i) !== "Failed") ||
        (state === "startup" && !i.is_enabled)
      )
        return false;
      return matches(i, query);
    })
    .sort(
      (a, b) =>
        Number(isContainer(a)) - Number(isContainer(b)) ||
        Number(!!b.is_running) - Number(!!a.is_running) ||
        display(a).localeCompare(display(b)),
    );
  const engine = runtime.find((i) => i.id === "systemd:system:docker.service");
  const names = new Map<string, number>();
  list.forEach((i) => names.set(display(i), (names.get(display(i)) ?? 0) + 1));
  return (
    <div className="view">
      <header className="view-header">
        <h1 className="view-title">
          Services <span className="amount">{list.length}</span>
        </h1>
      </header>
      <div className="filters">
        <Search
          label={
            tab === "Docker & Podman"
              ? "Search Docker & Podman"
              : "Search all services"
          }
          value={query}
          onChange={setQuery}
        />
        <select
          className="select"
          aria-label="Service status"
          value={state}
          onChange={(e) => setState(e.target.value)}
        >
          <option value="">Any status</option>
          <option value="running">Running</option>
          <option value="stopped">Stopped</option>
          <option value="failed">Failed</option>
          <option value="startup">Auto-start</option>
        </select>
      </div>
      <div className="tabs">
        {["Common", "Docker & Podman", "All"].map((t) => (
          <button
            className="tab"
            key={t}
            aria-pressed={tab === t}
            onClick={() => {
              setQuery("");
              setTab(t);
            }}
          >
            {t}
          </button>
        ))}
      </div>
      <div className="view-body" key={query + tab + state}>
        {backends.map(
          (b) =>
            ["systemd", "docker", "podman"].includes(b.id) &&
            "detail" in b.health &&
            (b.id === "docker" &&
            b.health.state === "daemon_stopped" &&
            engine &&
            engine.is_running === false &&
            !locked(engine) ? (
              <div key={b.id} className="docker-off">
                Docker is off
                <button
                  className="btn"
                  onClick={() => onSelect(engine, "start")}
                >
                  Start Docker
                </button>
              </div>
            ) : (
              <details key={b.id} className="problem">
                <summary>{b.label} unavailable</summary>
                {b.health.detail}
              </details>
            )),
        )}
        {list.length === 0 ? (
          <div className="empty">
            <p>No matching services</p>
            <button
              className="btn"
              onClick={() => {
                setState("");
                setTab("All");
                setQuery("");
              }}
            >
              Show all
            </button>
          </div>
        ) : (
          <div className="inventory">
            {list.map((i) => {
              const name = display(i);
              const tag =
                names.get(name)! > 1
                  ? i.name + " · " + source(i)
                  : isContainer(i)
                    ? source(i)
                    : i.id.startsWith("systemd:user:")
                      ? "Personal"
                      : null;
              return (
                <button
                  key={i.id}
                  className="entry service"
                  onClick={() => onSelect(i)}
                  title={i.name}
                >
                  <span className="service-icon">
                    <Icon name={isContainer(i) ? "box" : "service"} />
                  </span>
                  <span className="entry-title truncate">{name}</span>
                  {tag && <span className="tag truncate">{tag}</span>}
                  <span className="entry-value">
                    {i.is_enabled ? "Auto-start" : ""}
                  </span>
                  <span className={"state " + (i.is_running ? "on" : "")}>
                    {serviceState(i)}
                  </span>
                  <Icon name={locked(i) ? "lock" : "next"} size={16} />
                </button>
              );
            })}
          </div>
        )}
      </div>
    </div>
  );
}
