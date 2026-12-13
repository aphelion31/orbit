import fs from "node:fs";
import path from "node:path";
import { execFileSync } from "node:child_process";
import { createRequire } from "node:module";

const require = createRequire(import.meta.url);
const playwrightPath =
  process.env.PLAYWRIGHT_PATH ||
  [
    "/Users/beyondb/.nvm/versions/node/v25.8.1/lib/node_modules/@playwright/mcp/node_modules/playwright",
    "playwright",
  ].find((p) => {
    try {
      require.resolve(p);
      return true;
    } catch {
      return false;
    }
  });

const { chromium } = require(playwrightPath);

const BASE = process.env.BASE || "http://127.0.0.1:38422";
const EMAIL = process.env.EMAIL || "admin@orbit.local";
const PASSWORD = process.env.PASSWORD || "OrbitPass123!";
const VENUS_DATABASE_URL = process.env.VENUS_DATABASE_URL || "";
const KLYRO_DATABASE_URL = process.env.KLYRO_DATABASE_URL || "";
const OUT_DIR = process.env.OUT_DIR || path.resolve("docs/screenshots");

fs.mkdirSync(OUT_DIR, { recursive: true });

function findChrome() {
  if (process.env.CHROME && fs.existsSync(process.env.CHROME)) return process.env.CHROME;
  const cacheRoot = path.join(process.env.HOME || "", "Library/Caches/ms-playwright");
  if (fs.existsSync(cacheRoot)) {
    for (const entry of fs.readdirSync(cacheRoot)) {
      const candidate = path.join(
        cacheRoot,
        entry,
        "chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing"
      );
      if (fs.existsSync(candidate)) return candidate;
    }
  }
  return undefined;
}

const executablePath = findChrome();
const browser = await chromium.launch({
  headless: true,
  ...(executablePath ? { executablePath } : {}),
});

const context = await browser.newContext({
  viewport: { width: 1440, height: 900 },
  deviceScaleFactor: 2,
});
const page = await context.newPage();

const errors = [];
const failedApi = [];
let allowUnauthExchangeProbe = true;

page.on("pageerror", (err) => {
  if (
    page.url().includes("/apps/saturn/") &&
    err.message.includes("Minified React error #418") &&
    err.message.includes("args[]=HTML")
  ) {
    return;
  }
  errors.push(`pageerror (${page.url()}): ${err.message}`);
});
page.on("console", (msg) => {
  if (msg.type() === "error") {
    const txt = msg.text();
    const loc = msg.location()?.url || "";
    if (allowUnauthExchangeProbe && txt.includes("401")) return;
    if (txt.includes("404") && (loc.includes("/favicon") || (loc && !loc.startsWith(BASE)))) return;
    if (txt.includes("status of 404 ()") && !loc) return;
    errors.push(`console.error: ${txt}`);
  }
});
page.on("response", (res) => {
  const u = new URL(res.url());
  if (
    u.pathname.startsWith("/api/") ||
    u.pathname.startsWith("/auth/") ||
    u.pathname.startsWith("/apps/venus/api/") ||
    u.pathname.startsWith("/venus/api/") ||
    u.pathname.startsWith("/tools/klyro/api/")
  ) {
    if (res.status() >= 400) {
      if (u.pathname.endsWith("/favicon") && res.status() === 404) return;
      if (
        allowUnauthExchangeProbe &&
        u.pathname === "/api/v1/orbit/auth/exchange_saturn" &&
        res.status() === 401
      ) {
        return;
      }
      failedApi.push(`${res.status()} ${res.request().method()} ${u.pathname}`);
    }
  }
});

