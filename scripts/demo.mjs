// These sample records are the ONLY data source used in the public preview.
// Never derive them from a local package scan.
import { mkdir, writeFile, readFile, copyFile } from "node:fs/promises";

const colors = [
  "#5363d6",
  "#108473",
  "#c04763",
  "#007fa9",
  "#b1661b",
  "#7c4ccc",
];
const marks = [
  "M3 8h18v12H3z M5 8V4h6l3 4 M3 11h18",
  "M5 4h14v16H5z M9 8h6 M9 12h6 M9 16h3",
  "M4 16l5-6 4 4 3-3 4 5 M3 4h18v16H3z M15 8h1",
  "M12 3a9 9 0 1 0 .1 0 M12 7v6l4 2",
  "M3 6l6 6-6 6m9 0h9",
  "M8 18a3 3 0 1 1-3-3h3V5l12-2v13a3 3 0 1 1-3-3h3M8 9l12-2",
];
function icon(index) {
  const svg =
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24" rx="6" fill="' +
    colors[index] +
    '"/><path transform="translate(3 3) scale(.75)" fill="none" stroke="white" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d="' +
    marks[index] +
    '"/></svg>';
  return "data:image/svg+xml;base64," + Buffer.from(svg).toString("base64");
}
const now = Math.floor(Date.now() / 1000);
function example(
  name,
  label,
  version,
  mb,
  mark,
  category,
  days,
  overrides = {},
) {
  return {
    id: "apt:" + name,
    backend: "apt",
    name,
    display_name: label,
    version,
    category,
    size_bytes: mb == null ? null : mb * 1e6,
    install_reason: "manual",
    icon: mark == null ? null : icon(mark),
    safety: {
      tier: "risky",
      headline: "Review first",
      reasons: ["Sample entry in a read-only preview."],
    },
    toggle: "none",
    is_running: null,
    is_enabled: null,
    is_application: mark != null,
    depends_on: [],
    required_by: [],
    summary: null,
    usage: {
      last_used: days == null ? null : now - days * 86400,
      installed_at: null,
      score: null,
      documents_opened: null,
      uptime_secs: null,
      restarts: null,
      is_favourite: false,
      source: null,
    },
    ...overrides,
  };
}
const protectedItem = {
  tier: "protected",
  headline: "Desktop component",
  reasons: ["The desktop uses this component."],
};
const items = [
  example("archive", "Archive Manager", "4.8.2", 38, 0, "Utility", 2, {
    depends_on: ["libarchive", "libui"],
  }),
  example("org.demo.Canvas", "Canvas", "2.6", 412, 2, "Graphics", 1, {
    id: "flatpak:user/org.demo.Canvas/x86_64/stable",
    backend: "flatpak",
    safety: {
      ...protectedItem,
      headline: "Read only",
      reasons: ["Managed by Flatpak."],
    },
    depends_on: ["org.demo.Platform/x86_64/25"],
    summary: "stable · x86_64 · flathub",
  }),
  example("clocks", "Clocks", "47.0", 12, 3, "Utility", 0.125),
  example("code-studio", "Code Studio", "1.14", 625, 4, "Development", 0.5, {
    id: "snap:code-studio:208",
    backend: "snap",
    toggle: "enable_disable",
    is_enabled: true,
  }),
  example("documents", "Documents", "3.6", 89, 1, "Office", 3, {
    depends_on: ["libui"],
  }),
  example("files", "Files", "48.1", 32, 0, "Utility", 0.25, {
    safety: protectedItem,
    depends_on: ["libui"],
  }),
  example("music", "Music", "5.3", 215, 5, "AudioVideo", 7, {
    id: "snap:music:45",
    backend: "snap",
    toggle: "enable_disable",
    is_enabled: true,
  }),
  example("notes", "Notes", "4.1", 47, 1, "Utility", 5),
  example("Notes.AppImage", "Notes", "4.2", 118, 1, "Utility", null, {
    id: "appimage:Notes.AppImage",
    backend: "local",
  }),
  example("photos", "Photos", "1.7.2", 184, 2, "Graphics", 4),
  example("terminal", "Terminal", "3.9", 61, 4, "Development", 0.01),
  example("libarchive", null, "3.7", 3, null, null, null, {
    required_by: ["archive"],
  }),
  example("libui", null, "4.14", 17, null, null, null, {
    required_by: ["archive", "documents", "files"],
    safety: protectedItem,
  }),
  example("formatter", null, "2.0", 15, null, null, null, {
    id: "npm:formatter",
    backend: "npm",
  }),
  ...["bluetooth", "cups", "docker", "ssh"].map((name, i) =>
    example(name + ".service", null, null, null, null, null, null, {
      id: "systemd:system:" + name + ".service",
      backend: "systemd",
      is_running: i < 2,
      is_enabled: i < 3,
      toggle: "both",
    }),
  ),
];
const scan = {
  items,
  scanned_at: now,
  backends: [...new Set(items.map((i) => i.backend))].map((id) => ({
    id,
    label: id,
    health: { state: "ready" },
    item_count: items.filter((i) => i.backend === id).length,
  })),
  updates: items
    .filter((i) => ["archive", "music"].includes(i.name))
    .map((i) => ({
      name: i.name,
      item_id: i.id,
      backend: i.backend,
      current_version: i.version,
      new_version: i.name === "archive" ? "4.8.3" : "5.4",
      tier: "risky",
      download_bytes: null,
      needs_attention: false,
      is_security: false,
    })),
  runtimes: [
    ["node", "Node.js", "22.18.0"],
    ["python", "Python", "3.12.3"],
    ["rust", "Rust", "1.90.0"],
  ].map(([id, name, version]) => ({
    id: "runtime:" + id,
    name,
    version,
    path: "/usr/bin/" + id,
    extra_versions: [],
    category: "Language",
    status: "available",
    description: "Example runtime",
  })),
  cleaner: {
    total_safe_bytes: 364000000,
    categories: [
      ["Downloads", "Cached Ubuntu packages", 320000000],
      ["Thumbnails", "Cached file previews", 44000000],
    ].map(([title, description, size_bytes]) => ({
      title,
      description,
      size_bytes,
      id: title,
      requires_root: false,
      command: [],
      safe_to_clean: true,
    })),
  },
};
const destination = process.argv.includes("--public-demo")
  ? "demo-dist"
  : "public";
