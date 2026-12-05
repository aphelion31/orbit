import { reactRouter } from "@react-router/dev/vite";
import tailwindcss from "@tailwindcss/vite";
import { defineConfig } from "vite";

const api = process.env.PULSAR_URL ?? "http://127.0.0.1:3000";

export default defineConfig(({ isSsrBuild }) => ({
  base: "/apps/pulsar/",
  plugins: [tailwindcss(), reactRouter()],
  resolve: { tsconfigPaths: true },
  build: {
    ...(!isSsrBuild
      ? {
          rolldownOptions: {
            output: {
              codeSplitting: {
                minSize: 20_000,
                groups: [
                  {
                    name: "react-vendor",
                    priority: 40,
                    test: /node_modules[\\/](react|react-dom|react-router|scheduler)[\\/]/,
                  },
                  {
                    name: "lucide-icons",
                    priority: 35,
                    test: /node_modules[\\/]lucide-react[\\/]/,
                  },
                  {
                    name: "vendor",
                    priority: 25,
                    test: /node_modules[\\/]/,
                  },
                  {
                    name: "shell-inbox",
                    priority: 20,
                    test: /app[\\/](routes[\\/](shell|index|inbox)\.tsx|components[\\/]next[\\/](sidebar[\\/]|conversation[\\/]|CommandBar|KeyboardShortcutsModal|RichTextEditor)|lib[\\/](api|cable|format|markdown|orbitTheme|lucideMap))/,
                  },
                  {
                    name: "ui-shared",
                    priority: 10,
                    minShareCount: 2,
                    test: /app[\\/]/,
                  },
                ],
              },
            },
          },
        }
      : {}),
  },
  // dev: proxy API, auth, websocket and files to a running pulsar binary
  server: {
    proxy: {
      "/api": api,
      "/auth": api,
      "/rails": api,
      "/cable": { target: api, ws: true },
    },
  },
}));
