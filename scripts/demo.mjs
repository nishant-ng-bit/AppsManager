// Synthetic data only. Never overwrite a developer's own scan.
import { mkdir, writeFile } from "node:fs/promises";

const rows = [
  ["drawing", "Drawing", "Sketches and quick annotations", 16],
  ["files", "Files", "Browse folders and mounted volumes", 25, "protected"],
  ["music", "Music", "Organize a local music collection", 54],
  ["notes", "Notes", "A notebook for the desktop", 8],
  ["photos", "Photos", "Browse photos and albums", 73],
  ["scanner", "Document Scanner", "Scan and export documents", 21],
  ["weather", "Weather", "Local weather forecasts", 11],
  ["world-clock", "Clocks", "Timers, alarms and world clocks", 6],
];
const items = rows.map(([name, display_name, summary, size, tier = "risky"]) => ({
  id: "apt:" + name, name, display_name, summary, backend: "apt",
  version: "1.0", size_bytes: size * 1024 * 1024, install_reason: "manual",
  safety: { tier, headline: tier === "protected" ? "Protected" : "Review first",
    reasons: ["Example record for the read-only preview."] },
  toggle: "none", is_running: null, is_enabled: null, is_application: true,
  depends_on: [], required_by: [],
  usage: {last_used: null, installed_at: null, score: null, documents_opened: null,
    uptime_secs: null, restarts: null, is_favourite: false, source: null},
}));
await mkdir("public", {recursive: true});
const scan = {items, scanned_at: Math.floor(Date.now() / 1000),
  backends: [{id: "apt", label: "Ubuntu", health: {state: "ready"}, item_count: items.length}]};
try {
  await writeFile("public/fixture.json", JSON.stringify(scan), {flag: "wx"});
  console.log("Sample data created. Run npm run dev for a read-only preview.");
} catch (error) {
  if (error.code !== "EEXIST") throw error;
  console.log("Kept existing public/fixture.json. Move it aside to create sample data.");
}