await mkdir(destination, { recursive: true });
try {
  await writeFile(destination + "/fixture.json", JSON.stringify(scan), {
    flag: "wx",
  });
} catch (error) {
  if (error.code !== "EEXIST" || destination !== "public") throw error;
  console.log(
    "Kept existing public/fixture.json. Move it aside to create sample data.",
  );
}

// Publish only the reviewed sample screenshot and share metadata in the web build.
if (destination === "demo-dist") {
  const home = "https://nishant-ng-bit.github.io/AppsManager/";
  const title = "AppsManager · Explore your Ubuntu apps";
  const description =
    "Compare apps from Ubuntu, Snap, Flatpak and AppImage and trace shared libraries. Try the read-only demo with sample data, no install needed.";
  await copyFile("docs/preview.png", destination + "/preview.png");
  const index = destination + "/index.html";
  const html = await readFile(index, "utf8");
  await writeFile(
    index,
    html.replace(
      "<title>AppsManager</title>",
      `<title>${title}</title>
    <meta name="description" content="${description}" />
    <link rel="canonical" href="${home}" />
    <meta property="og:type" content="website" />
    <meta property="og:title" content="${title}" />
    <meta property="og:description" content="${description}" />
    <meta property="og:url" content="${home}" />
    <meta property="og:image" content="${home}preview.png" />
    <meta property="og:image:alt" content="AppsManager comparing source, size and version for fictional Ubuntu apps." />
    <meta name="twitter:card" content="summary_large_image" />`,
    ),
  );
}
