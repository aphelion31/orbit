import { reactRouter } from "@react-router/dev/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

const api = process.env.KLYRO_API_ORIGIN ?? "http://127.0.0.1:3000";

export default defineConfig({
  base: "/tools/klyro/",
  plugins: [tailwindcss(), reactRouter()],
  resolve: { tsconfigPaths: true },
  server: {
    proxy: {
      "/tools/klyro/api": api,
      "/tools/klyro/s": api,
      "/tools/klyro/public": api,
      "/tools/klyro/health": api,
      "/api": api,
    },
  },
});
