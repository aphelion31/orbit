import { type RouteConfig, index, layout, route } from "@react-router/dev/routes";

export default [
  layout("components/Shell.tsx", [
    index("routes/index.tsx"),
    route("analytics", "routes/analytics.tsx"),
    route("links/:linkId", "routes/link.analytics.tsx"),
    route("domains", "routes/domains.tsx"),
    route("library", "routes/library.tsx"),
    route("settings", "routes/settings.tsx"),
  ]),
  route("*", "routes/not-found.tsx"),
] satisfies RouteConfig;
