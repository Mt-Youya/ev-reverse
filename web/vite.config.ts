import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// The progress API lives in the Python server (tools/progress_server.py);
// in dev we proxy /api there so the page is same-origin and needs no CORS.
export default defineConfig({
  plugins: [react()],
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:8787",
        changeOrigin: false,
      },
    },
  },
});