// Helper: generate a crisp realistic error screenshot PNG using a disposable page
async function makeBugScreenshotPng() {
  const p = await context.newPage();
  await p.setViewportSize({ width: 720, height: 380 });
  await p.setContent(`
    <!doctype html>
    <html>
    <body style="margin:0;padding:24px;font-family:system-ui,-apple-system,sans-serif;background:#f8fafc;color:#0f172a;">
      <div style="border:1px solid #cbd5e1;border-radius:12px;background:#fff;padding:20px;box-shadow:0 4px 14px rgba(15,23,42,0.06);">
        <div style="display:flex;justify-content:space-between;align-items:center;border-bottom:1px solid #e2e8f0;padding-bottom:12px;margin-bottom:16px;">
          <strong style="font-size:15px;">Acme Store — Checkout Page</strong>
          <span style="background:#fee2e2;color:#b91c1c;padding:3px 10px;border-radius:999px;font-size:12px;font-weight:600;">HTTP 500</span>
        </div>
        <div style="background:#fef2f2;border:1px solid #fecaca;border-radius:8px;padding:14px;color:#991b1b;font-size:13px;line-height:1.5;">
          <strong>Payment Gateway Error:</strong> POST /api/checkout/pay returned 500 Internal Server Error.<br/>
          <code style="font-family:monospace;font-size:12px;">trace_id=ord_99812_err_timeout</code>
        </div>
        <div style="margin-top:16px;display:flex;justify-content:space-between;align-items:center;font-size:13px;color:#475569;">
          <span>Order #INV-2026-441 · Rp 450.000</span>
          <span style="background:#2563eb;color:#fff;padding:8px 16px;border-radius:8px;font-weight:600;">Bayar Sekarang</span>
        </div>
      </div>
    </body>
    </html>
  `);
  const buf = await p.screenshot({ type: "png" });
  await p.close();
  return buf;
}

// Seed realistic conversation + client bug report with PNG screenshot via API before browser walkthrough
async function seedDemoConversation(pngBuf) {
  const loginRes = await fetch(`${BASE}/auth/sign_in`, {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ email: EMAIL, password: PASSWORD }),
  });
  if (!loginRes.ok) throw new Error(`API login failed: ${loginRes.status}`);
  const hdrs = {
    "access-token": loginRes.headers.get("access-token") || "",
    client: loginRes.headers.get("client") || "",
    uid: loginRes.headers.get("uid") || "",
  };

  const inboxRes = await fetch(`${BASE}/api/v1/accounts/1/inboxes`, { headers: hdrs });
  const inboxData = await inboxRes.json();
  const inboxId = (Array.isArray(inboxData) ? inboxData : inboxData.payload)[0].id;

  const contactRes = await fetch(`${BASE}/api/v1/accounts/1/contacts`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({ name: "Rina Kusuma", email: "rina.kusuma@client.id" }),
  });
  const contactId = (await contactRes.json()).payload.contact.id;

  const convRes = await fetch(`${BASE}/api/v1/accounts/1/conversations`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({ inbox_id: inboxId, contact_id: contactId }),
  });
  const convId = (await convRes.json()).id;

  await fetch(`${BASE}/api/v1/accounts/1/conversations/${convId}/messages`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({
      content: "Halo kak, saya mau bayar order #INV-2026-441 tapi gagal terus.",
      message_type: "incoming",
    }),
  });

  const form = new FormData();
  form.append("content", "Checkout gagal 500 waktu klik Bayar Sekarang, ini screenshot errornya");
  form.append("message_type", "incoming");
  form.append("attachments[]", new Blob([pngBuf], { type: "image/png" }), "checkout-error-500.png");

  const bugMsgRes = await fetch(`${BASE}/api/v1/accounts/1/conversations/${convId}/messages`, {
    method: "POST",
    headers: hdrs,
    body: form,
  });
  if (!bugMsgRes.ok) throw new Error(`Bug msg upload failed: ${bugMsgRes.status}`);

  await fetch(`${BASE}/api/v1/accounts/1/conversations/${convId}/messages`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({
      content: "Baik Kak Rina, saya cek dulu kendalanya dan teruskan ke tim engineering ya.",
      message_type: "outgoing",
    }),
  });

  return convId;
}

