import { display, portable, shortcut } from "./items";
import type { Item } from "./types";

export const sources = {
  apt: { label: "Ubuntu", color: "#6265df" },
  snap: { label: "Snap", color: "#139985" },
  flatpak: { label: "Flatpak", color: "#318ddd" },
  image: { label: "AppImage", color: "#db8b31" },
  other: { label: "Other", color: "#979daf" },
};
export type SourceKey = keyof typeof sources;
export function sourceKey(item: Item): SourceKey {
  if (portable(item)) return "image";
  switch (item.backend) {
    case "apt":
    case "snap":
    case "flatpak":
      return item.backend;
    default:
      return "other";
  }
}

export function summarize(apps: Item[]) {
  const groups = new Map<
    SourceKey,
    { count: number; bytes: number; known: number }
  >();
  const names = new Map<string, number>();
  let total = 0;
  let unknown = 0;
  for (const item of apps) {
    const key = sourceKey(item);
    const group = groups.get(key) ?? { count: 0, bytes: 0, known: 0 };
    group.count++;
    if (item.size_bytes == null) unknown++;
    else {
      group.known++;
      group.bytes += item.size_bytes;
      total += item.size_bytes;
    }
    groups.set(key, group);
    if (!shortcut(item)) {
      const name = display(item).toLowerCase();
      names.set(name, (names.get(name) ?? 0) + 1);
    }
  }
  const repeated = (item: Item) =>
    !shortcut(item) && (names.get(display(item).toLowerCase()) ?? 0) > 1;
  return { groups, total, unknown, repeated };
}
