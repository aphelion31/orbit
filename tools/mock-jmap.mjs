import http from "node:http";

const HOST = process.env.JMAP_HOST || "127.0.0.1";
const PORT = Number(process.env.JMAP_PORT || 38432);

function makeRichReleaseHtml() {
  return `<!doctype html>
<html>
<head><meta charset="utf-8" /></head>
<body style="margin:0;padding:0;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;color:#1e293b;background:#ffffff;line-height:1.55;">
  <div style="max-width:680px;margin:0 auto;padding:24px 28px;">
    <div style="border-left:4px solid #17859C;padding:12px 16px;background:#f0fdfa;border-radius:0 8px 8px 0;margin-bottom:20px;">
      <div style="font-size:12px;font-weight:700;text-transform:uppercase;letter-spacing:0.06em;color:#0f766e;">Orbit Platform Release Summary</div>
      <h1 style="margin:6px 0 4px;font-size:20px;color:#0f172a;">Orbit v2.8.0 Deployed &amp; Verified</h1>
      <div style="font-size:13px;color:#475569;">Unified Hub Ephemeris · Per-App Themes · Mercury Full-Height Reader · Venus Analytics · Klyro Links</div>
    </div>

    <p style="margin:0 0 16px;font-size:14px;">
      Tim engineering telah menyelesaikan sinkronisasi enam database terisolasi (<strong>db_orbit_pulsar</strong>, <strong>db_orbit_saturn</strong>, <strong>db_orbit_mercury</strong>, <strong>db_orbit_venus</strong>, <strong>db_orbit_klyro</strong>, <strong>db_orbit_polaris</strong>) dalam platform Orbit.
    </p>

    <table style="width:100%;border-collapse:collapse;margin:16px 0 22px;font-size:13px;border:1px solid #e2e8f0;border-radius:8px;overflow:hidden;">
      <thead>
        <tr style="background:#f8fafc;text-align:left;">
          <th style="padding:10px 12px;border-bottom:1px solid #e2e8f0;">Modul</th>
          <th style="padding:10px 12px;border-bottom:1px solid #e2e8f0;">Default Theme</th>
          <th style="padding:10px 12px;border-bottom:1px solid #e2e8f0;">Status</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;"><strong>Orbit Hub</strong> (<code>/master/</code>)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;">Orbit Jade (#2E9B78)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;color:#047857;font-weight:600;">Healthy · Ephemeris OK</td>
        </tr>
        <tr>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;"><strong>Pulsar</strong> (<code>/apps/pulsar/</code>)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;">Pulsar Cobalt (#3B7AF5)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;color:#047857;font-weight:600;">Healthy · CS-to-Backlog</td>
        </tr>
        <tr>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;"><strong>Saturn</strong> (<code>/apps/saturn/</code>)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;">Saturn Terracotta (#C96E32)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;color:#047857;font-weight:600;">Healthy · 1x SSO Synced</td>
        </tr>
        <tr>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;"><strong>Mercury</strong> (<code>/apps/mercury/</code>)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;">Mercury Teal (#17859C)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;color:#047857;font-weight:600;">Healthy · Fluent-2 + JMAP</td>
        </tr>
        <tr>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;"><strong>Venus</strong> (<code>/apps/venus/</code>)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;">Venus Gold (#C89228)</td>
          <td style="padding:9px 12px;border-bottom:1px solid #f1f5f9;color:#047857;font-weight:600;">Healthy · Real-Time Rust</td>
        </tr>
        <tr>
          <td style="padding:9px 12px;"><strong>Klyro</strong> (<code>/tools/klyro/</code>)</td>
          <td style="padding:9px 12px;">Klyro Crimson (#D93860)</td>
          <td style="padding:9px 12px;color:#047857;font-weight:600;">Healthy · go.circleit.dev</td>
        </tr>
      </tbody>
    </table>

    <div style="background:#f8fafc;border:1px solid #e2e8f0;border-radius:8px;padding:14px 16px;margin-bottom:18px;">
      <div style="font-weight:700;font-size:13px;margin-bottom:8px;color:#0f172a;">Checklist Tindak Lanjut Tim</div>
      <ul style="margin:0;padding-left:18px;font-size:13px;color:#334155;">
        <li>Verifikasi penuh auto-height iframe reader di Mercury Mail tanpa terpotong horizontal atau vertikal.</li>
        <li>Monitor laporan checkout HTTP 500 dari Kak Rina di Pulsar CS Desk &amp; eskalasikan ke Saturn Backlog.</li>
        <li>Pantau lonjakan trafik +34% pada dashboard Venus Analytics di jalur <code>/pricing</code> dan <code>/docs/quickstart</code>.</li>
        <li>Pastikan seluruh 5 aplikasi menyimpan konfigurasi tema terpisah per identitas logo.</li>
      </ul>
    </div>

    <div style="font-size:12px;color:#64748b;border-top:1px solid #e2e8f0;padding-top:12px;">
      Dikirim otomatis oleh <strong>Orbit Release Pipeline</strong> · Tidak ada peringatan atau error migrasi pada seluruh container produksi.
    </div>
  </div>
</body>
</html>`;
}