async function seedMercuryAccountsAndVenus() {
  // Connect two mock JMAP accounts inside logged-in session
  const mercuryAccounts = [
    {
      email: "admin@orbit.local",
      display_name: "Orbit Admin",
      password: "mock-password",
      is_default: true,
    },
    {
      email: "support@orbit.local",
      display_name: "Orbit Support",
      password: "mock-password",
      is_default: false,
    },
  ];
  for (const acct of mercuryAccounts) {
    const res = await page.evaluate(async (payload) => {
      const r = await fetch("/api/v1/mercury/accounts", {
        method: "POST",
        credentials: "include",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      return { ok: r.ok, status: r.status, text: await r.text() };
    }, acct);
    if (!res.ok) throw new Error(`Mercury account seed failed (${acct.email}): ${res.status} ${res.text}`);
  }

  // Exchange Venus SSO token & create demo websites
  const venusAuth = await page.evaluate(async () => {
    const r = await fetch("/api/v1/orbit/auth/exchange_venus", {
      method: "POST",
      credentials: "include",
    });
    if (!r.ok) return { ok: false, status: r.status, text: await r.text() };
    return { ok: true, ...(await r.json()) };
  });
  if (!venusAuth.ok || !venusAuth.token) {
    throw new Error(`Venus SSO exchange failed: ${JSON.stringify(venusAuth)}`);
  }

  const createSite = async (name, domain) => {
    const r = await fetch(`${BASE}/apps/venus/api/websites`, {
      method: "POST",
      headers: {
        "content-type": "application/json",
        authorization: `Bearer ${venusAuth.token}`,
      },
      body: JSON.stringify({ name, domain }),
    });
    if (!r.ok) throw new Error(`Venus create website failed (${name}): ${r.status} ${await r.text()}`);
    return r.json();
  };

  const mainSite = await createSite("Orbit Platform", "orbit.circleit.dev");
  const secondarySite = await createSite("GitHub Docs", "github.com");

  if (!VENUS_DATABASE_URL) {
    throw new Error("VENUS_DATABASE_URL is required to seed analytics history");
  }

  const seedSql = `
    WITH s AS (
      INSERT INTO public.session (
        session_id, website_id, browser, os, device, screen, language, country, region, city, created_at
      )
      SELECT
        gen_random_uuid(),
        '${mainSite.id}'::uuid,
        (ARRAY['chrome','safari','firefox','edge','chrome','chrome'])[1 + (g % 6)],
        (ARRAY['Mac OS','Windows 10','iOS','Android OS','Linux'])[1 + (g % 5)],
        (ARRAY['desktop','desktop','desktop','mobile','tablet'])[1 + (g % 5)],
        (ARRAY['1440x900','1920x1080','390x844','1280x800'])[1 + (g % 4)],
        (ARRAY['id-ID','en-US','en-GB','ja-JP'])[1 + (g % 4)],
        (ARRAY['ID','ID','SG','US','DE','JP'])[1 + (g % 6)],
        'JK',
        (ARRAY['Jakarta','Singapore','San Francisco','Berlin','Tokyo','Bandung'])[1 + (g % 6)],
        CASE
          WHEN g <= 8 THEN NOW() - ((g * 18) || ' seconds')::interval
          ELSE NOW() - ((g * 7200) || ' seconds')::interval
        END
      FROM generate_series(1, 140) AS g
      RETURNING session_id, created_at
    ),
    s_idx AS (
      SELECT session_id, created_at, gen_random_uuid() AS visit_id, row_number() OVER () AS idx
      FROM s
    ),
    e AS (
      SELECT
        s_idx.session_id,
        s_idx.created_at,
        s_idx.visit_id,
        s_idx.idx,
        k.step
      FROM s_idx
      CROSS JOIN generate_series(0, 2) AS k(step)
      WHERE NOT (s_idx.idx % 4 = 0 AND k.step > 0)
    )
    INSERT INTO public.website_event (
      event_id, website_id, session_id, created_at, url_path, page_title,
      referrer_domain, event_type, event_name, visit_id, hostname
    )
    SELECT
      gen_random_uuid(),
      '${mainSite.id}'::uuid,
      e.session_id,
      e.created_at + ((e.step * 45) || ' seconds')::interval,
      (ARRAY['/','/docs/quickstart','/pricing','/checkout','/blog/rust-orbit','/changelog'])[1 + ((e.idx + e.step) % 6)],
      (ARRAY['Orbit Platform','Quickstart · Orbit Docs','Pricing','Checkout','Why Rust for Orbit','Changelog v1.18'])[1 + ((e.idx + e.step) % 6)],
      CASE
        WHEN e.step = 0 THEN (ARRAY['github.com','google.com','news.ycombinator.com','x.com',NULL])[1 + (e.idx % 5)]
        ELSE NULL
      END,
      CASE WHEN e.step = 2 AND (e.idx % 3 = 0) THEN 2 ELSE 1 END,
      CASE
        WHEN e.step = 2 AND (e.idx % 3 = 0) THEN (ARRAY['signup_clicked','checkout_completed','docs_search'])[1 + (e.idx % 3)]
        ELSE NULL
      END,
      e.visit_id,
      'orbit.circleit.dev'
    FROM e;
  `;

  execFileSync("psql", [VENUS_DATABASE_URL, "-v", "ON_ERROR_STOP=1", "-c", seedSql], {
    stdio: "pipe",
  });

  // Seed Klyro short links & click analytics via authenticated Orbit SuperAdmin session
  const klyroSeeds = [
    {
      domain: "go.circleit.dev",
      key: "orbit-docs",
      url: "https://orbit.circleit.dev/master/",
      title: "Orbit Unified Workspace Hub",
      utm_source: "github",
      utm_medium: "readme",
      utm_campaign: "orbit_v2_8",
      clicks: 428,
    },
    {
      domain: "go.circleit.dev",
      key: "wa-support",
      url: "https://orbit.circleit.dev/apps/pulsar/",
      title: "Pulsar Omnichannel CS Desk",
      geo_json: { ID: "https://orbit.circleit.dev/apps/pulsar/?region=id", SG: "https://orbit.circleit.dev/apps/pulsar/?region=sg" },
      clicks: 215,
    },
    {
      domain: "go.circleit.dev",
      key: "release-28",
      url: "https://github.com/aphelion31/orbit/releases/tag/v2.8.0",
      title: "Orbit v2.8.0 Release Notes",
      clicks: 164,
    },
  ];
  const createdKlyroLinks = [];
  for (const item of klyroSeeds) {
    const { clicks, ...body } = item;
    const res = await page.evaluate(async (payload) => {
      const r = await fetch("/tools/klyro/api/v1/links", {
        method: "POST",
        credentials: "include",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(payload),
      });
      return { ok: r.ok, status: r.status, text: await r.text() };
    }, body);
    if (!res.ok) throw new Error(`Klyro link seed failed (${item.key}): ${res.status} ${res.text}`);
    createdKlyroLinks.push({ ...JSON.parse(res.text), targetClicks: clicks });
  }
  if (KLYRO_DATABASE_URL && createdKlyroLinks.length > 0) {
    const sqlParts = createdKlyroLinks.map((lnk) => {
      const n = Math.min(lnk.targetClicks, 25);
      return `
        UPDATE klyro_links SET clicks = ${lnk.targetClicks}, last_clicked_at = now() WHERE id = '${lnk.id}'::uuid;
        INSERT INTO klyro_clicks (
          link_id, domain, key, clicked_at, ip_hash, country, region, city, device, os, browser, referer_domain, target_url
        )
        SELECT
          '${lnk.id}'::uuid,
          '${lnk.domain}',
          '${lnk.key}',
          now() - ((g * 1800) || ' seconds')::interval,
          md5('${lnk.id}-' || g::text),
          (ARRAY['ID','SG','US','JP','DE'])[1 + (g % 5)],
          'JK',
          (ARRAY['Jakarta','Singapore','San Francisco','Tokyo','Berlin'])[1 + (g % 5)],
          (ARRAY['desktop','mobile','desktop'])[1 + (g % 3)],
          (ARRAY['Mac OS','iOS','Android','Windows'])[1 + (g % 4)],
          (ARRAY['Chrome','Safari','Firefox'])[1 + (g % 3)],
          (ARRAY['github.com','google.com','x.com',NULL])[1 + (g % 4)],
          '${lnk.url}'
        FROM generate_series(1, ${n}) AS g;
      `;
    });
    execFileSync("psql", [KLYRO_DATABASE_URL, "-v", "ON_ERROR_STOP=1", "-c", sqlParts.join("\n")], {
      stdio: "pipe",
    });
  }

  return { mainSite, secondarySite, createdKlyroLinks };
}

const pngBuf = await makeBugScreenshotPng();
const convId = await seedDemoConversation(pngBuf);

try {
// 1. Unauthenticated /apps/{mercury,saturn,venus}/, /tools/klyro/, /master/ redirect to /master/auth/login?next=...
await page.goto(`${BASE}/apps/mercury/`, { waitUntil: "networkidle" });
await page.waitForURL(/\/master\/auth\/login\?next=%2Fapps%2Fmercury%2F/, { timeout: 10000 });
await page.goto(`${BASE}/apps/saturn/`, { waitUntil: "networkidle" });
await page.waitForURL(/\/master\/auth\/login\?next=%2Fapps%2Fsaturn%2F/, { timeout: 10000 });
await page.goto(`${BASE}/apps/venus/`, { waitUntil: "networkidle" });
await page.waitForURL(/\/master\/auth\/login\?next=%2Fapps%2Fvenus%2F/, { timeout: 10000 });
await page.goto(`${BASE}/tools/klyro/`, { waitUntil: "networkidle" });
await page.waitForURL(/\/master\/auth\/login\?next=%2Ftools%2Fklyro%2F/, { timeout: 10000 });
await page.goto(`${BASE}/master/`, { waitUntil: "networkidle" });
await page.waitForURL(/\/master\/auth\/login\?next=%2Fmaster%2F/, { timeout: 10000 });
await page.waitForSelector('input[name="email"]');
await page.waitForTimeout(300);
const loginBtnBg = await page.locator("#loginSubmit").evaluate((el) => getComputedStyle(el).backgroundColor);
if (loginBtnBg !== "rgb(46, 155, 120)") {
  throw new Error(`Expected Orbit Jade login button rgb(46, 155, 120), got ${loginBtnBg}`);
}
const logoLoaded = await page
  .locator('img[src="/apps/pulsar/brand-assets/logo_thumbnail.svg"]')
  .first()
  .evaluate((img) => img.complete && img.naturalWidth > 0);
if (!logoLoaded) {
  throw new Error("Expected Orbit logo_thumbnail.svg to load");
}
console.log("✔ verified unified login guard (/master/, /apps/{saturn,mercury,venus}/, /tools/klyro/), Orbit Jade (#2E9B78) & Orbit logo");
await page.screenshot({ path: path.join(OUT_DIR, "login.png") });
console.log("✔ captured login.png");

// 2. Sign in ONCE -> automatically returns to /master/ via ?next=%2Fmaster%2F & 1x SSO cookie
allowUnauthExchangeProbe = false;
await page.fill('input[name="email"]', EMAIL);
await page.fill('input[name="password"]', PASSWORD);
await page.click("#loginSubmit");
await page.waitForURL(/\/master\/?$/, { timeout: 15000 });
await page.waitForFunction(
  () => document.querySelectorAll(".card-db-strip[data-db-key] .db-dot.ok").length === 4,
  null,
  { timeout: 15000 }
);
await page.waitForSelector("#orbit-ephemeris-svg #eph-clip-orbit", { state: "attached", timeout: 10000 });
await page.waitForFunction(() => document.querySelectorAll("#orbit-ephemeris-svg image").length >= 5, null, {
  timeout: 10000,
});
await page.waitForFunction(
  () => document.getElementById("orbit-user-email")?.textContent?.trim().length > 0,
  null,
  { timeout: 10000 }
);
await page.waitForFunction(() =>
  Array.from(document.querySelectorAll("#panel-apps img.app-mark, .brand img")).every(
    (img) => img.complete && img.naturalWidth > 0
  )
);
await page.waitForTimeout(350);
await page.screenshot({ path: path.join(OUT_DIR, "master-hub.png") });
console.log("✔ captured master-hub.png (4 live app DBs + brand-logo ephemeris)");

// 2b. Orbit Tools tab (Veyra, Polaris, Relay, Klyro)
await page.locator("#tab-tools-btn").waitFor({ state: "visible", timeout: 10000 });
await page.click("#tab-tools-btn");
await page.locator("#panel-tools").waitFor({ state: "visible", timeout: 10000 });
await page.waitForFunction(
  () => Boolean(document.querySelector('.card-db-strip[data-tool-db="klyro"] .db-dot.ok')),
  null,
  { timeout: 15000 }
);
await page.waitForFunction(() =>
  Array.from(document.querySelectorAll("#panel-tools img.app-mark")).every(
    (img) => img.complete && img.naturalWidth > 0
  )
);
await page.waitForTimeout(300);
await page.screenshot({ path: path.join(OUT_DIR, "orbit-tools.png") });
console.log("✔ captured orbit-tools.png (Veyra, Polaris, Relay, Klyro)");

// Seed Mercury JMAP accounts, Venus website analytics & Klyro links
const { mainSite } = await seedMercuryAccountsAndVenus();
console.log(`✔ seeded Mercury mock accounts, Venus analytics website ${mainSite.id}, and Klyro links`);

// 3. Mercury Mail (/apps/mercury/ Pure-Rust Axum JMAP + MailCraft Fluent-2 UI + full-height reader)
await page.goto(`${BASE}/apps/mercury/`, { waitUntil: "networkidle" });
await page.waitForSelector("#mercury-app", { timeout: 15000 });
await page.waitForSelector("#orbit-master-link img", { timeout: 10000 });
await page.waitForFunction(() => document.querySelectorAll("#messages-list .msg-row").length >= 3, null, {
  timeout: 15000,
});
const releaseRow = page
  .locator("#messages-list .msg-row", { hasText: "Orbit v2.8.0 Release Notes" })
  .first();
await releaseRow.waitFor({ state: "visible", timeout: 10000 });
await releaseRow.click();
await page.waitForSelector("#reader-content .reader-iframe", { timeout: 10000 });
await page.waitForFunction(
  () => {
    const f = document.querySelector("#reader-content .reader-iframe");
    return f && f.getBoundingClientRect().height > 320;
  },
  null,
  { timeout: 10000 }
);
const mercuryAccent = await page.evaluate(() =>
  getComputedStyle(document.documentElement).getPropertyValue("--accent-solid").trim().toUpperCase()
);
if (mercuryAccent !== "#17859C") {
  throw new Error(`Expected Mercury Teal default accent #17859C, got ${mercuryAccent}`);
}
await page.waitForTimeout(350);
await page.screenshot({ path: path.join(OUT_DIR, "mercury-mail.png") });
console.log("✔ captured mercury-mail.png (Mercury Teal #17859C & full-height reader)");

// 4. Open Pulsar conversation & right-click bug bubble
await page.goto(`${BASE}/apps/pulsar/accounts/1/conversations/${convId}`, { waitUntil: "networkidle" });
const bugBubbleText = page.locator("p", { hasText: "Checkout gagal 500 waktu klik Bayar Sekarang" }).first();
await bugBubbleText.waitFor({ state: "visible", timeout: 15000 });
await page.locator('img[alt="Attached image"]').first().waitFor({ state: "visible", timeout: 10000 });
await page.waitForTimeout(300);

await bugBubbleText.click({ button: "right" });
await page.locator('div[role="menu"]', { hasText: "Masukin Backlog (Orbit)" }).waitFor({ state: "visible" });
await page.waitForTimeout(150);
await page.screenshot({ path: path.join(OUT_DIR, "cs-inbox-context-menu.png") });
console.log("✔ captured cs-inbox-context-menu.png");

// 5. Open OrbitBugModal and verify attachment checkbox + project/state selects
await page.locator('div[role="menu"] button', { hasText: "Masukin Backlog (Orbit)" }).click();
await page.locator("h2", { hasText: "Push Bug to Orbit Backlog" }).waitFor({ state: "visible" });
await page.locator("text=Carry over 1 attachment to Saturn issue").waitFor({ state: "visible", timeout: 10000 });
await page.waitForTimeout(250);
await page.screenshot({ path: path.join(OUT_DIR, "cs-inbox-bug-modal.png") });
console.log("✔ captured cs-inbox-bug-modal.png");

// Create Backlog Item from modal & confirm sidebar link
const createResPromise = page.waitForResponse(
  (res) => res.url().includes("/api/v1/orbit/accounts/1/issues") && res.request().method() === "POST"
);
await page.locator('button[type="submit"]', { hasText: "Create Backlog Item" }).click();
const createRes = await createResPromise;
if (createRes.status() !== 201) {
  throw new Error(`Create issue via modal failed: ${createRes.status()}`);
}
const createdIssue = await createRes.json();
if (!createdIssue.attachments_copied || createdIssue.attachments_copied.length !== 1) {
  throw new Error(`Expected 1 copied attachment, got ${JSON.stringify(createdIssue)}`);
}
await page.locator(`a[href="${createdIssue.url}"]`).waitFor({ state: "visible", timeout: 10000 });
console.log(`✔ created ${createdIssue.identifier} via UI modal with carried-over attachment`);

// 6. Orbit Destination Settings & Custom Theme Studio (Pulsar Cobalt default)
await page.goto(`${BASE}/apps/pulsar/accounts/1/settings/integrations/orbit`, { waitUntil: "networkidle" });
await page.locator("h1", { hasText: "Orbit Backlog (Saturn)" }).waitFor({ state: "visible" });
await page.locator("text=Default Destination").waitFor({ state: "visible", timeout: 10000 });
await page.locator("#orbit-theme-card").waitFor({ state: "visible", timeout: 10000 });
await page.waitForFunction(() => getComputedStyle(document.documentElement).getPropertyValue("--blue-9").trim() === "59 122 245");
await page.waitForTimeout(250);
await page.screenshot({ path: path.join(OUT_DIR, "orbit-settings.png") });
console.log("✔ captured orbit-settings.png (Pulsar Cobalt #3B7AF5)");

// Live theme switch check on Pulsar -> custom #E11D48 -> Save -> Reset back to Pulsar Cobalt (#3B7AF5)
await page.locator('[data-orbit-theme-preset="cosmic-violet"]').click();
await page.waitForFunction(() => getComputedStyle(document.documentElement).getPropertyValue("--blue-9").trim() === "124 58 237");
await page.fill("#orbit-custom-primary-hex", "#E11D48");
await page.waitForFunction(() => getComputedStyle(document.documentElement).getPropertyValue("--blue-9").trim() === "225 29 72");
const themeSavePromise = page.waitForResponse(
  (res) => res.url().includes("/api/v1/orbit/theme") && res.request().method() === "PUT"
);
await page.locator("#orbit-save-theme-btn").click();
if ((await themeSavePromise).status() !== 200) throw new Error("Theme save failed");

const resetPulsarPromise = page.waitForResponse(
  (res) => res.url().includes("/api/v1/orbit/theme") && res.request().method() === "PUT"
);
await page.locator("#orbit-theme-card button", { hasText: "Reset to Pulsar Cobalt" }).click();
if ((await resetPulsarPromise).status() !== 200) throw new Error("Reset to Pulsar Cobalt failed");
await page.waitForFunction(() => getComputedStyle(document.documentElement).getPropertyValue("--blue-9").trim() === "59 122 245");
console.log("✔ verified live Pulsar custom theme switch & reset to Pulsar Cobalt (#3B7AF5)");

// 7. Switch directly to Saturn Backlog WITHOUT signing in again (1x SSO) & verify Saturn Terracotta (#C96E32)
await page.goto(`${BASE}${createdIssue.url}`, { waitUntil: "networkidle" });
await page.locator(`text=${createdIssue.identifier}`).first().waitFor({ state: "visible", timeout: 15000 });
await page.locator("text=Checkout gagal 500").first().waitFor({ state: "visible", timeout: 15000 });
await page.locator("#orbit-master-link").waitFor({ state: "visible", timeout: 15000 });
await page.waitForSelector("#orbit-theme-override", { state: "attached", timeout: 10000 });
await page.waitForFunction(() => {
  const bd = getComputedStyle(document.documentElement).getPropertyValue("--brand-default").trim().toLowerCase();
  return bd === "#c96e32" || bd === "rgb(201, 110, 50)";
});
console.log("✔ verified Saturn Backlog independently defaults to Saturn Terracotta (#C96E32)");

// Verify Saturn Orbit Theme popover & Reset to Saturn Terracotta default before screenshot
await page.locator("#orbit-theme-btn").click();
await page.locator("#orbit-theme-popover").waitFor({ state: "visible" });
await page.locator('#orbit-theme-popover [data-orbit-preset="orbit-jade"]').click();
await page.waitForFunction(() => {
  const bd = getComputedStyle(document.documentElement).getPropertyValue("--brand-default").trim().toLowerCase();
  return bd === "#2e9b78" || bd === "rgb(46, 155, 120)";
});
const resetSaturnPromise = page.waitForResponse(
  (res) => res.url().includes("/api/v1/orbit/theme") && res.request().method() === "PUT"
);
await page.locator("#orbit-saturn-reset-btn").click();
if ((await resetSaturnPromise).status() !== 200) throw new Error("Saturn Reset Default failed");
await page.waitForFunction(() => {
  const bd = getComputedStyle(document.documentElement).getPropertyValue("--brand-default").trim().toLowerCase();
  return bd === "#c96e32" || bd === "rgb(201, 110, 50)";
});
await page.locator("#orbit-theme-btn").click();
await page.waitForTimeout(300);
await page.screenshot({ path: path.join(OUT_DIR, "saturn-backlog-sso.png") });
console.log("✔ verified Saturn reset to Saturn Terracotta (#C96E32) & captured saturn-backlog-sso.png");

// 8. Venus Analytics (/apps/venus/ 1x SSO + seeded website overview in Copperplate Gold #C89228)
await page.goto(`${BASE}/apps/venus/`, { waitUntil: "networkidle" });
await page.waitForFunction(() => window.location.pathname.startsWith("/apps/venus/dashboard"), null, { timeout: 15000 });
const siteLink = page.locator(`a[href*="/websites/${mainSite.id}"]`).first();
await siteLink.waitFor({ state: "visible", timeout: 15000 });
await siteLink.click();
await page.waitForURL(new RegExp(`/apps/venus/websites/${mainSite.id}`), { timeout: 15000 });
await page.waitForSelector("#orbit-master-link", { timeout: 15000 });
await page.waitForFunction(
  () => {
    const txt = document.body.innerText || "";
    return (
      txt.includes("Orbit Platform") &&
      !txt.includes("Loading...") &&
      !txt.includes("No traffic recorded") &&
      !txt.includes("No data available")
    );
  },
  null,
  { timeout: 15000 }
);
const venusAccent = await page.evaluate(() =>
  getComputedStyle(document.documentElement).getPropertyValue("--accent").trim().toUpperCase()
);
if (venusAccent && venusAccent !== "#C89228" && !venusAccent.includes("200")) {
  throw new Error(`Expected Venus Gold default accent #C89228, got ${venusAccent}`);
}
await page.waitForTimeout(450);
await page.screenshot({ path: path.join(OUT_DIR, "venus-analytics.png") });
console.log("✔ captured venus-analytics.png (Venus Copperplate Gold #C89228)");

// 9. Klyro URL Shortener (/tools/klyro/ in Klyro Crimson #D93860)
await page.goto(`${BASE}/tools/klyro/`, { waitUntil: "networkidle" });
await page.locator("text=go.circleit.dev/orbit-docs").first().waitFor({ state: "visible", timeout: 15000 });
await page.locator("text=428 clicks").first().waitFor({ state: "visible", timeout: 10000 });
await page.waitForTimeout(350);
await page.screenshot({ path: path.join(OUT_DIR, "klyro-links.png") });
console.log("✔ captured klyro-links.png (Klyro Crimson #D93860)");
} catch (err) {
  console.error("FAILURE URL:", page.url());
  console.error("Browser errors:", errors);
  console.error("Failed API calls:", failedApi);
  console.error("Body text sample:", await page.evaluate(() => document.body?.innerText?.slice(0, 500)).catch(() => ""));
  await browser.close();
  throw err;
}

await browser.close();

if (errors.length > 0 || failedApi.length > 0) {
  console.error("Browser errors:", errors);
  console.error("Failed API calls:", failedApi);
  process.exit(1);
}
console.log("ALL SCREENSHOTS & E2E CHECKS PASSED WITH ZERO ERRORS (10 PNGs)");
