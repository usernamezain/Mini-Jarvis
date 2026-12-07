import { defineConfig } from "vite";
import { resolve } from "node:path";

export default defineConfig({
  root: "src",
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
  },
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: ["es2022", "chrome120"],
    minify: "esbuild",
    rollupOptions: {
      input: {
        mascot: resolve(__dirname, "src/mascot.html"),
        menu: resolve(__dirname, "src/menu.html"),
        listening: resolve(__dirname, "src/listening.html"),
        panel: resolve(__dirname, "src/panel.html"),
        do: resolve(__dirname, "src/do.html"),
        settings: resolve(__dirname, "src/settings.html"),
        notes: resolve(__dirname, "src/notes.html"),
        overlay: resolve(__dirname, "src/overlay.html"),
        toast: resolve(__dirname, "src/toast.html"),
        confirm: resolve(__dirname, "src/confirm.html"),
      },
    },
  },
});
