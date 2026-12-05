import { reactRouter } from "@react-router/dev/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

const api = process.env.VENUS_URL ?? "http://127.0.0.1:3000";

export default defineConfig({
  base: "/apps/venus/",
  plugins: [tailwindcss(), reactRouter()],
  resolve: { tsconfigPaths: true },
  server: {
    proxy: {
      "/apps/venus/api": api,
      "/apps/venus/script.js": api,
      "/apps/venus/recorder.js": api,
      "/apps/venus/q": api,
      "/apps/venus/p": api,
      "/apps/venus/mcp": api,
      "/apps/venus/compat": api,
      "/apps/venus/health": api,
      "/apps/venus/ready": api,
      "/api": api,
    },
  },
});
