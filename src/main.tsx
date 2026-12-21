import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import "./styles/base.css";
import "./styles/desktop.css";

/**
 * Follow the desktop's light/dark preference. WebKitGTK reports the GTK theme through
 * `prefers-color-scheme`, so the app matches the rest of the session without needing a
 * setting of its own.
 */
function applyTheme(dark: boolean) {
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

const media = window.matchMedia("(prefers-color-scheme: light)");
applyTheme(!media.matches);
media.addEventListener("change", (e) => applyTheme(!e.matches));

const root = document.getElementById("root");
if (!root) throw new Error("missing #root");

ReactDOM.createRoot(root).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