function createSeedStore() {
  const adminMailboxes = [
    { id: "mb_a_inbox", name: "Inbox", role: "inbox", parentId: null },
    { id: "mb_a_drafts", name: "Drafts", role: "drafts", parentId: null },
    { id: "mb_a_sent", name: "Sent", role: "sent", parentId: null },
    { id: "mb_a_archive", name: "Archive", role: "archive", parentId: null },
    { id: "mb_a_junk", name: "Junk", role: "junk", parentId: null },
    { id: "mb_a_trash", name: "Trash", role: "trash", parentId: null },
  ];

  const supportMailboxes = [
    { id: "mb_s_inbox", name: "Inbox", role: "inbox", parentId: null },
    { id: "mb_s_drafts", name: "Drafts", role: "drafts", parentId: null },
    { id: "mb_s_sent", name: "Sent", role: "sent", parentId: null },
    { id: "mb_s_archive", name: "Archive", role: "archive", parentId: null },
    { id: "mb_s_junk", name: "Junk", role: "junk", parentId: null },
    { id: "mb_s_trash", name: "Trash", role: "trash", parentId: null },
  ];

  const richHtml = makeRichReleaseHtml();
  const richText =
    "Orbit v2.8.0 Deployed & Verified\n\n" +
    "Tim engineering telah menyelesaikan sinkronisasi enam database terisolasi (db_orbit_pulsar, db_orbit_saturn, db_orbit_mercury, db_orbit_venus, db_orbit_klyro, db_orbit_polaris).\n" +
    "Checklist: Verifikasi penuh auto-height iframe reader di Mercury Mail tanpa terpotong.";

  const adminEmails = [
    {
      id: "em_a_1",
      threadId: "th_a_1",
      mailboxIds: { mb_a_inbox: true },
      keywords: { $seen: true, $pinned: true, "$cat:release": true },
      subject: "Orbit v2.8.0 Release Notes & Checkout Incident Summary",
      from: [{ name: "Engineering Bot", email: "releases@orbit.local" }],
      to: [{ name: "Orbit Admin", email: "admin@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [],
      receivedAt: "2026-12-08T09:30:00Z",
      preview: "Orbit v2.8.0 Deployed & Verified — Unified Hub Ephemeris, Per-App Themes, Mercury Full-Height Reader, Venus Analytics & Klyro Links.",
      size: 18420,
      hasAttachment: true,
      messageId: ["<rel-280@orbit.local>"],
      inReplyTo: [],
      references: [],
      html: richHtml,
      text: richText,
      attachments: [
        {
          blobId: "blob_rel_118",
          name: "orbit-v2.8-report.pdf",
          type: "application/pdf",
          size: 253952,
        },
      ],
      headers: [
        { name: "From", value: "Engineering Bot <releases@orbit.local>" },
        { name: "To", value: "Orbit Admin <admin@orbit.local>" },
        { name: "Subject", value: "Orbit v2.8.0 Release Notes & Checkout Incident Summary" },
      ],
    },
    {
      id: "em_a_2",
      threadId: "th_a_2",
      mailboxIds: { mb_a_inbox: true },
      keywords: { $flagged: true, "$cat:incident": true },
      subject: "Order #INV-2026-441 Payment Gateway Timeout (HTTP 500)",
      from: [{ name: "Rina Kusuma", email: "rina.kusuma@client.id" }],
      to: [{ name: "Orbit Admin", email: "admin@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [{ name: "Rina Kusuma", email: "rina.kusuma@client.id" }],
      receivedAt: "2026-12-04T09:12:00Z",
      preview: "Halo tim Orbit, checkout order #INV-2026-441 mengembalikan HTTP 500 saat klik Bayar Sekarang. Screenshot terlampir.",
      size: 6240,
      hasAttachment: false,
      messageId: ["<inv-441@client.id>"],
      inReplyTo: [],
      references: [],
      html: `<div style="font-family:system-ui,sans-serif;padding:8px 4px;line-height:1.6;">
        <p>Halo tim Orbit,</p>
        <p>Pelanggan melaporkan checkout order <strong>#INV-2026-441</strong> (Rp 450.000) gagal dengan status <code>500 Internal Server Error</code>.</p>
        <p>Mohon eskalasi ke Saturn Backlog dari percakapan Pulsar agar segera ditangani.</p>
      </div>`,
      text: "Halo tim Orbit, checkout order #INV-2026-441 gagal dengan status 500 Internal Server Error.",
      attachments: [],
      headers: [{ name: "From", value: "Rina Kusuma <rina.kusuma@client.id>" }],
    },
    {
      id: "em_a_3",
      threadId: "th_a_3",
      mailboxIds: { mb_a_inbox: true },
      keywords: { $seen: true, "$cat:analytics": true },
      subject: "Weekly Analytics Digest — orbit.circleit.dev (+34% visits)",
      from: [{ name: "Venus Analytics", email: "digest@venus.orbit.local" }],
      to: [{ name: "Orbit Admin", email: "admin@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [],
      receivedAt: "2026-12-04T07:05:00Z",
      preview: "Laporan mingguan Venus Analytics: 12,480 views, 3,920 visitors (+34%), bounce rate turun 6.2% di halaman pricing.",
      size: 5120,
      hasAttachment: false,
      messageId: ["<venus-weekly@orbit.local>"],
      inReplyTo: [],
      references: [],
      html: `<div style="font-family:system-ui,sans-serif;padding:8px 4px;line-height:1.6;">
        <h3 style="margin:0 0 8px;color:#9a6b14;">Venus Weekly Digest</h3>
        <p>Trafik <strong>orbit.circleit.dev</strong> naik <strong>+34%</strong> dibanding minggu lalu dengan puncak kunjungan dari GitHub dan Hacker News.</p>
      </div>`,
      text: "Venus Weekly Digest: Trafik orbit.circleit.dev naik +34% dibanding minggu lalu.",
      attachments: [],
      headers: [{ name: "From", value: "Venus Analytics <digest@venus.orbit.local>" }],
    },
    {
      id: "em_a_4",
      threadId: "th_a_4",
      mailboxIds: { mb_a_inbox: true },
      keywords: { $seen: true },
      subject: "Security Audit: Argon2id Migration Complete",
      from: [{ name: "Security Team", email: "sec@orbit.local" }],
      to: [{ name: "Orbit Admin", email: "admin@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [],
      receivedAt: "2026-12-03T16:40:00Z",
      preview: "Seluruh kredensial Pulsar, Saturn, Mercury Vault, dan Venus API token kini aktif memakai Argon2id + AES-256-GCM.",
      size: 4210,
      hasAttachment: false,
      messageId: ["<sec-1@orbit.local>"],
      inReplyTo: [],
      references: [],
      html: "<p>Seluruh kredensial Pulsar, Saturn, dan Mercury Vault kini aktif memakai Argon2id &amp; AES-256-GCM.</p>",
      text: "Seluruh kredensial Pulsar, Saturn, dan Mercury Vault kini aktif memakai Argon2id & AES-256-GCM.",
      attachments: [],
      headers: [],
    },
    {
      id: "em_a_5",
      threadId: "th_a_4",
      mailboxIds: { mb_a_sent: true },
      keywords: { $seen: true },
      subject: "Re: Security Audit: Argon2id Migration Complete",
      from: [{ name: "Orbit Admin", email: "admin@orbit.local" }],
      to: [{ name: "Security Team", email: "sec@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [],
      receivedAt: "2026-12-03T17:15:00Z",
      preview: "Terima kasih, audit log sudah diverifikasi di semua service.",
      size: 2150,
      hasAttachment: false,
      messageId: ["<sec-2@orbit.local>"],
      inReplyTo: ["<sec-1@orbit.local>"],
      references: ["<sec-1@orbit.local>"],
      html: "<p>Terima kasih, audit log sudah diverifikasi di semua service.</p>",
      text: "Terima kasih, audit log sudah diverifikasi di semua service.",
      attachments: [],
      headers: [],
    },
  ];

  const supportEmails = [
    {
      id: "em_s_1",
      threadId: "th_s_1",
      mailboxIds: { mb_s_inbox: true },
      keywords: { $flagged: true },
      subject: "Enterprise Onboarding — Acme Store",
      from: [{ name: "Budi Santoso", email: "budi@acme.id" }],
      to: [{ name: "Orbit Support", email: "support@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [],
      receivedAt: "2026-12-04T08:45:00Z",
      preview: "Halo tim support, mohon bantu aktivasi channel WhatsApp Web dan tracker Venus untuk acme.id.",
      size: 3840,
      hasAttachment: false,
      messageId: ["<acme-onboard@acme.id>"],
      inReplyTo: [],
      references: [],
      html: "<p>Halo tim support, mohon bantu aktivasi channel WhatsApp Web dan tracker Venus untuk <strong>acme.id</strong>.</p>",
      text: "Halo tim support, mohon bantu aktivasi channel WhatsApp Web dan tracker Venus untuk acme.id.",
      attachments: [],
      headers: [],
    },
    {
      id: "em_s_2",
      threadId: "th_s_2",
      mailboxIds: { mb_s_inbox: true },
      keywords: { $seen: true },
      subject: "DNS & SPF/DKIM Verification Passed",
      from: [{ name: "Mail Operations", email: "postmaster@orbit.local" }],
      to: [{ name: "Orbit Support", email: "support@orbit.local" }],
      cc: [],
      bcc: [],
      replyTo: [],
      receivedAt: "2026-12-03T11:20:00Z",
      preview: "Record SPF, DKIM, dan DMARC untuk domain orbit.local valid 100% di Stalwart.",
      size: 2980,
      hasAttachment: false,
      messageId: ["<dkim-ok@orbit.local>"],
      inReplyTo: [],
      references: [],
      html: "<p>Record SPF, DKIM, dan DMARC untuk domain <strong>orbit.local</strong> valid 100% di Stalwart.</p>",
      text: "Record SPF, DKIM, dan DMARC untuk domain orbit.local valid 100% di Stalwart.",
      attachments: [],
      headers: [],
    },
  ];

  return {
    accounts: {
      acc_admin: {
        email: "admin@orbit.local",
        mailboxes: adminMailboxes,
        emails: adminEmails,
        seq: 100,
      },
      acc_support: {
        email: "support@orbit.local",
        mailboxes: supportMailboxes,
        emails: supportEmails,
        seq: 100,
      },
    },
    blobs: {
      blob_rel_118: Buffer.from("%PDF-1.4\n1 0 obj << /Type /Catalog >> endobj\ntrailer << >>\n%%EOF\n", "utf8"),
    },
  };
}

const store = createSeedStore();

function resolveAccountId(req) {
  const auth = req.headers.authorization || "";
  if (!auth.startsWith("Basic ")) return null;
  let decoded = "";
  try {
    decoded = Buffer.from(auth.slice(6), "base64").toString("utf8");
  } catch {
    return null;
  }
  const user = (decoded.split(":")[0] || "").trim().toLowerCase();
  if (!user) return null;
  if (user.startsWith("support")) return "acc_support";
  return "acc_admin";
}

function resolveBackRef(results, ref) {
  if (!ref || typeof ref !== "object" || !ref.resultOf || !ref.path) return [];
  const prev = results.find((entry) => entry[2] === ref.resultOf);
  if (!prev) return [];
  const payload = prev[1] || {};
  if (ref.path === "/ids") {
    return Array.isArray(payload.ids) ? payload.ids : [];
  }
  if (ref.path === "/list/*/threadId") {
    const out = new Set();
    for (const item of payload.list || []) {
      if (item && item.threadId) out.add(item.threadId);
    }
    return Array.from(out);
  }
  if (ref.path === "/list/*/emailIds") {
    const out = [];
    for (const item of payload.list || []) {
      if (item && Array.isArray(item.emailIds)) out.push(...item.emailIds);
    }
    return out;
  }
  return [];
}

function matchesFilter(email, filter) {
  if (!filter || typeof filter !== "object") return true;
  if (filter.operator && Array.isArray(filter.conditions)) {
    if (filter.operator === "AND") {
      return filter.conditions.every((c) => matchesFilter(email, c));
    }
    if (filter.operator === "OR") {
      return filter.conditions.some((c) => matchesFilter(email, c));
    }
    if (filter.operator === "NOT") {
      return !filter.conditions.some((c) => matchesFilter(email, c));
    }
  }
  if (filter.inMailbox && !email.mailboxIds?.[filter.inMailbox]) return false;
  if (filter.hasKeyword && !email.keywords?.[filter.hasKeyword]) return false;
  if (filter.notKeyword && email.keywords?.[filter.notKeyword]) return false;
  if (typeof filter.hasAttachment === "boolean" && Boolean(email.hasAttachment) !== filter.hasAttachment) {
    return false;
  }
  if (filter.text) {
    const q = String(filter.text).toLowerCase();
    const hay = [
      email.subject,
      email.preview,
      ...(email.from || []).map((a) => `${a.name} ${a.email}`),
      ...(email.to || []).map((a) => `${a.name} ${a.email}`),
    ]
      .join(" ")
      .toLowerCase();
    if (!hay.includes(q)) return false;
  }
  if (filter.from) {
    const q = String(filter.from).toLowerCase();
    if (!(email.from || []).some((a) => `${a.name} ${a.email}`.toLowerCase().includes(q))) return false;
  }
  if (filter.subject) {
    if (!email.subject.toLowerCase().includes(String(filter.subject).toLowerCase())) return false;
  }
  return true;
}

function sortEmails(list, sortClauses) {
  const clause = Array.isArray(sortClauses) && sortClauses[0] ? sortClauses[0] : { property: "receivedAt", isAscending: false };
  const prop = clause.property || "receivedAt";
  const dir = clause.isAscending ? 1 : -1;
  return [...list].sort((a, b) => {
    if (prop === "size") return (a.size - b.size) * dir;
    if (prop === "subject") return a.subject.localeCompare(b.subject) * dir;
    if (prop === "from") {
      const af = a.from?.[0]?.name || a.from?.[0]?.email || "";
      const bf = b.from?.[0]?.name || b.from?.[0]?.email || "";
      return af.localeCompare(bf) * dir;
    }
    return (new Date(a.receivedAt).getTime() - new Date(b.receivedAt).getTime()) * dir;
  });
}

function serializeEmail(email, fetchBodies) {
  const out = {
    id: email.id,
    threadId: email.threadId,
    mailboxIds: email.mailboxIds,
    keywords: email.keywords,
    subject: email.subject,
    from: email.from,
    to: email.to,
    cc: email.cc || [],
    bcc: email.bcc || [],
    replyTo: email.replyTo || [],
    receivedAt: email.receivedAt,
    size: email.size,
    preview: email.preview,
    hasAttachment: email.hasAttachment,
    messageId: email.messageId || [],
    inReplyTo: email.inReplyTo || [],
    references: email.references || [],
  };
  if (fetchBodies) {
    out.htmlBody = email.html ? [{ partId: "html", type: "text/html" }] : [];
    out.textBody = email.text ? [{ partId: "text", type: "text/plain" }] : [];
    out.bodyValues = {
      ...(email.html ? { html: { value: email.html } } : {}),
      ...(email.text ? { text: { value: email.text } } : {}),
    };
    out.attachments = email.attachments || [];
    out.headers = email.headers || [];
  }
  return out;
}

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    req.on("data", (c) => chunks.push(c));
    req.on("end", () => resolve(Buffer.concat(chunks)));
    req.on("error", reject);
  });
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || "/", `http://${HOST}:${PORT}`);
  const acctId = resolveAccountId(req);
  if (!acctId && !url.pathname.startsWith("/jmap/download/")) {
    res.writeHead(401, { "content-type": "application/json" });
    res.end(JSON.stringify({ error: "unauthorized" }));
    return;
  }

  if (req.method === "GET" && url.pathname === "/jmap/session") {
    res.writeHead(200, { "content-type": "application/json" });
    res.end(
      JSON.stringify({
        primaryAccounts: {
          "urn:ietf:params:jmap:mail": acctId,
          "urn:ietf:params:jmap:submission": acctId,
        },
        apiUrl: "/jmap/",
        downloadUrl: "/jmap/download/{accountId}/{blobId}/{name}?accept={type}",
        uploadUrl: "/jmap/upload/{accountId}/",
      })
    );
    return;
  }

  if (req.method === "GET" && url.pathname.startsWith("/jmap/download/")) {
    const parts = url.pathname.split("/").filter(Boolean);
    const blobId = parts[3] || "blob";
    const data = store.blobs[blobId] || Buffer.from("Orbit sample attachment\n", "utf8");
    res.writeHead(200, {
      "content-type": url.searchParams.get("accept") || "application/octet-stream",
      "content-length": String(data.length),
    });
    res.end(data);
    return;
  }

  if (req.method === "POST" && url.pathname.startsWith("/jmap/upload/")) {
    const raw = await readBody(req);
    const blobId = `blob_${Date.now()}_${Math.random().toString(16).slice(2, 8)}`;
    store.blobs[blobId] = raw;
    res.writeHead(201, { "content-type": "application/json" });
    res.end(
      JSON.stringify({
        accountId: acctId,
        blobId,
        type: req.headers["content-type"] || "application/octet-stream",
        size: raw.length,
      })
    );
    return;
  }

  if (req.method === "POST" && url.pathname === "/jmap/") {
    const raw = await readBody(req);
    let parsed;
    try {
      parsed = JSON.parse(raw.toString("utf8"));
    } catch {
      res.writeHead(400, { "content-type": "application/json" });
      res.end(JSON.stringify({ error: "invalid json" }));
      return;
    }

    const acct = store.accounts[acctId];
    const methodResponses = [];

    for (const [name, args = {}, callId] of parsed.methodCalls || []) {
      if (name === "Mailbox/get") {
        const list = acct.mailboxes.map((mb) => {
          const inMb = acct.emails.filter((e) => Boolean(e.mailboxIds?.[mb.id]));
          const unread = inMb.filter((e) => !e.keywords?.["$seen"]).length;
          return {
            ...mb,
            totalEmails: inMb.length,
            unreadEmails: unread,
          };
        });
        methodResponses.push(["Mailbox/get", { accountId: acctId, list }, callId]);
      } else if (name === "Identity/get") {
        methodResponses.push([
          "Identity/get",
          { accountId: acctId, list: [{ id: `id_${acctId}`, email: acct.email, name: acct.email }] },
          callId,
        ]);
      } else if (name === "Mailbox/set") {
        const created = {};
        if (args.create) {
          for (const [k, v] of Object.entries(args.create)) {
            acct.seq += 1;
            const id = `mb_${acct.seq}`;
            acct.mailboxes.push({ id, name: v.name || "Folder", role: null, parentId: v.parentId || null });
            created[k] = { id };
          }
        }
        methodResponses.push(["Mailbox/set", { accountId: acctId, created, updated: args.update || {}, destroyed: args.destroy || [] }, callId]);
      } else if (name === "Email/query") {
        let matched = acct.emails.filter((e) => matchesFilter(e, args.filter));
        matched = sortEmails(matched, args.sort);
        if (args.collapseThreads) {
          const seenThreads = new Set();
          matched = matched.filter((e) => {
            if (seenThreads.has(e.threadId)) return false;
            seenThreads.add(e.threadId);
            return true;
          });
        }
        const pos = Number(args.position || 0);
        const limit = Number(args.limit || 50);
        const ids = matched.slice(pos, pos + limit).map((e) => e.id);
        methodResponses.push([
          "Email/query",
          { accountId: acctId, position: pos, total: matched.length, ids },
          callId,
        ]);
      } else if (name === "Email/get") {
        const ids = Array.isArray(args.ids)
          ? args.ids
          : args["#ids"]
            ? resolveBackRef(methodResponses, args["#ids"])
            : acct.emails.map((e) => e.id);
        const idSet = new Set(ids);
        const fetchBodies = Boolean(args.fetchHTMLBodyValues || args.fetchTextBodyValues);
        const list = acct.emails
          .filter((e) => idSet.has(e.id))
          .map((e) => serializeEmail(e, fetchBodies));
        methodResponses.push(["Email/get", { accountId: acctId, list, notFound: [] }, callId]);
      } else if (name === "Thread/get") {
        const ids = Array.isArray(args.ids)
          ? args.ids
          : args["#ids"]
            ? resolveBackRef(methodResponses, args["#ids"])
            : [];
        const list = ids.map((tid) => ({
          id: tid,
          emailIds: acct.emails.filter((e) => e.threadId === tid).map((e) => e.id),
        }));
        methodResponses.push(["Thread/get", { accountId: acctId, list, notFound: [] }, callId]);
      } else if (name === "Email/set") {
        const created = {};
        const updated = {};
        const destroyed = [];
        if (args.create) {
          for (const [k, v] of Object.entries(args.create)) {
            acct.seq += 1;
            const id = `em_${acct.seq}`;
            const threadId = `th_${acct.seq}`;
            const htmlVal = Object.values(v.bodyValues || {})[0]?.value || "";
            const newEmail = {
              id,
              threadId,
              mailboxIds: v.mailboxIds || { mb_a_sent: true },
              keywords: v.keywords || { $seen: true },
              subject: v.subject || "(Tanpa subjek)",
              from: v.from || [{ name: acct.email, email: acct.email }],
              to: v.to || [],
              cc: v.cc || [],
              bcc: v.bcc || [],
              replyTo: [],
              receivedAt: new Date().toISOString(),
              preview: String(htmlVal).replace(/<[^>]+>/g, " ").trim().slice(0, 140),
              size: Math.max(512, String(htmlVal).length),
              hasAttachment: Boolean(v.attachments?.length),
              html: htmlVal || "<p></p>",
              text: String(htmlVal).replace(/<[^>]+>/g, " ").trim(),
              attachments: v.attachments || [],
              headers: [],
            };
            acct.emails.unshift(newEmail);
            created[k] = { id, threadId };
          }
        }
        if (args.update) {
          for (const [id, patch] of Object.entries(args.update)) {
            const target = acct.emails.find((e) => e.id === id);
            if (!target) continue;
            for (const [pk, pv] of Object.entries(patch)) {
              if (pk === "keywords" && pv && typeof pv === "object") {
                target.keywords = pv;
              } else if (pk.startsWith("keywords/")) {
                const kwName = pk.slice("keywords/".length);
                if (pv === null) delete target.keywords[kwName];
                else target.keywords[kwName] = Boolean(pv);
              } else if (pk === "mailboxIds" && pv && typeof pv === "object") {
                target.mailboxIds = pv;
              } else if (pk.startsWith("mailboxIds/")) {
                const mbName = pk.slice("mailboxIds/".length);
                if (pv === null) delete target.mailboxIds[mbName];
                else target.mailboxIds[mbName] = Boolean(pv);
              }
            }
            updated[id] = null;
          }
        }
        if (Array.isArray(args.destroy)) {
          const rm = new Set(args.destroy);
          acct.emails = acct.emails.filter((e) => !rm.has(e.id));
          destroyed.push(...args.destroy);
        }
        methodResponses.push(["Email/set", { accountId: acctId, created, updated, destroyed }, callId]);
      } else if (name === "EmailSubmission/set") {
        const created = {};
        for (const k of Object.keys(args.create || {})) {
          created[k] = { id: `sub_${Date.now()}` };
        }
        methodResponses.push(["EmailSubmission/set", { accountId: acctId, created }, callId]);
      } else {
        methodResponses.push([name, { accountId: acctId }, callId]);
      }
    }

    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ methodResponses, sessionState: "mock-state-1" }));
    return;
  }

  res.writeHead(404, { "content-type": "application/json" });
  res.end(JSON.stringify({ error: "not found" }));
});

server.listen(PORT, HOST, () => {
  console.log(`READY ${PORT}`);
});
