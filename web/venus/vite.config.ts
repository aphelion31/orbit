import { reactRouter } from "@react-router/dev/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

const api = process.env.VENUS_URL ?? "http://127.0.0.1:3000";

export default defineConfig({
  base: "/venus/",
  plugins: [tailwindcss(), reactRouter()],
  resolve: { tsconfigPaths: true },
  server: {
    proxy: {
      "/venus/api": api,
      "/venus/script.js": api,
      "/venus/recorder.js": api,
      "/venus/q": api,
      "/venus/p": api,
      "/venus/mcp": api,
      "/venus/compat": api,
      "/venus/health": api,
      "/venus/ready": api,
      "/api": api,
    },
  },
});
