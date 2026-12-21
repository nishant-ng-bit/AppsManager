import type { Action, Item, Update } from "./types";

export type SelectItem = (item: Item, action?: Action) => void;
export type InstallFile = (item?: Item) => void;
export const portable = (i: Item) => i.id.startsWith("appimage:");
export const shortcut = (i: Item) => i.id.startsWith("shortcut:");
export const locked = (i: Item) => i.safety.tier === "protected";
export const isContainer = (i: Item) =>
  i.backend === "docker" || i.backend === "podman";
export const isRuntimeItem = (i: Item) =>
  isContainer(i) || i.backend === "systemd";
export const removable = (i: Item) =>
  !locked(i) &&
  i.backend !== "systemd" &&
  !i.is_running &&
  (i.backend !== "local" || shortcut(i) || portable(i)) &&
  !(i.backend === "snap" && i.is_enabled === false && i.toggle !== "none");
export const removalLabel = (i: Item) =>
  shortcut(i)
    ? "Remove shortcut"
    : isContainer(i)
      ? i.is_running == null
        ? "Remove image"
        : "Remove container"
      : i.install_reason === "residual"
        ? "Clear settings"
        : i.backend === "snap" && i.toggle === "none"
          ? "Remove old version"
          : "Uninstall";
export const canUpdate = (i: Item, u?: Update) =>
  !locked(i) &&
  !u?.needs_attention &&
  (!!u || ["npm", "pnpm", "pipx"].includes(i.backend));
export const supportsFile = (i: Item) =>
  portable(i) || (i.backend === "apt" && !locked(i) && i.is_application);

const services: Record<string, string> = {
  docker: "Docker Engine",
  "docker-desktop": "Docker Desktop",
  containerd: "Container runtime",
  podman: "Podman",
  NetworkManager: "Network connections",
  bluetooth: "Bluetooth",
  cups: "Printing",
  ssh: "Remote login (SSH)",
  sshd: "Remote login (SSH)",
  "gnome-remote-desktop": "Remote desktop",
  cron: "Scheduled tasks",
  mysql: "MySQL",
  postgresql: "PostgreSQL",
  nginx: "Nginx",
  apache2: "Apache web server",
  "redis-server": "Redis",
  mongod: "MongoDB",
  ufw: "Firewall",
  snapd: "Snap apps",
  "unattended-upgrades": "Automatic security updates",
  "power-profiles-daemon": "Power modes",
  "avahi-daemon": "Local network discovery",
  "systemd-resolved": "Network name lookup",
  pipewire: "Audio and video",
  "pipewire-pulse": "Audio compatibility",
  wireplumber: "Audio devices",
  colord: "Display colors",
  "switcheroo-control": "Graphics switching",
  ModemManager: "Mobile broadband",
};
export const commonService = (item: Item) =>
  item.backend === "systemd" &&
  Object.hasOwn(services, item.name.replace(/\.service$/, ""));
export function display(i: Item) {
  if (i.backend === "systemd") {
    const short = i.name.replace(/\.service$/, "");
    return (
      (Object.hasOwn(services, short) && services[short]) ||
      i.summary?.replace(/\.service$/, "") ||
      short
    ).replace(/\s+Service$/i, "");
  }
  if (isContainer(i) && i.is_running != null)
    return i.name.replace(/[_-]+/g, " ");
  return (i.display_name || i.name).replace(/\s*\(AppImage\)$/i, "");
}
export function source(i: Item) {
  if (i.backend === "flatpak") {
    const scope = i.id.slice("flatpak:".length).split("/")[0];
    return scope ? "Flatpak · " + scope : "Flatpak";
  }
  if (portable(i)) return "AppImage";
  if (shortcut(i))
    return i.safety.headline === "Broken shortcut"
      ? "Broken shortcut"
      : "Menu shortcut";
  if (i.backend === "systemd")
    return i.id.startsWith("systemd:user:") ? "Your session" : "System service";
  return (
    (
      {
        apt: "Ubuntu package",
        snap: "Snap",
        local: "External app",
        docker: "Docker",
        podman: "Podman",
        cargo: "Cargo",
      } as Record<string, string>
    )[i.backend] ?? i.backend
  );
}
export function matches(i: Item, search: string) {
  const haystack = [
    display(i),
    i.name,
    i.summary,
    i.version,
    source(i),
    i.backend,
  ]
    .join(" ")
    .toLowerCase();
  return search
    .toLowerCase()
    .trim()
    .split(/\s+/)
    .every((word) => haystack.includes(word));
}
export function serviceState(i: Item) {
  if (i.is_running === null) return "Image";
  if (i.is_running) return "Running";
  switch (i.safety.headline) {
    case "Task failed":
    case "Failed":
      return "Failed";
    case "One-time task":
      return "Idle";
    case "Completed":
      return "Completed";
    case "Masked":
      return "Blocked";
    case "Unavailable":
      return "Unavailable";
    default:
      return "Stopped";
  }
}
export function explanation(i: Item) {
  if (i.backend === "systemd") {
    switch (i.safety.headline) {
      case "Task failed":
        return "This one-time task failed. Check Ubuntu’s Logs app for details.";
      case "Completed":
        return "This task finished. It can run again when needed.";
      case "One-time task":
        return "This task runs when needed and closes automatically.";
      case "Unavailable":
        return "Ubuntu couldn’t load this service.";
    }
  }
  if (i.backend === "flatpak")
    return "Read only. Use your Flatpak software center to update or remove this app.";
  if (locked(i)) {
    if (i.backend === "systemd")
      return i.safety.headline === "Masked"
        ? "Ubuntu has blocked this service from starting."
        : "Changing this service could interrupt your session or essential functions.";
    if (i.is_application)
      return "Ubuntu or another app needs this component. Uninstall is blocked.";
    return i.safety.headline + ". Changes are blocked here.";
  }
  if (shortcut(i))
    return i.safety.headline === "Broken shortcut"
      ? "The app file is missing. You can remove the shortcut."
      : "Only the shortcut is linked to your account. Removing it keeps the app installed.";
  if (portable(i)) return "";
  if (i.backend === "local")
    return "Use the original software manager to change this app.";
  if (i.backend === "snap" && !i.is_enabled && i.toggle !== "none")
    return "Enable this app before uninstalling it.";
  if (i.required_by.length)
    return i.required_by.length === 1
      ? "One other package may need this."
      : i.required_by.length + " packages may need this.";
  if (i.is_running && isContainer(i))
    return "Stop the container before removing it.";
  if (i.name === "docker.service")
    return i.is_running
      ? "Stopping Docker can interrupt running containers."
      : "Start Docker to see your containers.";
  if (i.backend === "systemd" && i.safety.headline === "Failed")
    return "This service failed to start.";
  if (!i.is_application && !isRuntimeItem(i)) return i.safety.headline;
  return "";
}
