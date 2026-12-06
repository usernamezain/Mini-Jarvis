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
        panel: resolve(__dirname, "src/panel.html"),
        overlay: resolve(__dirname, "src/overlay.html"),
        toast: resolve(__dirname, "src/toast.html"),
      },
    },
  },
});
