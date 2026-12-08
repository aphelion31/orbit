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

const BASE = process.env.BASE || "http://127.0.0.1:38423";
const EMAIL = process.env.EMAIL || "admin@orbit.local";
const PASSWORD = process.env.PASSWORD || "OrbitPass123!";
const VENUS_DATABASE_URL = process.env.VENUS_DATABASE_URL || "";
const KLYRO_DATABASE_URL = process.env.KLYRO_DATABASE_URL || "";
const RAW_DIR = process.env.RAW_DIR || "/tmp/orbit-demo-raw";
const BRAND_DIR = path.resolve("docs/brand");

fs.mkdirSync(RAW_DIR, { recursive: true });

function loadSvgDataUri(filename) {
  const full = path.join(BRAND_DIR, filename);
  const b64 = fs.readFileSync(full).toString("base64");
  return `data:image/svg+xml;base64,${b64}`;
}

const LOGOS = {
  orbit: loadSvgDataUri("orbit-mark.svg"),
  pulsar: loadSvgDataUri("pulsar-mark.svg"),
  saturn: loadSvgDataUri("saturn-mark.svg"),
  mercury: loadSvgDataUri("mercury-mark.svg"),
  venus: loadSvgDataUri("venus-mark.svg"),
  klyro: loadSvgDataUri("klyro-mark.svg"),
};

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
  args: ["--window-size=1280,860"],
  ...(executablePath ? { executablePath } : {}),
});

