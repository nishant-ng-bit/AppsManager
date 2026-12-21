import { defineConfig } from "vite";
import { version } from "./package.json";
import react from "@vitejs/plugin-react";

// Tauri serves the frontend from a fixed port and needs the dev server to fail loudly
// rather than silently hop to another one, or the window loads nothing.
export default defineConfig({
  base: "./",
  define: { __APP_VERSION__: JSON.stringify(version) },
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      // Rust changes are handled by cargo's own watcher; letting Vite watch these too
      // causes a reload storm during `tauri dev`.
      ignored: ["**/src-tauri/**", "**/core/**", "**/target/**"],
    },
  },
  build: {
    outDir: "dist",
    // public/fixture.json may hold a private developer inventory.
    copyPublicDir: false,
    // WebKitGTK 2.52 supports current syntax; no need to down-level.
    target: "safari18",
    sourcemap: false,
  },
});
