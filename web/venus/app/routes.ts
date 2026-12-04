import { type RouteConfig, index, layout, route } from "@react-router/dev/routes";

export default [
  route("login", "routes/login.tsx"),
  route("share/:slug", "routes/share.tsx"),

  layout("components/Shell.tsx", [
    index("routes/index.tsx"),
    route("dashboard", "routes/dashboard.tsx"),
    route("websites", "routes/websites.tsx"),
    route("websites/:websiteId", "routes/website.overview.tsx"),
    route("websites/:websiteId/realtime", "routes/website.realtime.tsx"),
    route("websites/:websiteId/sessions", "routes/website.sessions.tsx"),
    route("websites/:websiteId/events", "routes/website.events.tsx"),
    route("websites/:websiteId/breakdown", "routes/website.breakdown.tsx"),
    route("websites/:websiteId/goals", "routes/website.goals.tsx"),
    route("websites/:websiteId/funnels", "routes/website.funnels.tsx"),
    route("websites/:websiteId/journeys", "routes/website.journeys.tsx"),
    route("websites/:websiteId/retention", "routes/website.retention.tsx"),
    route("websites/:websiteId/replays", "routes/website.replays.tsx"),
    route("websites/:websiteId/heatmaps", "routes/website.heatmaps.tsx"),
    route("websites/:websiteId/segments", "routes/website.segments.tsx"),
    route("websites/:websiteId/utm", "routes/website.utm.tsx"),
    route("websites/:websiteId/revenue", "routes/website.revenue.tsx"),
    route("websites/:websiteId/attribution", "routes/website.attribution.tsx"),
    route("websites/:websiteId/performance", "routes/website.performance.tsx"),
    route("websites/:websiteId/errors", "routes/website.errors.tsx"),
    route("websites/:websiteId/settings", "routes/website.settings.tsx"),
    route("links", "routes/links.tsx"),
    route("pixels", "routes/pixels.tsx"),
    route("boards", "routes/boards.tsx"),
    route("teams", "routes/teams.tsx"),
    route("settings", "routes/settings.tsx"),
    route("admin", "routes/admin.tsx"),
  ]),

  route("*", "routes/not-found.tsx"),
] satisfies RouteConfig;