// 1. Seed realistic demo conversation in a separate unrecorded context
const seedCtx = await browser.newContext({ viewport: { width: 720, height: 380 } });
const seedPage = await seedCtx.newPage();
await seedPage.setContent(`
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
const pngBuf = await seedPage.screenshot({ type: "png" });
await seedCtx.close();

async function seedDemoConversation() {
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

  // Seed second customer conversation so CS queue shows multi-ticket triage
  const contact2Res = await fetch(`${BASE}/api/v1/accounts/1/contacts`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({ name: "Budi Santoso", email: "budi@majujaya.co.id" }),
  });
  const contact2Id = (await contact2Res.json()).payload.contact.id;
  const conv2Res = await fetch(`${BASE}/api/v1/accounts/1/conversations`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({ inbox_id: inboxId, contact_id: contact2Id }),
  });
  const conv2Id = (await conv2Res.json()).id;
  await fetch(`${BASE}/api/v1/accounts/1/conversations/${conv2Id}/messages`, {
    method: "POST",
    headers: { ...hdrs, "content-type": "application/json" },
    body: JSON.stringify({
      content: "Halo tim, kami mau aktifkan channel WhatsApp QR + webhook untuk 12 agent CS.",
      message_type: "incoming",
    }),
  });

  return convId;
}

const convId = await seedDemoConversation();

// 2. Open 1280x800 page with CDP screencast + per-chapter calm recording
const context = await browser.newContext({ viewport: { width: 1280, height: 800 } });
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

const cdp = await context.newCDPSession(page);
await cdp.send("Emulation.setDeviceMetricsOverride", {
  width: 1280,
  height: 800,
  deviceScaleFactor: 1,
  mobile: false,
});

const chapters = {
  orbit: [],
  pulsar: [],
  saturn: [],
  mercury: [],
  venus: [],
  klyro: [],
};
let activeChapter = null;
let frameCounter = 0;
let screencastRunning = false;
let currentAccent = "#2E9B78";

function pushFrame(fileBufOrB64, isB64) {
  if (!activeChapter) return;
  const idx = frameCounter++;
  const file = path.join(RAW_DIR, `f-${String(idx).padStart(5, "0")}.png`);
  fs.writeFileSync(file, isB64 ? Buffer.from(fileBufOrB64, "base64") : fileBufOrB64);
  chapters[activeChapter].push({ file, ts: performance.now() / 1000, chapter: activeChapter });
}

cdp.on("Page.screencastFrame", async (ev) => {
  try {
    await cdp.send("Page.screencastFrameAck", { sessionId: ev.sessionId });
  } catch {
    // ignore closing
  }
  if (!activeChapter) return;
  pushFrame(ev.data, true);
});

async function ensureScreencast() {
  if (screencastRunning) return;
  screencastRunning = true;
  await cdp.send("Page.startScreencast", {
    format: "png",
    quality: 100,
    maxWidth: 1280,
    maxHeight: 800,
    everyNthFrame: 1,
  });
}

async function stopScreencast() {
  screencastRunning = false;
  try {
    await cdp.send("Page.stopScreencast");
  } catch {
    // ignore
  }
}

async function snap() {
  if (!activeChapter) return;
  const buf = await page.screenshot({ type: "png" });
  pushFrame(buf, false);
}

// Brisk real-time pause: stamps boundary screenshots so static states never stall or drag
async function hold(ms) {
  await snap();
  const step = 260;
  let remaining = ms;
  while (remaining > step) {
    await page.waitForTimeout(step);
    await snap();
    remaining -= step;
  }
  if (remaining > 0) {
    await page.waitForTimeout(remaining);
    await snap();
  }
}

async function setBanner(badge, title, accentHex = currentAccent) {
  currentAccent = accentHex;
  await page.evaluate(
    ({ badge, title, accentHex }) => {
      let el = document.getElementById("orbit-demo-banner");
      if (!el) {
        el = document.createElement("div");
        el.id = "orbit-demo-banner";
        el.style.cssText =
          "position:fixed;top:12px;left:50%;transform:translateX(-50%);z-index:99999;" +
          "display:inline-flex;align-items:center;gap:8px;padding:7px 14px;border-radius:9999px;" +
          "background:rgba(15,23,42,0.9);color:#f8fafc;border:1px solid rgba(255,255,255,0.18);" +
          "box-shadow:0 10px 28px rgba(15,23,42,0.32);font:600 12px/1.1 system-ui,-apple-system,sans-serif;" +
          "pointer-events:none;backdrop-filter:blur(8px);white-space:nowrap;";
        document.body.appendChild(el);
      }
      el.innerHTML =
        `<span style="padding:3px 8px;border-radius:9999px;background:${accentHex};color:#fff;font-size:11px;font-weight:700;">${badge}</span>` +
        `<span>${title}</span>`;
    },
    { badge, title, accentHex }
  );
  await snap();
}

async function showTitleCard(slug, cratePath, title, subtitle, accentHex, durationMs = 700) {
  currentAccent = accentHex;
  const logoUri = LOGOS[slug];
  await page.evaluate(
    ({ logoUri, cratePath, title, subtitle, accentHex }) => {
      let card = document.getElementById("orbit-demo-title-card");
      if (card) card.remove();
      card = document.createElement("div");
      card.id = "orbit-demo-title-card";
      card.style.cssText =
        "position:fixed;inset:0;z-index:100000;display:flex;align-items:center;justify-content:center;" +
        "background:radial-gradient(circle at 30% 20%, rgba(15,23,42,0.96), rgba(9,13,22,0.98));" +
        "font-family:system-ui,-apple-system,sans-serif;color:#f8fafc;transition:opacity 240ms ease;";
      card.innerHTML = `
        <div style="text-align:center;max-width:680px;padding:38px 46px;border-radius:20px;border:1px solid rgba(255,255,255,0.12);background:rgba(15,23,42,0.72);box-shadow:0 28px 64px rgba(0,0,0,0.45);">
          <img src="${logoUri}" alt="" width="64" height="64" style="display:block;margin:0 auto 16px;border-radius:16px;" />
          <div style="display:inline-block;padding:4px 12px;border-radius:9999px;background:${accentHex}26;border:1px solid ${accentHex}66;color:#f8fafc;font:600 12px/1.2 ui-monospace,SFMono-Regular,Menlo,monospace;margin-bottom:12px;">
            ${cratePath}
          </div>
          <h1 style="margin:0 0 10px;font-size:28px;font-weight:750;letter-spacing:-0.02em;">${title}</h1>
          <p style="margin:0;font-size:15px;color:#cbd5e1;line-height:1.5;">${subtitle}</p>
        </div>
      `;
      document.body.appendChild(card);
    },
    { logoUri, cratePath, title, subtitle, accentHex }
  );
  await hold(durationMs);
  await page.evaluate(() => {
    const card = document.getElementById("orbit-demo-title-card");
    if (card) card.remove();
  });
  await snap();
}

async function moveAndClick(locator, options = {}) {
  const box = await locator.boundingBox();
  if (box) {
    const cx = box.x + box.width / 2;
    const cy = box.y + box.height / 2;
    await page.mouse.move(cx, cy, { steps: 10 });
    const ringHex = currentAccent;
    await page.evaluate(
      ({ cx, cy, ringHex }) => {
        const ring = document.createElement("div");
        ring.style.cssText =
          `position:fixed;left:${cx - 16}px;top:${cy - 16}px;width:32px;height:32px;border-radius:9999px;` +
          `border:2.5px solid ${ringHex};background:${ringHex}33;z-index:99998;pointer-events:none;` +
          "transition:transform 220ms ease-out,opacity 220ms ease-out;";
        document.body.appendChild(ring);
        requestAnimationFrame(() => {
          ring.style.transform = "scale(1.65)";
          ring.style.opacity = "0";
        });
        setTimeout(() => ring.remove(), 250);
      },
      { cx, cy, ringHex }
    );
    await page.waitForTimeout(130);
  }
  await locator.click(options);
  await page.waitForTimeout(180);
}

async function slowType(locator, text, delayMs = 18) {
  await locator.click();
  await page.waitForTimeout(80);
  await locator.fill("");
  await page.keyboard.type(text, { delay: delayMs });
}

async function smoothScroll(selectorOrNull, deltaY, steps = 7, stepMs = 35) {
  const perStep = Math.round(deltaY / steps);
  for (let i = 0; i < steps; i++) {
    await page.evaluate(
      ({ sel, dy }) => {
        if (sel) {
          const el = document.querySelector(sel);
          if (el) el.scrollTop += dy;
        } else {
          window.scrollBy(0, dy);
        }
      },
      { sel: selectorOrNull, dy: perStep }
    );
    await snap();
    await page.waitForTimeout(stepMs);
  }
}

async function seedMercuryAccountsAndVenus() {
  const mercuryAccounts = [
    { email: "admin@orbit.local", display_name: "Orbit Admin", password: "mock-password", is_default: true },
    { email: "support@orbit.local", display_name: "Orbit Support", password: "mock-password", is_default: false },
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
    if (!res.ok) throw new Error(`Mercury account seed failed: ${res.status} ${res.text}`);
  }

  const venusAuth = await page.evaluate(async () => {
    const r = await fetch("/api/v1/orbit/auth/exchange_venus", {
      method: "POST",
      credentials: "include",
    });
    return r.ok ? { ok: true, ...(await r.json()) } : { ok: false, status: r.status };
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
    if (!r.ok) throw new Error(`Venus create website failed: ${r.status}`);
    return r.json();
  };

  const mainSite = await createSite("Orbit Platform", "orbit.circleit.dev");
  await createSite("GitHub Docs", "github.com");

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
      (ARRAY['Orbit Platform','Quickstart · Orbit Docs','Pricing','Checkout','Why Rust for Orbit','Changelog v1.19'])[1 + ((e.idx + e.step) % 6)],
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
  execFileSync("psql", [VENUS_DATABASE_URL, "-v", "ON_ERROR_STOP=1", "-c", seedSql], { stdio: "pipe" });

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
    execFileSync("psql", [KLYRO_DATABASE_URL, "-v", "ON_ERROR_STOP=1", "-c", sqlParts.join("\n")], { stdio: "pipe" });
  }

  return { mainSite, createdKlyroLinks };
}

function writeConcat(frameList, outFile) {
  if (!frameList || frameList.length < 2) {
    throw new Error(`Expected >= 2 frames for ${outFile}, got ${frameList?.length || 0}`);
  }
  const lines = ["ffconcat version 1.0"];
  for (let i = 0; i < frameList.length; i++) {
    const crossChapter = i < frameList.length - 1 && frameList[i].chapter !== frameList[i + 1].chapter;
    const dur =
      i < frameList.length - 1
        ? crossChapter
          ? 0.30
          : Math.max(0.025, Math.min(0.85, (frameList[i + 1].ts - frameList[i].ts) * 0.62))
        : 0.45;
    lines.push(`file '${frameList[i].file}'`);
    lines.push(`duration ${dur.toFixed(4)}`);
  }
  lines.push(`file '${frameList[frameList.length - 1].file}'`);
  fs.writeFileSync(outFile, lines.join("\n") + "\n");
}

try {
  // Warm unauth guard redirect before starting Crate 1 recording
  await page.goto(`${BASE}/master/`, { waitUntil: "networkidle" });
  await page.waitForURL(/\/master\/auth\/login\?next=%2Fmaster%2F/, { timeout: 10000 });
  await page.waitForSelector('input[name="email"]');
  await ensureScreencast();

  // =========================================================================
  // CRATE 1: crates/orbit (#2E9B78) — 1x SSO, Animated Ephemeris, Apps & Tools
  // =========================================================================
  activeChapter = "orbit";
  await showTitleCard(
    "orbit",
    "crates/orbit",
    "Orbit Workspace Hub",
    "1x Unified SSO · Animated 4-App Ephemeris · Live Postgres & Tools Hub",
    "#2E9B78",
    700
  );
  await setBanner("crates/orbit · 1/6", "1x Unified SSO Login Guard (/master/ -> /master/auth/login)", "#2E9B78");
  await hold(550);

  allowUnauthExchangeProbe = false;
  await slowType(page.locator("#loginEmail"), EMAIL, 18);
  await slowType(page.locator("#loginPassword"), PASSWORD, 18);
  await moveAndClick(page.locator("#loginSubmit"));

  await page.waitForURL(/\/master\/?$/, { timeout: 15000 });
  await page.waitForFunction(
    () => document.querySelectorAll(".card-db-strip[data-db-key] .db-dot.ok").length === 4,
    null,
    { timeout: 15000 }
  );
  await page.waitForFunction(() => document.querySelectorAll("#orbit-ephemeris-svg image").length >= 5, null, {
    timeout: 10000,
  });
  await setBanner("crates/orbit · 1/6", "Orbit Hub · Animated Ephemeris & App Switcher (:3000)", "#2E9B78");
  await hold(900);

  await moveAndClick(page.locator("#apps-db-refresh"));
  await setBanner("crates/orbit · 1/6", "PostgreSQL Databases · Live 4-App DB Health Refresh", "#2E9B78");
  await hold(750);

  await page.locator("#tab-tools-btn").waitFor({ state: "visible", timeout: 10000 });
  await moveAndClick(page.locator("#tab-tools-btn"));
  await page.locator("#panel-tools").waitFor({ state: "visible", timeout: 10000 });
  await setBanner("crates/orbit · 1/6", "Infrastructure & AI Tools · Veyra, Polaris & Klyro", "#2E9B78");
  await hold(900);

  // Seed Mercury, Venus & Klyro data while paused between chapters
  activeChapter = null;
  const { mainSite, createdKlyroLinks } = await seedMercuryAccountsAndVenus();

  // =========================================================================
  // CRATE 2: crates/apps/pulsar (#3B7AF5) — Multi-Ticket CS, CS->Backlog, Reports
  // =========================================================================
  await page.goto(`${BASE}/apps/pulsar/accounts/1/conversations/${convId}`, { waitUntil: "networkidle" });
  const bugBubbleText = page.locator("p", { hasText: "Checkout gagal 500 waktu klik Bayar Sekarang" }).first();
  await bugBubbleText.waitFor({ state: "visible", timeout: 15000 });
  await page.locator('img[alt="Attached image"]').first().waitFor({ state: "visible", timeout: 10000 });

  activeChapter = "pulsar";
  await showTitleCard(
    "pulsar",
    "crates/apps/pulsar",
    "Pulsar CS Desk",
    "Omnichannel Queue · Right-Click CS -> Saturn Backlog · Contacts & Reports",
    "#3B7AF5",
    700
  );
  await setBanner("crates/apps/pulsar · 2/6", "Pulsar CS Desk · Multi-Ticket Inbox & HTTP 500 Screenshot", "#3B7AF5");
  await hold(750);

  await moveAndClick(bugBubbleText, { button: "right" });
  await page.locator('div[role="menu"]', { hasText: "Masukin Backlog (Orbit)" }).waitFor({ state: "visible" });
  await setBanner("crates/apps/pulsar · 2/6", "Right-Click Chat Bubble -> Masukin Backlog (Orbit)", "#3B7AF5");
  await hold(650);

  await moveAndClick(page.locator('div[role="menu"] button', { hasText: "Masukin Backlog (Orbit)" }));
  await page.locator("h2", { hasText: "Push Bug to Orbit Backlog" }).waitFor({ state: "visible" });
  await page.locator("text=Carry over 1 attachment to Saturn issue").waitFor({ state: "visible", timeout: 10000 });
  await hold(850);

  const createResPromise = page.waitForResponse(
    (res) => res.url().includes("/api/v1/orbit/accounts/1/issues") && res.request().method() === "POST"
  );
  await moveAndClick(page.locator('button[type="submit"]', { hasText: "Create Backlog Item" }));
  const createRes = await createResPromise;
  if (createRes.status() !== 201) throw new Error(`Create issue failed: ${createRes.status()}`);
  const createdIssue = await createRes.json();
  await page.locator(`a[href="${createdIssue.url}"]`).waitFor({ state: "visible", timeout: 10000 });
  await setBanner("crates/apps/pulsar · 2/6", `Escalated ${createdIssue.identifier} to Saturn + Copied Attachment`, "#3B7AF5");
  await hold(800);

  await page.goto(`${BASE}/apps/pulsar/accounts/1/contacts`, { waitUntil: "networkidle" });
  await setBanner("crates/apps/pulsar · 2/6", "Contacts CRM · Customer Profiles & Linked Conversations", "#3B7AF5");
  await hold(800);

  await page.goto(`${BASE}/apps/pulsar/accounts/1/reports`, { waitUntil: "networkidle" });
  await setBanner("crates/apps/pulsar · 2/6", "CS Overview Reports · Resolution & Volume Metrics", "#3B7AF5");
  await hold(800);

  await page.goto(`${BASE}/apps/pulsar/accounts/1/settings/inboxes`, { waitUntil: "networkidle" });
  await setBanner("crates/apps/pulsar · 2/6", "Omnichannel Inboxes · Dual WhatsApp, Web Widget & Email", "#3B7AF5");
  await hold(800);

  await page.goto(`${BASE}/apps/pulsar/accounts/1/settings/integrations/orbit`, { waitUntil: "networkidle" });
  await setBanner("crates/apps/pulsar · 2/6", "Orbit Bridge Integration · Workspace & Project Mapping", "#3B7AF5");
  await hold(800);

  // =========================================================================
  // CRATE 3: crates/apps/saturn (#C96E32) — Linked CS Issue + Template Provisioning
  // =========================================================================
  activeChapter = null;
  await page.goto(`${BASE}${createdIssue.url}`, { waitUntil: "networkidle" });
  await page.locator(`text=${createdIssue.identifier}`).first().waitFor({ state: "visible", timeout: 15000 });
  await page.waitForFunction(() => {
    const bd = getComputedStyle(document.documentElement).getPropertyValue("--brand-default").trim().toLowerCase();
    return bd === "#c96e32" || bd === "rgb(201, 110, 50)";
  });

  activeChapter = "saturn";
  await showTitleCard(
    "saturn",
    "crates/apps/saturn",
    "Saturn Project & Backlog",
    "1x SSO · Linked CS Error Attachment · ClickUp-Style Template Provisioning",
    "#C96E32",
    700
  );
  await setBanner("crates/apps/saturn · 3/6", `1x SSO Issue ${createdIssue.identifier} · Screenshot & Pulsar Backlink`, "#C96E32");
  await hold(900);

  const saturnBoardUrl = createdIssue.url.replace(/\/issues\/[^/]+\/?$/, "/issues/");
  await page.goto(`${BASE}${saturnBoardUrl}`, { waitUntil: "networkidle" });
  await page.locator("#orbit-templates-btn").waitFor({ state: "visible", timeout: 15000 });
  await setBanner("crates/apps/saturn · 3/6", "Project Issues Board · Sprints, Priorities & States", "#C96E32");
  await hold(750);

  await moveAndClick(page.locator("#orbit-templates-btn"));
  await page.locator("#orbit-templates-modal").waitFor({ state: "visible", timeout: 10000 });
  await page.locator("#orbit-tpl-grid button[data-tpl-slug]").first().waitFor({ state: "visible", timeout: 10000 });
  await setBanner("crates/apps/saturn · 3/6", "ClickUp-Style Template Center · Filter & Scaffold Project", "#C96E32");
  await hold(750);

  const productCatBtn = page.locator('#orbit-tpl-cats button[data-tpl-cat="Product"]');
  if ((await productCatBtn.count()) > 0) {
    await moveAndClick(productCatBtn);
    await hold(550);
  }
  await moveAndClick(page.locator("#orbit-tpl-close"));
  await hold(350);

  await page.goto(`${BASE}${saturnBoardUrl.replace(/\/issues\/$/, "/cycles/")}`, { waitUntil: "networkidle" });
  await setBanner("crates/apps/saturn · 3/6", "Sprint Cycles · Active & Upcoming Iterations", "#C96E32");
  await hold(750);

  await page.goto(`${BASE}${saturnBoardUrl.replace(/\/issues\/$/, "/modules/")}`, { waitUntil: "networkidle" });
  await setBanner("crates/apps/saturn · 3/6", "Project Modules · Workstream Progress & Roadmaps", "#C96E32");
  await hold(750);

  // =========================================================================
  // CRATE 4: crates/apps/mercury (#17859C) — JMAP Search, Reader, Ribbon & Send
  // =========================================================================
  activeChapter = null;
  await page.goto(`${BASE}/apps/mercury/`, { waitUntil: "networkidle" });
  await page.waitForSelector("#mercury-app", { timeout: 15000 });
  await page.waitForFunction(() => document.querySelectorAll("#messages-list .msg-row").length >= 3, null, {
    timeout: 15000,
  });

  activeChapter = "mercury";
  await showTitleCard(
    "mercury",
    "crates/apps/mercury",
    "Mercury JMAP Webmail",
    "Multi-Account JMAP · Live Search · Full-Height Reader · Inline Reply Send",
    "#17859C",
    700
  );
  await setBanner("crates/apps/mercury · 4/6", "Unified Inbox · Multi-Account JMAP Vault & Live Search", "#17859C");
  await hold(700);

  await slowType(page.locator("#search-input"), "Release", 18);
  await page.locator("#search-input").press("Enter");
  await page.waitForSelector("#search-clear:not([hidden])", { timeout: 10000 });
  await hold(750);
  await moveAndClick(page.locator("#search-clear"));
  await hold(550);

  const releaseRow = page.locator("#messages-list .msg-row", { hasText: "Orbit v2.8.0 Release Notes" }).first();
  await moveAndClick(releaseRow);
  await page.waitForSelector("#reader-content .reader-iframe", { timeout: 10000 });
  await page.waitForFunction(
    () => {
      const f = document.querySelector("#reader-content .reader-iframe");
      return f && f.getBoundingClientRect().height > 320;
    },
    null,
    { timeout: 10000 }
  );
  await setBanner("crates/apps/mercury · 4/6", "Full-Height Auto-Sizing Sandboxed Reader (Zero Clipping)", "#17859C");
  await hold(750);

  await smoothScroll("#reader-content", 260, 7, 35);
  await smoothScroll("#reader-content", -260, 7, 35);
  await moveAndClick(page.locator("#rib-star-btn"));
  await moveAndClick(page.locator("#rib-pin-btn"));
  await hold(500);

  await setBanner("crates/apps/mercury · 4/6", "Inline Reply Composer · JMAP EmailSubmission/set", "#17859C");
  await moveAndClick(page.locator("#rib-reply-btn"));
  await page.locator("#inline-compose").waitFor({ state: "visible", timeout: 10000 });
  await slowType(
    page.locator("#cmp-editor"),
    "Tim engineering sudah tracking issue checkout di Saturn, fix sedang rollout.",
    16
  );
  await hold(650);
  await moveAndClick(page.locator("#compose-submit"));
  await page.locator("#inline-compose").waitFor({ state: "hidden", timeout: 10000 });
  await hold(650);

  // =========================================================================
  // CRATE 5: crates/apps/venus (#C89228) — Overview, Events, Sessions, Realtime, Snippet
  // =========================================================================
  activeChapter = null;
  await page.goto(`${BASE}/apps/venus/`, { waitUntil: "networkidle" });
  await page.waitForFunction(() => window.location.pathname.startsWith("/apps/venus/dashboard"), null, { timeout: 15000 });
  const siteLink = page.locator(`a[href*="/websites/${mainSite.id}"]`).first();
  await siteLink.waitFor({ state: "visible", timeout: 15000 });

  activeChapter = "venus";
  await showTitleCard(
    "venus",
    "crates/apps/venus",
    "Venus Web Analytics",
    "Overview KPIs · Custom Events · Sessions · Realtime · Cookie-Free Script",
    "#C89228",
    700
  );
  await setBanner("crates/apps/venus · 5/6", "Portfolio Dashboard · 1x SSO Multi-Site Monitoring", "#C89228");
  await hold(750);

  await moveAndClick(siteLink);
  await page.waitForURL(new RegExp(`/apps/venus/websites/${mainSite.id}`), { timeout: 15000 });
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
  await setBanner("crates/apps/venus · 5/6", "Website Overview · KPIs, Views Chart & Traffic Breakdowns", "#C89228");
  await hold(850);

  await smoothScroll(null, 520, 7, 35);
  await hold(650);
  await smoothScroll(null, -520, 7, 35);

  await moveAndClick(page.locator(`a[href*="/websites/${mainSite.id}/events"]`).first());
  await page.waitForURL(/\/events/, { timeout: 10000 });
  await setBanner("crates/apps/venus · 5/6", "Custom Events · Timeline & Conversion Properties", "#C89228");
  await hold(850);

  await moveAndClick(page.locator(`a[href*="/websites/${mainSite.id}/sessions"]`).first());
  await page.waitForURL(/\/sessions/, { timeout: 10000 });
  await setBanner("crates/apps/venus · 5/6", "Sessions · Visitor Browser, OS, Country & City Footprints", "#C89228");
  await hold(850);

  await moveAndClick(page.locator(`a[href*="/websites/${mainSite.id}/realtime"]`).first());
  await page.waitForURL(/\/realtime/, { timeout: 10000 });
  await setBanner("crates/apps/venus · 5/6", "Realtime Stream · Live Active Visitors & Page Hits", "#C89228");
  await hold(850);

  await moveAndClick(page.locator(`a[href*="/websites/${mainSite.id}/settings"]`).first());
  await page.waitForURL(/\/settings/, { timeout: 10000 });
  await setBanner("crates/apps/venus · 5/6", "Cookie-Free Tracking Script · Deployable Snippet & Share ID", "#C89228");
  await hold(900);

  // =========================================================================
  // CRATE 6: crates/tools/klyro (#D93860) — Short Links, QR & Click Analytics
  // =========================================================================
  activeChapter = null;
  await page.goto(`${BASE}/tools/klyro/`, { waitUntil: "networkidle" });
  await page.locator("text=go.circleit.dev/orbit-docs").first().waitFor({ state: "visible", timeout: 15000 });

  activeChapter = "klyro";
  await showTitleCard(
    "klyro",
    "crates/tools/klyro",
    "Klyro URL Shortener",
    "Custom Domains (go.circleit.dev) · Geo Targeting · QR SVG · Click Analytics",
    "#D93860",
    700
  );
  await setBanner("crates/tools/klyro · 6/6", "Short Links · go.circleit.dev, UTM Presets & Geo Targeting", "#D93860");
  await hold(850);

  await moveAndClick(page.locator('button[title="QR Code"]').first());
  await page.locator("text=QR Code").first().waitFor({ state: "visible", timeout: 10000 });
  await setBanner("crates/tools/klyro · 6/6", "Branded QR SVG & PNG Generator", "#D93860");
  await hold(800);

  const firstLink = createdKlyroLinks[0];
  await page.goto(`${BASE}/tools/klyro/links/${firstLink.id}`, { waitUntil: "networkidle" });
  await setBanner("crates/tools/klyro · 6/6", "Link Click Analytics · Countries, Devices & Referrers", "#D93860");
  await hold(900);

  activeChapter = null;
  await stopScreencast();
  await context.close();
  await browser.close();
} catch (err) {
  console.error("DEMO RECORD FAILURE URL:", page.url());
  console.error("Browser errors:", errors);
  console.error("Failed API calls:", failedApi);
  await stopScreencast();
  await browser.close();
  throw err;
}

writeConcat(chapters.orbit, path.join(RAW_DIR, "frames-orbit.txt"));
writeConcat(chapters.pulsar, path.join(RAW_DIR, "frames-pulsar.txt"));
writeConcat(chapters.saturn, path.join(RAW_DIR, "frames-saturn.txt"));
writeConcat(chapters.mercury, path.join(RAW_DIR, "frames-mercury.txt"));
writeConcat(chapters.venus, path.join(RAW_DIR, "frames-venus.txt"));
writeConcat(chapters.klyro, path.join(RAW_DIR, "frames-klyro.txt"));

const allFrames = [
  ...chapters.orbit,
  ...chapters.pulsar,
  ...chapters.saturn,
  ...chapters.mercury,
  ...chapters.venus,
  ...chapters.klyro,
];
writeConcat(allFrames, path.join(RAW_DIR, "frames-all.txt"));

if (errors.length > 0 || failedApi.length > 0) {
  console.error("Browser errors:", errors);
  console.error("Failed API calls:", failedApi);
  process.exit(1);
}
console.log(
  `✔ Recorded ${allFrames.length} frames across 6 crates (orbit=${chapters.orbit.length}, pulsar=${chapters.pulsar.length}, saturn=${chapters.saturn.length}, mercury=${chapters.mercury.length}, venus=${chapters.venus.length}, klyro=${chapters.klyro.length})`
);
