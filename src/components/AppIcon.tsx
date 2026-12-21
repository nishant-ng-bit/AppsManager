import { useState } from "react";
import "./AppIcon.css";

interface Props {
  icon?: string | null;
  name: string;
  category?: string | null;
  size?: number;
}

export function AppIcon({ icon, name, size = 40 }: Props) {
  const [loadError, setLoadError] = useState(false);

  const initial = (name || "?").trim().charAt(0).toUpperCase();

  // Pick a subtle gradient color based on the first character
  const hue = ((name.charCodeAt(0) || 0) * 37) % 360;

  if (icon && !loadError && icon.startsWith("data:image/")) {
    return (
      <div
        className="app-icon-wrapper"
        style={{ width: size, height: size, minWidth: size }}
      >
        <img
          src={icon}
          alt=""
          className="app-icon-img"
          onError={() => setLoadError(true)}
          loading="lazy"
        />
      </div>
    );
  }

  // Fallback SVG glyph or stylized letter
  return (
    <div
      className="app-icon-fallback"
      style={{
        width: size,
        height: size,
        minWidth: size,
        background: `linear-gradient(135deg, hsl(${hue}, 45%, 22%), hsl(${hue}, 30%, 14%))`,
        borderColor: `hsl(${hue}, 40%, 35%)`,
      }}
      aria-hidden="true"
    >
      <span className="app-icon-initial">{initial}</span>
    </div>
  );
}
