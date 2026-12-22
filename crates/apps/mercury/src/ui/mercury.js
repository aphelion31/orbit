(function () {
  "use strict";

  var THEME_KEY = "orbit.theme.v2.mercury";
  var THEME_API = "/api/v1/orbit/theme?app=mercury";
  var DEFAULT_THEME = {
    preset: "mercury-teal",
    mode: "auto",
    primary: "#17859C",
    surface: "",
    radius: "md"
  };
  var THEME_PRESETS = [
    { id: "mercury-teal", name: "Mercury Teal (Default)", primary: "#17859C" },
    { id: "orbit-jade", name: "Orbit Jade", primary: "#2E9B78" },
    { id: "pulsar-cobalt", name: "Pulsar Cobalt", primary: "#3B7AF5" },
    { id: "saturn-terracotta", name: "Saturn Terracotta", primary: "#C96E32" },
    { id: "venus-gold", name: "Venus Gold", primary: "#C89228" },
    { id: "cosmic-violet", name: "Cosmic Violet", primary: "#7C3AED" },
    { id: "crimson-rose", name: "Crimson Rose", primary: "#E11D48" },
    { id: "graphite", name: "Graphite", primary: "#334155" }
  ];
  var SVG_NS = "http://www.w3.org/2000/svg";
  var SUN_PATHS = [
    "M12 3v2", "M12 19v2", "M4.93 4.93l1.41 1.41", "M17.66 17.66l1.41 1.41",
    "M3 12h2", "M19 12h2", "M4.93 19.07l1.41-1.41", "M17.66 6.34l1.41-1.41"
  ];
  var AVATAR_COLORS = ["#17859C", "#2E9B78", "#5B6AD0", "#CA5010", "#8764B8", "#B26B00", "#0078D4"];

  var accounts = [];
  var mailboxesByAccount = {};
  var expandedAccounts = {};
  var collapsedFolders = {}; // "accountId:mailboxId" -> true
  var favCollapsed = false;
  var mode = "unified"; // "unified" | "account"
  var activeAccountId = null;
  var activeMailboxId = null;
  var messages = [];
  var totalMessages = 0;
  var currentPosition = 0;
  var quickFilter = "";
  var sortField = "received";
  var sortDir = "desc"; // "desc" | "asc"
  var searchQuery = "";
  var searchScope = "unified"; // "unified" | "current"
  var activeMessage = null;
  var activeMessageAccountId = null;
  var activeThread = [];
  var selectedMap = {}; // emailId -> { accountId, mailboxIds, subject }
  var lastCheckedIndex = -1;
  var undoStack = [];
  var undoTimer = null;
  var plainModeMap = {}; // emailId -> boolean
  var revealImagesMap = {}; // emailId -> boolean
  var composeOpen = false;
  var composePopout = false;
  var draggedEntries = null;
  var prefs = {
    signatures: {},
    categories: [],
    favorites: [],
    conversation_view: true,
    block_remote_images: true,
    show_preview: true,
    light_compose: false,
    density: "comfortable"
  };

  var composeState = {
    inReplyTo: null,
    references: null,
    draftId: null,
    attachments: [],
    to: [],
    cc: [],
    bcc: []
  };
  var confirmCallback = null;
  var folderModalState = { mode: "create", accountId: null, mailboxId: null };
  var activeIframeCleanup = [];

  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text !== undefined && text !== null) n.textContent = text;
    return n;
  }

  // Crisp 15px Monochrome MailCraft SVG Icons (no raw Unicode emoji chrome)
  var ICON_SPECS = {
    inbox: [
      ["polyline", { points: "22 12 16 12 14 15 10 15 8 12 2 12" }],
      ["path", { d: "M5.45 5.11L2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" }]
    ],
    drafts: [
      ["path", { d: "M12 20h9" }],
      ["path", { d: "M16.5 3.5a2.121 2.121 0 1 1 3 3L7 19l-4 1 1-4L16.5 3.5z" }]
    ],
    sent: [
      ["line", { x1: "22", y1: "2", x2: "11", y2: "13" }],
      ["polygon", { points: "22 2 15 22 11 13 2 9 22 2" }]
    ],
    archive: [
      ["rect", { x: "2", y: "4", width: "20", height: "5", rx: "1" }],
      ["path", { d: "M4 9v9a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9" }],
      ["line", { x1: "10", y1: "13", x2: "14", y2: "13" }]
    ],
    junk: [
      ["polygon", { points: "7.86 2 16.14 2 22 7.86 22 16.14 16.14 22 7.86 22 2 16.14 2 7.86 7.86 2" }],
      ["line", { x1: "12", y1: "8", x2: "12", y2: "12" }],
      ["line", { x1: "12", y1: "16", x2: "12.01", y2: "16" }]
    ],
    trash: [
      ["polyline", { points: "3 6 5 6 21 6" }],
      ["path", { d: "M19 6l-1 14a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2L5 6" }],
      ["path", { d: "M10 11v6M14 11v6M9 6V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v2" }]
    ],
    folder: [
      ["path", { d: "M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z" }]
    ],
    mail: [
      ["rect", { x: "2", y: "4", width: "20", height: "16", rx: "2" }],
      ["polyline", { points: "22,6 12,13 2,6" }]
    ],
    mailOpen: [
      ["path", { d: "M21.2 8.4c.5.38.8.97.8 1.6v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V10a2 2 0 0 1 .8-1.6l8-6a2 2 0 0 1 2.4 0l8 6Z" }],
      ["polyline", { points: "22 10 12 16 2 10" }]
    ],
    flag: [
      ["path", { d: "M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z" }],
      ["line", { x1: "4", y1: "22", x2: "4", y2: "15" }]
    ],
    flagFill: [
      ["path", { d: "M4 15s1-1 4-1 5 2 8 2 4-1 4-1V3s-1 1-4 1-5-2-8-2-4 1-4 1z", fill: "currentColor" }],
      ["line", { x1: "4", y1: "22", x2: "4", y2: "15" }]
    ],
    pin: [
      ["path", { d: "M12 17v5" }],
      ["path", { d: "M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z" }]
    ],
    pinFill: [
      ["path", { d: "M12 17v5" }],
      ["path", { d: "M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z", fill: "currentColor" }]
    ],
    star: [
      ["polygon", { points: "12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2" }]
    ],
    starFill: [
      ["polygon", { points: "12 2 15.09 8.26 22 9.27 17 14.14 18.18 21.02 12 17.77 5.82 21.02 7 14.14 2 9.27 8.91 8.26 12 2", fill: "currentColor" }]
    ],
    paperclip: [
      ["path", { d: "m21.44 11.05-9.19 9.19a6 6 0 0 1-8.49-8.49l8.57-8.57A4 4 0 1 1 18 8.84l-8.59 8.57a2 2 0 0 1-2.83-2.83l8.49-8.48" }]
    ],
    reply: [
      ["polyline", { points: "9 17 4 12 9 7" }],
      ["path", { d: "M20 18v-2a4 4 0 0 0-4-4H4" }]
    ],
    replyAll: [
      ["polyline", { points: "7 17 2 12 7 7" }],
      ["polyline", { points: "12 17 7 12 12 7" }],
      ["path", { d: "M22 18v-2a4 4 0 0 0-4-4H7" }]
    ],
    forward: [
      ["polyline", { points: "15 17 20 12 15 7" }],
      ["path", { d: "M4 18v-2a4 4 0 0 1 4-4h12" }]
    ],
    more: [
      ["circle", { cx: "5", cy: "12", r: "1.6", fill: "currentColor", stroke: "none" }],
      ["circle", { cx: "12", cy: "12", r: "1.6", fill: "currentColor", stroke: "none" }],
      ["circle", { cx: "19", cy: "12", r: "1.6", fill: "currentColor", stroke: "none" }]
    ],
    edit: [
      ["path", { d: "M12 20h9" }],
      ["path", { d: "M16.5 3.5a2.121 2.121 0 1 1 3 3L7 19l-4 1 1-4L16.5 3.5z" }]
    ],
    close: [
      ["line", { x1: "18", y1: "6", x2: "6", y2: "18" }],
      ["line", { x1: "6", y1: "6", x2: "18", y2: "18" }]
    ],
    shield: [
      ["path", { d: "M12 22s8-4 8-10V5l-8-3-8 3v7c0 6 8 10 8 10z" }]
    ],
    check: [
      ["polyline", { points: "20 6 9 17 4 12" }]
    ],
    copy: [
      ["rect", { x: "9", y: "9", width: "13", height: "13", rx: "2" }],
      ["path", { d: "M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" }]
    ]
  };

  function svgIcon(name, size) {
    var sz = size || 15;
    var svg = document.createElementNS(SVG_NS, "svg");
    svg.setAttribute("viewBox", "0 0 24 24");
    svg.setAttribute("width", String(sz));
    svg.setAttribute("height", String(sz));
    svg.setAttribute("fill", "none");
    svg.setAttribute("stroke", "currentColor");
    svg.setAttribute("stroke-width", "1.75");
    svg.setAttribute("stroke-linecap", "round");
    svg.setAttribute("stroke-linejoin", "round");
    var shapes = ICON_SPECS[name] || ICON_SPECS.folder;
    shapes.forEach(function (pair) {
      var node = document.createElementNS(SVG_NS, pair[0]);
      var attrs = pair[1];
      Object.keys(attrs).forEach(function (k) { node.setAttribute(k, attrs[k]); });
      svg.appendChild(node);
    });
    return svg;
  }

  function roleIconName(role) {
    if (role === "inbox" || role === "drafts" || role === "sent" || role === "archive" || role === "junk" || role === "trash") return role;
    return "folder";
  }

  document.querySelectorAll(".ico-slot[data-ico]").forEach(function (slot) {
    slot.replaceChildren(svgIcon(slot.getAttribute("data-ico"), 15));
  });

  function clearPopoverMenus() {
    ["rib-move-menu", "rib-copy-menu", "rib-cat-menu", "rib-more-menu", "search-hints", "msg-context-menu"].forEach(function (id) {
      var m = document.getElementById(id);
      if (m) m.hidden = true;
    });
    document.querySelectorAll(".card-more-menu").forEach(function (m) { m.hidden = true; });
    var tp = document.getElementById("mercury-theme-popover");
    if (tp) tp.hidden = true;
    var tb = document.getElementById("mercury-theme-btn");
    if (tb) tb.setAttribute("aria-expanded", "false");
    var mb = document.getElementById("rib-more-btn");
    if (mb) mb.setAttribute("aria-expanded", "false");
  }

  // Per-app Mercury Theme Engine + MailCraft App Bar Tokens
  function normalizeThemeHex(raw) {
    if (typeof raw !== "string") return null;
    var s = raw.trim().replace(/^#/, "");
    if (/^[0-9a-fA-F]{3}$/.test(s)) s = s[0] + s[0] + s[1] + s[1] + s[2] + s[2];
    return /^[0-9a-fA-F]{6}$/.test(s) ? "#" + s.toUpperCase() : null;
  }

  function hexRgb(hex) {
    var h = normalizeThemeHex(hex) || DEFAULT_THEME.primary;
    return [parseInt(h.slice(1, 3), 16), parseInt(h.slice(3, 5), 16), parseInt(h.slice(5, 7), 16)];
  }

  function rgbToHex(rgb) {
    return "#" + rgb.map(function (c) {
      var v = Math.max(0, Math.min(255, Math.round(c)));
      return (v < 16 ? "0" : "") + v.toString(16);
    }).join("");
  }

  function mixRgb(a, b, t) {
    return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
  }

  function relLum(rgb) {
    var lin = rgb.map(function (v) {
      var s = v / 255;
      return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * lin[0] + 0.7152 * lin[1] + 0.0722 * lin[2];
  }

  function normalizeThemeCfg(raw) {
    var o = raw && typeof raw === "object" ? raw : {};
    var primary = normalizeThemeHex(o.primary) || DEFAULT_THEME.primary;
    var surface = o.surface ? (normalizeThemeHex(o.surface) || "") : "";
    var tMode = (o.mode === "light" || o.mode === "dark" || o.mode === "auto") ? o.mode : "auto";
    var radius = (o.radius === "sm" || o.radius === "lg" || o.radius === "md") ? o.radius : "md";
    var preset = typeof o.preset === "string" && o.preset.trim()
      ? o.preset.trim().slice(0, 32)
      : (primary === DEFAULT_THEME.primary ? DEFAULT_THEME.preset : "custom");
    return { preset: preset, mode: tMode, primary: primary, surface: surface, radius: radius };
  }

  function resolveMode(m) {
    if (m === "light" || m === "dark") return m;
    return (window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches) ? "dark" : "light";
  }

  function applyTheme(cfg) {
    var prevMode = document.documentElement.getAttribute("data-theme");
    var norm = normalizeThemeCfg(cfg);
    var modeName = resolveMode(norm.mode);
    var root = document.documentElement;
    root.setAttribute("data-theme", modeName);
    root.style.setProperty("--orbit-loader-accent", norm.primary);
    root.style.setProperty("--accent-solid", norm.primary);

    var rgb = hexRgb(norm.primary);
    var accentText = norm.primary;
    if (modeName === "dark") {
      accentText = norm.primary === "#17859C" ? "#3FB8C4" : rgbToHex(mixRgb(rgb, [255, 255, 255], 0.36));
    }
    root.style.setProperty("--accent", accentText);
    root.style.setProperty("--accent-ink", relLum(rgb) > 0.42 ? "#1F2328" : "#FFFFFF");

    if (modeName === "dark") {
      root.style.setProperty("--bar", rgbToHex(mixRgb(rgb, [7, 9, 11], 0.32)));
      root.style.setProperty("--on-bar", "#FFFFFF");
    } else {
      root.style.setProperty("--bar", norm.primary);
      root.style.setProperty("--on-bar", relLum(rgb) > 0.48 ? "#1F2328" : "#FFFFFF");
    }

    if (norm.surface) {
      var sr = hexRgb(norm.surface);
      if (modeName === "dark") {
        root.style.setProperty("--bg", rgbToHex(mixRgb([18, 19, 22], sr, 0.10)));
        root.style.setProperty("--surface", rgbToHex(mixRgb([37, 40, 44], sr, 0.08)));
        root.style.setProperty("--chrome", rgbToHex(mixRgb([25, 26, 29], sr, 0.10)));
        root.style.setProperty("--raised", rgbToHex(mixRgb([46, 50, 56], sr, 0.12)));
      } else {
        root.style.setProperty("--bg", rgbToHex(mixRgb([243, 244, 246], sr, 0.12)));
        root.style.setProperty("--surface", rgbToHex(mixRgb([255, 255, 255], sr, 0.05)));
        root.style.setProperty("--chrome", rgbToHex(mixRgb([247, 248, 250], sr, 0.10)));
        root.style.setProperty("--raised", rgbToHex(mixRgb([238, 240, 243], sr, 0.12)));
      }
    } else {
      root.style.removeProperty("--bg");
      root.style.removeProperty("--surface");
      root.style.removeProperty("--chrome");
      root.style.removeProperty("--raised");
    }

    if (norm.radius === "sm" || norm.radius === "lg") root.setAttribute("data-orbit-radius", norm.radius);
    else root.removeAttribute("data-orbit-radius");

    var dot = document.getElementById("mercury-theme-dot");
    if (dot) dot.style.backgroundColor = norm.primary;
    var hub = document.getElementById("orbit-master-link");
    if (hub) hub.style.boxShadow = "0 8px 22px rgba(" + rgb.join(",") + ",0.34)";

    var pop = document.getElementById("mercury-theme-popover");
    if (pop) {
      pop.querySelectorAll("[data-mercury-mode]").forEach(function (b) {
        b.classList.toggle("active", b.getAttribute("data-mercury-mode") === norm.mode);
      });
      pop.querySelectorAll("[data-mercury-radius]").forEach(function (b) {
        b.classList.toggle("active", b.getAttribute("data-mercury-radius") === norm.radius);
      });
      pop.querySelectorAll("[data-mercury-preset]").forEach(function (b) {
        var match = b.getAttribute("data-mercury-preset") === norm.preset && b.getAttribute("data-mercury-hex") === norm.primary;
        b.classList.toggle("active", match);
      });
      var cIn = document.getElementById("mercury-theme-color");
      var hIn = document.getElementById("mercury-theme-hex");
      var sIn = document.getElementById("mercury-theme-surface");
      if (cIn && document.activeElement !== cIn) cIn.value = norm.primary;
      if (hIn && document.activeElement !== hIn) hIn.value = norm.primary;
      if (sIn && document.activeElement !== sIn) sIn.value = norm.surface || "#FFFFFF";
    }

    var icon = document.getElementById("theme-icon");
    if (icon) {
      icon.replaceChildren();
      if (modeName === "dark") {
        var c = document.createElementNS(SVG_NS, "circle");
        c.setAttribute("cx", "12"); c.setAttribute("cy", "12"); c.setAttribute("r", "4");
        icon.appendChild(c);
        SUN_PATHS.forEach(function (d) {
          var p = document.createElementNS(SVG_NS, "path");
          p.setAttribute("d", d);
          icon.appendChild(p);
        });
      } else {
        var mp = document.createElementNS(SVG_NS, "path");
        mp.setAttribute("d", "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z");
        icon.appendChild(mp);
      }
    }

    if (prevMode && prevMode !== modeName && activeThread.length && !composeOpen) {
      renderReader();
    }
    return norm;
  }

  function readTheme() {
    try {
      var raw = localStorage.getItem(THEME_KEY);
      return raw ? normalizeThemeCfg(JSON.parse(raw)) : normalizeThemeCfg(DEFAULT_THEME);
    } catch (e) {
      return normalizeThemeCfg(DEFAULT_THEME);
    }
  }

  function writeTheme(cfg) {
    var norm = normalizeThemeCfg(cfg);
    try { localStorage.setItem(THEME_KEY, JSON.stringify(norm)); } catch (e) {}
    return norm;
  }

  function setThemeStatus(text) {
    var elStatus = document.getElementById("mercury-theme-status");
    if (elStatus) elStatus.textContent = text;
  }

  function saveThemeToServer(cfg) {
    var norm = writeTheme(cfg);
    setThemeStatus("Menyimpan…");
    return fetch(THEME_API, {
      method: "PUT",
      credentials: "include",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(norm)
    })
      .then(function (r) {
        if (!r.ok) throw new Error("HTTP " + r.status);
        return r.json();
      })
      .then(function (saved) {
        var finalCfg = writeTheme(saved);
        applyTheme(finalCfg);
        setThemeStatus("Tersimpan");
        return finalCfg;
      })
      .catch(function () {
        setThemeStatus("Disimpan lokal");
        return norm;
      });
  }

  var swatchBox = document.getElementById("mercury-theme-swatches");
  if (swatchBox) {
    THEME_PRESETS.forEach(function (pr) {
      var b = document.createElement("button");
      b.type = "button";
      b.className = "theme-swatch";
      b.title = pr.name;
      b.setAttribute("aria-label", pr.name);
      b.setAttribute("data-mercury-preset", pr.id);
      b.setAttribute("data-mercury-hex", pr.primary);
      b.style.backgroundColor = pr.primary;
      swatchBox.appendChild(b);
    });
  }

  applyTheme(readTheme());
  fetch(THEME_API, { cache: "no-store" })
    .then(function (r) { return r.ok ? r.json() : null; })
    .then(function (srv) {
      if (!srv) return;
      applyTheme(writeTheme(srv));
    })
    .catch(function () {});

  document.getElementById("theme-toggle").addEventListener("click", function () {
    var cur = readTheme();
    cur.mode = resolveMode(cur.mode || "auto") === "dark" ? "light" : "dark";
    applyTheme(writeTheme(cur));
    void saveThemeToServer(cur);
  });

  var mercuryThemeBtn = document.getElementById("mercury-theme-btn");
  var mercuryThemePop = document.getElementById("mercury-theme-popover");
  if (mercuryThemeBtn && mercuryThemePop) {
    mercuryThemeBtn.addEventListener("click", function (ev) {
      ev.stopPropagation();
      var wasHidden = mercuryThemePop.hidden;
      clearPopoverMenus();
      mercuryThemePop.hidden = !wasHidden;
      mercuryThemeBtn.setAttribute("aria-expanded", String(wasHidden));
      if (wasHidden) applyTheme(readTheme());
    });
    mercuryThemePop.addEventListener("click", function (ev) {
      ev.stopPropagation();
      var t = ev.target;
      if (!(t instanceof HTMLElement)) return;
      var btnTarget = t.closest("[data-mercury-preset], [data-mercury-mode], [data-mercury-radius]");
      if (!btnTarget) return;
      var cur = readTheme();
      var preset = btnTarget.getAttribute("data-mercury-preset");
      var hex = btnTarget.getAttribute("data-mercury-hex");
      if (preset && hex) {
        cur.preset = preset;
        cur.primary = hex;
        applyTheme(writeTheme(cur));
        setThemeStatus("Preview — klik Simpan");
        return;
      }
      var mAttr = btnTarget.getAttribute("data-mercury-mode");
      if (mAttr) {
        cur.mode = mAttr;
        applyTheme(writeTheme(cur));
        return;
      }
      var rAttr = btnTarget.getAttribute("data-mercury-radius");
      if (rAttr) {
        cur.radius = rAttr;
        applyTheme(writeTheme(cur));
      }
    });
    document.getElementById("mercury-theme-color").addEventListener("input", function (ev) {
      var cur = readTheme();
      cur.preset = "custom";
      cur.primary = ev.target.value;
      applyTheme(writeTheme(cur));
      setThemeStatus("Preview — klik Simpan");
    });
    document.getElementById("mercury-theme-hex").addEventListener("input", function (ev) {
      var nh = normalizeThemeHex(ev.target.value);
      if (!nh) return;
      var cur = readTheme();
      cur.preset = "custom";
      cur.primary = nh;
      applyTheme(writeTheme(cur));
      setThemeStatus("Preview — klik Simpan");
    });
    document.getElementById("mercury-theme-surface").addEventListener("input", function (ev) {
      var cur = readTheme();
      cur.surface = ev.target.value;
      applyTheme(writeTheme(cur));
    });
    document.getElementById("mercury-theme-surface-clear").addEventListener("click", function () {
      var cur = readTheme();
      cur.surface = "";
      applyTheme(writeTheme(cur));
    });
    document.getElementById("mercury-theme-reset").addEventListener("click", function () {
      var next = writeTheme(DEFAULT_THEME);
      applyTheme(next);
      void saveThemeToServer(next);
    });
    document.getElementById("mercury-theme-save").addEventListener("click", function () {
      void saveThemeToServer(readTheme());
    });
  }

  document.getElementById("mercury-signout").addEventListener("click", function () {
    var reqs = [fetch("/api/v1/orbit/auth/sign_out", { method: "POST", credentials: "include" }).catch(function () {})];
    try {
      var raw = localStorage.getItem("pulsar.session");
      if (raw) {
        var s = JSON.parse(raw);
        if (s && s["access-token"] && s.client && s.uid) {
          reqs.push(fetch("/auth/sign_out", {
            method: "DELETE",
            headers: { "access-token": s["access-token"], client: s.client, uid: s.uid }
          }).catch(function () {}));
        }
      }
      localStorage.removeItem("pulsar.session");
      localStorage.removeItem("venus.token");
    } catch (e) {}
    Promise.all(reqs).finally(function () { window.location.assign("/master/auth/login"); });
  });

  function setSyncStatus(text) {
    var node = document.getElementById("sync-status");
    if (node) node.textContent = text;
  }

  function apiFetch(url, opts) {
    var o = Object.assign({ credentials: "include", cache: "no-store" }, opts || {});
    return fetch(url, o).then(function (res) {
      if (res.status === 401) {
        window.location.assign("/master/auth/login?next=%2Fapps%2Fmercury%2F");
        throw new Error("unauthorized");
      }
      return res.json().catch(function () { return {}; }).then(function (data) {
        if (!res.ok) throw new Error(data.error || ("HTTP " + res.status));
        return data;
      });
    });
  }

  function hideBootLoader() {
    var loader = document.getElementById("orbit-boot-loader");
    if (!loader) return;
    loader.style.opacity = "0";
    loader.style.pointerEvents = "none";
    setTimeout(function () {
      if (loader.parentNode) loader.parentNode.removeChild(loader);
    }, 170);
  }

  function renderLoading(container, label) {
    container.replaceChildren();
    var box = el("div", "orbit-loader orbit-loader-sm");
    box.setAttribute("role", "status");
    var badge = el("div", "orbit-loader-badge");
    badge.appendChild(el("div", "orbit-loader-ring"));
    var img = document.createElement("img");
    img.src = "/apps/pulsar/brand-assets/mercury-mark.svg";
    img.alt = "Mercury";
    img.width = 16;
    img.height = 16;
    img.className = "orbit-loader-logo";
    badge.appendChild(img);
    box.appendChild(badge);
    box.appendChild(el("span", "orbit-loader-label", label || "Memuat…"));
    container.appendChild(box);
  }

  function renderEmpty(container, title, subtitle, actionLabel, onAction) {
    container.replaceChildren();
    var box = el("div", "empty-state");
    box.appendChild(el("div", "empty-title", title));
    if (subtitle) box.appendChild(el("div", "", subtitle));
    if (actionLabel && onAction) {
      var b = el("button", "btn btn-primary", actionLabel);
      b.type = "button";
      b.style.marginTop = "8px";
      b.addEventListener("click", onAction);
      box.appendChild(b);
    }
    container.appendChild(box);
  }

  function openConfirm(title, desc, btnLabel, onOk) {
    document.getElementById("confirm-title").textContent = title;
    document.getElementById("confirm-desc").textContent = desc;
    document.getElementById("confirm-ok").textContent = btnLabel || "Ya, Lanjutkan";
    confirmCallback = onOk;
    document.getElementById("confirm-modal").hidden = false;
  }

  document.getElementById("confirm-close").addEventListener("click", function () {
    document.getElementById("confirm-modal").hidden = true;
    confirmCallback = null;
  });
  document.getElementById("confirm-cancel").addEventListener("click", function () {
    document.getElementById("confirm-modal").hidden = true;
    confirmCallback = null;
  });
  document.getElementById("confirm-ok").addEventListener("click", function () {
    var cb = confirmCallback;
    document.getElementById("confirm-modal").hidden = true;
    confirmCallback = null;
    if (cb) cb();
  });

  function formatAddrs(list) {
    if (!Array.isArray(list) || !list.length) return "(tidak diketahui)";
    return list.map(function (a) {
      return a.name ? (a.name + " <" + a.email + ">") : a.email;
    }).join(", ");
  }

  function avatarInitials(item) {
    var label = (item && (item.name || item.email)) || "?";
    var parts = label.trim().split(/[\s.@]+/).filter(Boolean);
    if (parts.length >= 2) return (parts[0][0] + parts[1][0]).toUpperCase();
    return label.slice(0, 2).toUpperCase();
  }

  function avatarColor(seed) {
    var sum = 0;
    for (var i = 0; i < seed.length; i++) sum = (sum + seed.charCodeAt(i)) % 997;
    return AVATAR_COLORS[sum % AVATAR_COLORS.length];
  }

  var avatarCache = new Map();
  function renderSenderAvatar(item, colorSeed) {
    var av = el("div", "avatar", avatarInitials(item));
    av.style.backgroundColor = avatarColor(colorSeed || "");
    var seed = String((item && item.name) || "").trim() || String((item && item.email) || "").trim();
    seed = seed.toLowerCase().slice(0, 128);
    if (!seed || !window.inkfolk) return av;
    try {
      if (!avatarCache.has(seed)) avatarCache.set(seed, window.inkfolk.createAvatarDataUri({ style: "folk", seed: seed, size: 96, motion: false }));
      var img = document.createElement("img");
      img.alt = "";
      img.src = avatarCache.get(seed);
      av.textContent = "";
      img.onerror = function () { img.remove(); av.textContent = avatarInitials(item); };
      av.appendChild(img);
    } catch (e) { /* Keep initials when generation fails. */ }
    return av;
  }

  function formatShortDate(iso) {
    if (!iso) return "";
    var d = new Date(iso);
    if (isNaN(d.getTime())) return iso.slice(0, 10);
    var now = new Date();
    if (d.toDateString() === now.toDateString()) {
      return d.toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" });
    }
    return d.toLocaleDateString("id-ID", { day: "numeric", month: "short" });
  }

  function dateGroupLabel(msg) {
    if (msg.pinned) return "Disematkan";
    var d = new Date(msg.received_at);
    if (isNaN(d.getTime())) return "Lebih lama";
    var now = new Date();
    var todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
    var msgTime = d.getTime();
    var dayMs = 86400000;
    if (msgTime >= todayStart) return "Hari ini";
    if (msgTime >= todayStart - dayMs) return "Kemarin";
    if (msgTime >= todayStart - 7 * dayMs) return "Minggu ini";
    if (msgTime >= todayStart - 30 * dayMs) return "Bulan ini";
    return "Lebih lama";
  }

  function extractSearchTerms(query) {
    if (!query) return [];
    var out = [];
    String(query).split(/\s+/).forEach(function (tok) {
      if (!tok || tok.charAt(0) === "-") return;
      var colon = tok.indexOf(":");
      if (colon > 0) {
        var k = tok.slice(0, colon).toLowerCase();
        var v = tok.slice(colon + 1).replace(/^"|"$/g, "").trim();
        if ((k === "from" || k === "to" || k === "subject") && v.length >= 2) out.push(v);
        return;
      }
      var clean = tok.replace(/^"|"$/g, "").trim();
      if (clean.length >= 2) out.push(clean);
    });
    return out.slice(0, 6);
  }

  function appendHighlightedText(parent, text, terms) {
    var str = String(text || "");
    if (!terms || !terms.length || !str) {
      parent.textContent = str;
      return;
    }
    var lower = str.toLowerCase();
    var lTerms = terms.map(function (t) { return t.toLowerCase(); }).filter(Boolean);
    var pos = 0;
    while (pos < str.length) {
      var bestIdx = -1;
      var bestLen = 0;
      for (var i = 0; i < lTerms.length; i++) {
        var idx = lower.indexOf(lTerms[i], pos);
        if (idx !== -1 && (bestIdx === -1 || idx < bestIdx)) {
          bestIdx = idx;
          bestLen = lTerms[i].length;
        }
      }
      if (bestIdx === -1) {
        parent.appendChild(document.createTextNode(str.slice(pos)));
        break;
      }
      if (bestIdx > pos) {
        parent.appendChild(document.createTextNode(str.slice(pos, bestIdx)));
      }
      var mk = document.createElement("mark");
      mk.className = "search-hl";
      mk.textContent = str.slice(bestIdx, bestIdx + bestLen);
      parent.appendChild(mk);
      pos = bestIdx + bestLen;
    }
  }

  function getActiveMailboxObj() {
    if (mode !== "account" || !activeAccountId || !activeMailboxId) return null;
    var list = mailboxesByAccount[activeAccountId] || [];
    return list.find(function (m) { return m.id === activeMailboxId; }) || null;
  }

  function isTrashOrJunkFolder() {
    var mb = getActiveMailboxObj();
    return Boolean(mb && (mb.role === "trash" || mb.role === "junk"));
  }

  function selectedEntries() {
    return Object.keys(selectedMap).map(function (id) {
      return Object.assign({ id: id }, selectedMap[id]);
    });
  }

  function targetEntriesForRibbon() {
    var sel = selectedEntries();
    if (sel.length) return sel;
    if (activeMessage && activeMessageAccountId) {
      return [{
        id: activeMessage.id,
        accountId: activeMessageAccountId,
        mailboxIds: activeMessage.mailbox_ids || [],
        subject: activeMessage.subject
      }];
    }
    return [];
  }

  function savePrefsSilent() {
    return apiFetch("/api/v1/mercury/prefs", {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(prefs)
    }).then(function (res) {
      if (res && res.prefs) prefs = res.prefs;
      return prefs;
    }).catch(function () {});
  }

  function renderMoreMenuItems() {
    var isCompact = prefs.density === "compact";
    var btnComfy = document.getElementById("more-density-comfy");
    var btnCompact = document.getElementById("more-density-compact");
    var btnPrev = document.getElementById("more-toggle-preview");

    var setMenuCheck = function (btn, checked, text) {
      btn.replaceChildren();
      var slot = el("span", "ico-slot");
      if (checked) slot.appendChild(svgIcon("check", 14));
      btn.appendChild(slot);
      btn.appendChild(el("span", "", text));
    };
    setMenuCheck(btnComfy, !isCompact, "Kepadatan: Nyaman");
    setMenuCheck(btnCompact, isCompact, "Kepadatan: Padat (Compact)");
    setMenuCheck(btnPrev, prefs.show_preview !== false, "Tampilkan cuplikan pesan");

    var folderSec = document.getElementById("more-folder-sec");
    var activeMb = getActiveMailboxObj();
    if (mode === "account" && activeMb) {
      folderSec.hidden = false;
      document.getElementById("maint-empty-trash").hidden = !(activeMb.role === "trash" || activeMb.role === "junk");
    } else {
      folderSec.hidden = true;
    }
  }

  function updateToolbarAndBulkState() {
    var sel = selectedEntries();
    var targets = targetEntriesForRibbon();
    var hasTargets = targets.length > 0;
    var hasActiveMsg = Boolean(activeMessage && activeMessageAccountId);
    var permanent = isTrashOrJunkFolder();

    document.getElementById("rib-delete-btn").disabled = !hasTargets;
    document.getElementById("rib-delete-label").textContent = permanent ? "Hapus Permanen" : "Hapus";
    document.getElementById("rib-delete-btn").classList.toggle("rbtn-danger", permanent);
    document.getElementById("rib-archive-btn").disabled = !hasTargets;
    document.getElementById("rib-junk-btn").disabled = !hasTargets;
    document.getElementById("rib-move-btn").disabled = !hasTargets;
    document.getElementById("rib-copy-btn").disabled = !hasTargets;
    document.getElementById("rib-reply-btn").disabled = !hasActiveMsg;
    document.getElementById("rib-reply-all-btn").disabled = !hasActiveMsg;
    document.getElementById("rib-forward-btn").disabled = !hasActiveMsg;
    document.getElementById("rib-read-btn").disabled = !hasTargets;
    document.getElementById("rib-star-btn").disabled = !hasTargets;
    document.getElementById("rib-pin-btn").disabled = !hasTargets;
    document.getElementById("rib-cat-btn").disabled = !hasTargets;
    document.getElementById("rib-print-btn").disabled = !hasActiveMsg;
    document.getElementById("rib-undo-btn").disabled = undoStack.length === 0;
    document.getElementById("rib-thread-btn").classList.toggle("active", Boolean(prefs.conversation_view));

    var readBtn = document.getElementById("rib-read-btn");
    if (hasActiveMsg) {
      var markReadLabel = activeMessage.unread ? "Tandai Dibaca (Q)" : "Tandai Belum Dibaca (Q)";
      readBtn.title = markReadLabel;
      readBtn.setAttribute("aria-label", markReadLabel);
    } else {
      readBtn.title = "Tandai Dibaca / Belum Dibaca (Q)";
      readBtn.setAttribute("aria-label", "Tandai Dibaca / Belum Dibaca");
    }

    document.getElementById("sort-dir-btn").textContent = sortDir === "asc" ? "↑" : "↓";
    document.getElementById("sort-dir-btn").title = sortDir === "asc" ? "Urutkan menurun" : "Urutkan menaik";

    var bulkBar = document.getElementById("bulk-bar");
    bulkBar.hidden = sel.length === 0;
    document.getElementById("bulk-count").textContent = sel.length + " dipilih";
    var bulkTrashBtn = document.getElementById("bulk-trash-btn");
    bulkTrashBtn.textContent = permanent ? "Hapus Permanen" : "Hapus";
    bulkTrashBtn.dataset.bulk = permanent ? "delete" : "trash";

    var chkAll = document.getElementById("select-all-chk");
    if (!messages.length) {
      chkAll.checked = false;
      chkAll.indeterminate = false;
    } else {
      var selectedVisible = messages.filter(function (m) { return Boolean(selectedMap[m.id]); }).length;
      chkAll.checked = selectedVisible > 0 && selectedVisible === messages.length;
      chkAll.indeterminate = selectedVisible > 0 && selectedVisible < messages.length;
    }

    renderMoreMenuItems();
  }

  function applyLightComposeUI() {
    var isLight = Boolean(prefs.light_compose);
    var editor = document.getElementById("cmp-editor");
    var btn = document.getElementById("rte-light-compose-btn");
    if (editor) editor.classList.toggle("light-paper", isLight);
    if (btn) {
      btn.classList.toggle("active", isLight);
      btn.setAttribute("aria-pressed", String(isLight));
    }
  }

  function applyPrefsUI() {
    var app = document.getElementById("mercury-app");
    app.setAttribute("data-density", prefs.density === "compact" ? "compact" : "comfortable");
    app.setAttribute("data-show-preview", prefs.show_preview === false ? "false" : "true");
    applyLightComposeUI();
    updateToolbarAndBulkState();
  }

  function isFavoriteFolder(accountId, mailboxId) {
    return (prefs.favorites || []).some(function (f) {
      return Number(f.account_id) === Number(accountId) && f.mailbox_id === mailboxId;
    });
  }

  function toggleFavoriteFolder(accountId, mb) {
    if (!Array.isArray(prefs.favorites)) prefs.favorites = [];
    var idx = prefs.favorites.findIndex(function (f) {
      return Number(f.account_id) === Number(accountId) && f.mailbox_id === mb.id;
    });
    if (idx >= 0) {
      prefs.favorites.splice(idx, 1);
    } else {
      prefs.favorites.push({
        account_id: Number(accountId),
        mailbox_id: mb.id,
        name: mb.name,
        role: mb.role || null
      });
    }
    renderFavoritesList();
    renderAccountsTree();
    void savePrefsSilent();
  }

  function bindFolderDropTarget(btnEl, targetAccountId, targetMailboxId) {
    btnEl.addEventListener("dragover", function (ev) {
      if (!draggedEntries || !draggedEntries.length) return;
      ev.preventDefault();
      if (ev.dataTransfer) ev.dataTransfer.dropEffect = "move";
      btnEl.classList.add("drag-over");
    });
    btnEl.addEventListener("dragleave", function () {
      btnEl.classList.remove("drag-over");
    });
    btnEl.addEventListener("drop", function (ev) {
      ev.preventDefault();
      btnEl.classList.remove("drag-over");
      var list = draggedEntries;
      draggedEntries = null;
      if (!list || !list.length) return;
      var sameAcct = list.filter(function (e) { return Number(e.accountId) === Number(targetAccountId); });
      if (!sameAcct.length) {
        setSyncStatus("Pindah antar akun berbeda tidak didukung JMAP");
        return;
      }
      runBulkOnEntries(sameAcct, "move", { mailbox_id: targetMailboxId });
    });
  }

  function renderFavoritesList() {
    var slot = document.getElementById("fav-folders-slot");
    slot.replaceChildren();
    var favs = Array.isArray(prefs.favorites) ? prefs.favorites : [];
    favs.forEach(function (fav) {
      var mbs = mailboxesByAccount[fav.account_id] || [];
      var liveMb = mbs.find(function (m) { return m.id === fav.mailbox_id; });
      var active = mode === "account" && Number(activeAccountId) === Number(fav.account_id) && activeMailboxId === fav.mailbox_id;
      var acct = accounts.find(function (a) { return Number(a.id) === Number(fav.account_id); });

      var row = el("div", "mb-row");
      var btn = el("button", "mb-btn" + (active ? " active" : ""));
      btn.type = "button";
      var left = el("span", "mb-left");
      left.appendChild(el("span", "ico-slot")).appendChild(svgIcon(roleIconName(liveMb ? liveMb.role : fav.role), 15));
      left.appendChild(el("span", "mb-name", (liveMb ? liveMb.name : fav.name)));
      btn.appendChild(left);

      if (acct && accounts.length > 1) {
        btn.title = (liveMb ? liveMb.name : fav.name) + " (" + acct.email + ")";
      }
      var cnt = liveMb
        ? (liveMb.unread_emails > 0 ? String(liveMb.unread_emails) : "")
        : "";
      if (cnt) btn.appendChild(el("span", "count-num", cnt));
      btn.addEventListener("click", function () {
        closeFolderDrawer();
        selectAccountFolder(fav.account_id, fav.mailbox_id);
      });
      bindFolderDropTarget(btn, fav.account_id, fav.mailbox_id);
      row.appendChild(btn);

      var ops = el("span", "mb-ops pinned-fav");
      var unfav = el("button", "mb-op-btn mb-fav-btn");
      unfav.type = "button";
      unfav.title = "Hapus dari Favorit";
      unfav.appendChild(svgIcon("starFill", 12));
      unfav.addEventListener("click", function (ev) {
        ev.stopPropagation();
        toggleFavoriteFolder(fav.account_id, { id: fav.mailbox_id, name: fav.name, role: fav.role });
      });
      ops.appendChild(unfav);
      row.appendChild(ops);
      slot.appendChild(row);
    });
  }

  document.getElementById("fav-sec-toggle").addEventListener("click", function () {
    favCollapsed = !favCollapsed;
    document.getElementById("favorites-list").hidden = favCollapsed;
    document.getElementById("fav-sec-chev").textContent = favCollapsed ? "▸" : "▾";
    document.getElementById("fav-sec-toggle").setAttribute("aria-expanded", String(!favCollapsed));
  });

  function renderAccountsTree() {
    var root = document.getElementById("accounts-tree");
    root.replaceChildren();
    var totalUnreadAll = 0;
    accounts.forEach(function (a) { totalUnreadAll += Number(a.inbox_unread || 0); });

    var uBtn = document.getElementById("unified-inbox-btn");
    uBtn.classList.toggle("active", mode === "unified");
    var uBadge = document.getElementById("unified-unread");
    if (totalUnreadAll > 0) {
      uBadge.hidden = false;
      uBadge.textContent = String(totalUnreadAll);
    } else {
      uBadge.hidden = true;
    }

    renderFavoritesList();

    if (!accounts.length) {
      root.appendChild(el("div", "pane-sub", "Belum ada akun terhubung"));
      return;
    }

    accounts.forEach(function (a) {
      var grp = el("div", "acct-group");
      var hdr = el("div", "acct-header" + (mode === "account" && a.id === activeAccountId ? " active" : ""));
      var isExp = Boolean(expandedAccounts[a.id]);
      hdr.appendChild(el("span", "acct-chev", isExp ? "▾" : "▸"));
      hdr.appendChild(el("span", "dot " + (a.status === "ok" ? "ok" : "err")));
      hdr.appendChild(el("span", "acct-label", a.email));
      var mbs = mailboxesByAccount[a.id];
      var rolledAcctUnread = Array.isArray(mbs)
        ? mbs.reduce(function (sum, mb) { return sum + Number(mb.unread_emails || 0); }, 0)
        : Number(a.inbox_unread || 0);
      var displayAcctUnread = isExp ? Number(a.inbox_unread || 0) : rolledAcctUnread;
      if (displayAcctUnread > 0) {
        hdr.appendChild(el("span", "acct-badge", String(displayAcctUnread)));
      }
      var delBtn = el("button", "acct-del", "×");
      delBtn.type = "button";
      delBtn.title = "Lepaskan akun " + a.email + " dari vault Orbit";
      delBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        openConfirm("Hapus akun dari vault?", "Akun " + a.email + " akan dilepas dari daftar Mercury (email di server tetap aman).", "Hapus", function () {
          apiFetch("/api/v1/mercury/accounts/" + a.id, { method: "DELETE" })
            .then(function () {
              delete mailboxesByAccount[a.id];
              if (activeAccountId === a.id) {
                mode = "unified";
                activeAccountId = null;
                activeMailboxId = null;
              }
              return loadAccounts();
            });
        });
      });
      hdr.appendChild(delBtn);

      hdr.addEventListener("click", function () {
        expandedAccounts[a.id] = !isExp;
        if (!mailboxesByAccount[a.id]) {
          selectAccountFolder(a.id, null);
        } else {
          renderAccountsTree();
        }
      });
      grp.appendChild(hdr);

      if (isExp) {
        var fList = el("div", "folder-children");
        if (!mbs) {
          fList.appendChild(el("span", "pane-sub", "Memuat folder…"));
          ensureMailboxes(a.id).then(renderAccountsTree).catch(function () {});
        } else {
          var byId = {};
          var childrenMap = {};
          mbs.forEach(function (mb) {
            byId[mb.id] = mb;
            childrenMap[mb.id] = [];
          });
          var roots = [];
          mbs.forEach(function (mb) {
            if (mb.parent_id && byId[mb.parent_id]) {
              childrenMap[mb.parent_id].push(mb);
            } else {
              roots.push(mb);
            }
          });

          var sumSubtreeUnread = function (mb) {
            var total = Number(mb.unread_emails || 0);
            (childrenMap[mb.id] || []).forEach(function (ch) {
              total += sumSubtreeUnread(ch);
            });
            return total;
          };

          var renderFolderNode = function (m, container) {
            var kids = childrenMap[m.id] || [];
            var hasKids = kids.length > 0;
            var fKey = a.id + ":" + m.id;
            var isFoldCollapsed = Boolean(collapsedFolders[fKey]);

            var row = el("div", "mb-row");
            if (hasKids) {
              var chevBtn = el("button", "mb-chev", isFoldCollapsed ? "▸" : "▾");
              chevBtn.type = "button";
              chevBtn.title = isFoldCollapsed ? "Tampilkan subfolder" : "Sembunyikan subfolder";
              chevBtn.addEventListener("click", function (ev) {
                ev.stopPropagation();
                collapsedFolders[fKey] = !isFoldCollapsed;
                renderAccountsTree();
              });
              row.appendChild(chevBtn);
            }
            var active = mode === "account" && activeAccountId === a.id && activeMailboxId === m.id;
            var btn = el("button", "mb-btn" + (active ? " active" : ""));
            btn.type = "button";
            var left = el("span", "mb-left");
            left.appendChild(el("span", "ico-slot")).appendChild(svgIcon(roleIconName(m.role), 15));
            left.appendChild(el("span", "mb-name", m.name));
            btn.appendChild(left);
            var unreadVal = isFoldCollapsed && hasKids ? sumSubtreeUnread(m) : Number(m.unread_emails || 0);
            if (unreadVal > 0) {
              btn.appendChild(el("span", "count-num count-unread", String(unreadVal)));
            } else if (Number(m.total_emails || 0) > 0) {
              btn.appendChild(el("span", "count-num count-total", "[" + m.total_emails + "]"));
            }
            btn.addEventListener("click", function () {
              closeFolderDrawer();
              selectAccountFolder(a.id, m.id);
            });
            bindFolderDropTarget(btn, a.id, m.id);
            row.appendChild(btn);

            var isFav = isFavoriteFolder(a.id, m.id);
            var ops = el("span", "mb-ops" + (isFav ? " pinned-fav" : ""));
            var favBtn = el("button", "mb-op-btn mb-fav-btn");
            favBtn.type = "button";
            favBtn.title = isFav ? "Hapus dari Favorit" : "Tambahkan ke Favorit";
            favBtn.appendChild(svgIcon(isFav ? "starFill" : "star", 12));
            favBtn.addEventListener("click", function (ev) {
              ev.stopPropagation();
              toggleFavoriteFolder(a.id, m);
            });
            ops.appendChild(favBtn);

            if (!m.role) {
              var renBtn = el("button", "mb-op-btn mb-op-edit");
              renBtn.type = "button";
              renBtn.title = "Ganti nama folder";
              renBtn.appendChild(svgIcon("edit", 12));
              renBtn.addEventListener("click", function (ev) {
                ev.stopPropagation();
                openFolderModal("rename", a.id, m.id, m.name);
              });
              var rmBtn = el("button", "mb-op-btn mb-op-edit");
              rmBtn.type = "button";
              rmBtn.title = "Hapus folder kustom";
              rmBtn.appendChild(svgIcon("close", 12));
              rmBtn.addEventListener("click", function (ev) {
                ev.stopPropagation();
                openConfirm("Hapus folder '" + m.name + "'?", "Email di dalam folder tidak ikut terhapus.", "Hapus Folder", function () {
                  apiFetch("/api/v1/mercury/accounts/" + a.id + "/mailboxes/" + encodeURIComponent(m.id), { method: "DELETE" })
                    .then(function () {
                      delete mailboxesByAccount[a.id];
                      if (activeMailboxId === m.id) activeMailboxId = null;
                      return ensureMailboxes(a.id).then(function () {
                        renderAccountsTree();
                        return loadMessages(false);
                      });
                    });
                });
              });
              ops.appendChild(renBtn);
              ops.appendChild(rmBtn);
            }
            row.appendChild(ops);
            container.appendChild(row);

            if (hasKids && !isFoldCollapsed) {
              var subBox = el("div", "folder-subtree");
              kids.forEach(function (ch) { renderFolderNode(ch, subBox); });
              container.appendChild(subBox);
            }
          };

          roots.forEach(function (mb) { renderFolderNode(mb, fList); });
        }
        grp.appendChild(fList);
      }

      root.appendChild(grp);
    });
  }

  function ensureMailboxes(accountId) {
    if (mailboxesByAccount[accountId]) return Promise.resolve(mailboxesByAccount[accountId]);
    return apiFetch("/api/v1/mercury/accounts/" + accountId + "/mailboxes").then(function (data) {
      mailboxesByAccount[accountId] = Array.isArray(data.mailboxes) ? data.mailboxes : [];
      return mailboxesByAccount[accountId];
    });
  }

  // Right-click Message Context Menu
  function openMessageContextMenu(x, y, msg, acctId) {
    var menu = document.getElementById("msg-context-menu");
    menu.replaceChildren();

    var targets = selectedMap[msg.id]
      ? selectedEntries()
      : [{ id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject }];
    var multi = targets.length > 1;
    var labelSuffix = multi ? (" (" + targets.length + ")") : "";

    var addItem = function (icoName, label, danger, fn) {
      var item = el("button", "menu-item" + (danger ? " menu-danger" : ""));
      item.type = "button";
      item.appendChild(el("span", "ico-slot")).appendChild(svgIcon(icoName, 14));
      item.appendChild(el("span", "", label));
      item.addEventListener("click", function () {
        clearPopoverMenus();
        fn();
      });
      menu.appendChild(item);
    };

    if (!multi) {
      addItem("reply", "Balas", false, function () { openAndThen(acctId, msg, function (det) { replyToMessage(det, false); }); });
      addItem("replyAll", "Balas Semua", false, function () { openAndThen(acctId, msg, function (det) { replyToMessage(det, true); }); });
      addItem("forward", "Teruskan", false, function () { openAndThen(acctId, msg, function (det) { forwardMessage(det); }); });
      menu.appendChild(el("div", "menu-sep"));
    }

    addItem(msg.unread ? "mailOpen" : "mail", (msg.unread ? "Tandai dibaca" : "Tandai belum dibaca") + labelSuffix, false, function () {
      runBulkOnEntries(targets, msg.unread ? "read" : "unread");
    });
    addItem(msg.flagged ? "flag" : "flagFill", (msg.flagged ? "Hapus bendera" : "Tandai bendera") + labelSuffix, false, function () {
      runBulkOnEntries(targets, msg.flagged ? "unstar" : "star");
    });
    addItem(msg.pinned ? "pin" : "pinFill", (msg.pinned ? "Lepas sematan" : "Sematkan ke atas") + labelSuffix, false, function () {
      runBulkOnEntries(targets, msg.pinned ? "unpin" : "pin");
    });
    menu.appendChild(el("div", "menu-sep"));
    addItem("archive", "Arsipkan" + labelSuffix, false, function () { runBulkOnEntries(targets, "archive"); });
    addItem("junk", "Tandai Spam" + labelSuffix, false, function () { runBulkOnEntries(targets, "junk"); });
    addItem("trash", (isTrashOrJunkFolder() ? "Hapus permanen" : "Buang ke Sampah") + labelSuffix, true, function () {
      runBulkOnEntries(targets, isTrashOrJunkFolder() ? "delete" : "trash");
    });

    menu.hidden = false;
    var vw = window.innerWidth;
    var vh = window.innerHeight;
    var mw = menu.offsetWidth || 210;
    var mh = menu.offsetHeight || 280;
    menu.style.left = Math.min(x, vw - mw - 10) + "px";
    menu.style.top = Math.min(y, vh - mh - 10) + "px";
  }

  function openAndThen(acctId, summary, cb) {
    if (activeMessage && activeMessage.id === summary.id) {
      cb(activeMessage);
      return;
    }
    apiFetch("/api/v1/mercury/accounts/" + acctId + "/messages/" + encodeURIComponent(summary.id)).then(function (data) {
      if (data && data.message) cb(data.message);
    }).catch(function () {});
  }

  function renderMessagesList() {
    var root = document.getElementById("messages-list");
    var titleNode = document.getElementById("mailbox-title");
    if (searchQuery) {
      titleNode.textContent = 'Hasil: "' + searchQuery + '"';
    } else if (mode === "unified") {
      titleNode.textContent = "Semua Kotak Masuk";
    } else {
      var mb = getActiveMailboxObj();
      titleNode.textContent = mb ? mb.name : "Email";
    }
    document.getElementById("mailbox-count").textContent = totalMessages + " pesan";
    document.getElementById("load-more-wrap").hidden = (mode !== "account" || messages.length >= totalMessages || totalMessages === 0);

    var searchTerms = extractSearchTerms(searchQuery);
    root.replaceChildren();

    if (!messages.length) {
      renderEmpty(root, "Tidak ada email", searchQuery ? "Coba kata kunci atau operator pencarian lain" : "Folder ini kosong");
      updateToolbarAndBulkState();
      return;
    }

    var lastGroup = null;
    messages.forEach(function (msg, idx) {
      var grpLabel = dateGroupLabel(msg);
      if (grpLabel !== lastGroup) {
        lastGroup = grpLabel;
        root.appendChild(el("div", "date-group-hdr", grpLabel));
      }

      var acctId = msg.account_id || activeAccountId;
      var isSel = Boolean(selectedMap[msg.id]);
      var isAct = activeMessage && activeMessage.id === msg.id && activeMessageAccountId === acctId;
      var cls = "msg-row" +
        (msg.unread ? " unread" : "") +
        (isAct ? " active" : "") +
        (isSel ? " selected" : "") +
        (msg.pinned ? " pinned" : "");
      var row = el("div", cls);
      row.dataset.id = msg.id;
      row.draggable = true;

      row.addEventListener("dragstart", function (ev) {
        var entry = { id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject };
        draggedEntries = isSel ? selectedEntries() : [entry];
        if (ev.dataTransfer) {
          ev.dataTransfer.effectAllowed = "move";
          ev.dataTransfer.setData("text/plain", msg.subject || msg.id);
        }
      });
      row.addEventListener("dragend", function () {
        draggedEntries = null;
        document.querySelectorAll(".mb-btn.drag-over").forEach(function (b) { b.classList.remove("drag-over"); });
      });

      row.addEventListener("contextmenu", function (ev) {
        ev.preventDefault();
        clearPopoverMenus();
        openMessageContextMenu(ev.clientX, ev.clientY, msg, acctId);
      });

      // Left column: checkbox + avatar HORIZONTALLY aligned
      var leftCol = el("div", "msg-left-col");
      var chkWrap = el("div", "msg-chk-wrap");
      var chk = document.createElement("input");
      chk.type = "checkbox";
      chk.className = "chk";
      chk.checked = isSel;
      chk.setAttribute("aria-label", "Pilih " + msg.subject);
      chk.addEventListener("click", function (ev) {
        ev.stopPropagation();
        toggleSelectIndex(idx, ev.shiftKey, chk.checked);
      });
      chkWrap.appendChild(chk);
      leftCol.appendChild(chkWrap);

      var firstFrom = Array.isArray(msg.from) && msg.from[0] ? msg.from[0] : { name: "", email: "" };
      var av = renderSenderAvatar(firstFrom, firstFrom.email || msg.subject);
      leftCol.appendChild(av);
      row.appendChild(leftCol);

      // Middle content
      var main = el("div", "msg-main");
      var top = el("div", "msg-top");
      var senderName = firstFrom.name || firstFrom.email || "(Tanpa pengirim)";
      var senderSpan = el("span", "msg-sender");
      appendHighlightedText(senderSpan, senderName, searchTerms);
      top.appendChild(senderSpan);
      top.appendChild(el("span", "msg-date", formatShortDate(msg.received_at)));
      main.appendChild(top);

      var subRow = el("div", "msg-sub-row");
      var subjSpan = el("span", "msg-subject");
      appendHighlightedText(subjSpan, msg.subject, searchTerms);
      subRow.appendChild(subjSpan);

      var inds = el("span", "msg-ind-icons");
      if (msg.thread_count && msg.thread_count > 1) {
        inds.appendChild(el("span", "thread-badge", String(msg.thread_count)));
      }
      if (msg.has_attachment) {
        var clipIco = svgIcon("paperclip", 12);
        clipIco.setAttribute("aria-label", "Lampiran");
        inds.appendChild(clipIco);
      }
      if (msg.flagged) {
        var flgIco = svgIcon("flagFill", 12);
        flgIco.classList.add("flag-lit");
        inds.appendChild(flgIco);
      }
      if (msg.pinned) {
        var pinIco = svgIcon("pinFill", 12);
        pinIco.classList.add("pin-lit");
        inds.appendChild(pinIco);
      }
      if (inds.childNodes.length) subRow.appendChild(inds);
      main.appendChild(subRow);

      var prevDiv = el("div", "msg-preview");
      appendHighlightedText(prevDiv, msg.preview || "", searchTerms);
      main.appendChild(prevDiv);

      if (mode === "unified" || msg.is_draft || (msg.categories && msg.categories.length)) {
        var badges = el("div", "msg-badges");
        if (mode === "unified" && msg.account_email) {
          badges.appendChild(el("span", "acct-pill", msg.account_email.split("@")[0]));
        }
        if (msg.is_draft) {
          badges.appendChild(el("span", "draft-pill", "Draf"));
        }
        (msg.categories || []).forEach(function (slug) {
          var cat = (prefs.categories || []).find(function (c) { return c.slug === slug; });
          var pill = el("span", "cat-pill", cat ? cat.label : slug);
          pill.style.backgroundColor = cat ? cat.color : "#0078D4";
          badges.appendChild(pill);
        });
        main.appendChild(badges);
      }
      row.appendChild(main);

      // Right hover quick actions (monochrome SVG: Read/Unread, Flag, Pin)
      var hActs = el("div", "msg-hover-acts");
      var readHoverBtn = el("button", "row-ico-btn");
      readHoverBtn.type = "button";
      readHoverBtn.title = msg.unread ? "Tandai dibaca" : "Tandai belum dibaca";
      readHoverBtn.appendChild(svgIcon(msg.unread ? "mailOpen" : "mail", 13));
      readHoverBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        runBulkOnEntries([{ id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject }], msg.unread ? "read" : "unread");
      });
      var flagHoverBtn = el("button", "row-ico-btn" + (msg.flagged ? " flag-lit" : ""));
      flagHoverBtn.type = "button";
      flagHoverBtn.title = msg.flagged ? "Hapus bendera" : "Tandai bendera";
      flagHoverBtn.appendChild(svgIcon(msg.flagged ? "flagFill" : "flag", 13));
      flagHoverBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        runBulkOnEntries([{ id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject }], msg.flagged ? "unstar" : "star");
      });
      var pinHoverBtn = el("button", "row-ico-btn" + (msg.pinned ? " pin-lit" : ""));
      pinHoverBtn.type = "button";
      pinHoverBtn.title = msg.pinned ? "Lepas sematan" : "Sematkan";
      pinHoverBtn.appendChild(svgIcon(msg.pinned ? "pinFill" : "pin", 13));
      pinHoverBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        runBulkOnEntries([{ id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject }], msg.pinned ? "unpin" : "pin");
      });
      hActs.appendChild(readHoverBtn);
      hActs.appendChild(flagHoverBtn);
      hActs.appendChild(pinHoverBtn);
      row.appendChild(hActs);

      row.addEventListener("click", function (ev) {
        if (ev.ctrlKey || ev.metaKey || ev.shiftKey) {
          ev.preventDefault();
          toggleSelectIndex(idx, ev.shiftKey, !isSel);
          return;
        }
        if (composeOpen && !composePopout) closeComposer();
        openConversation(acctId, msg);
      });
      root.appendChild(row);
    });

    updateToolbarAndBulkState();
  }

  function toggleSelectIndex(idx, shiftKey, checked) {
    var applyRange = function (start, end, val) {
      var lo = Math.min(start, end);
      var hi = Math.max(start, end);
      for (var i = lo; i <= hi; i++) {
        var m = messages[i];
        if (!m) continue;
        if (val) {
          selectedMap[m.id] = {
            accountId: m.account_id || activeAccountId,
            mailboxIds: m.mailbox_ids || [],
            subject: m.subject
          };
        } else {
          delete selectedMap[m.id];
        }
      }
    };
    if (shiftKey && lastCheckedIndex >= 0 && lastCheckedIndex < messages.length) {
      applyRange(lastCheckedIndex, idx, checked);
    } else {
      applyRange(idx, idx, checked);
    }
    lastCheckedIndex = idx;
    renderMessagesList();
    if (!activeMessage) renderReader();
  }

  // Safe Email Sanitizer + Full-Height Auto-Resizing Sandboxed Iframe Builder
  function escapeHtmlText(str) {
    return String(str || "")
      .replace(/&/g, "&amp;")
      .replace(/</g, "&lt;")
      .replace(/>/g, "&gt;")
      .replace(/"/g, "&quot;");
  }

  function highlightTermsInDocument(doc, terms) {
    if (!doc || !doc.body || !terms || !terms.length) return;
    var lTerms = terms.map(function (t) { return t.toLowerCase(); }).filter(Boolean);
    if (!lTerms.length) return;
    var walker = doc.createTreeWalker(doc.body, NodeFilter.SHOW_TEXT, null);
    var nodes = [];
    var cur;
    while ((cur = walker.nextNode())) {
      var parentTag = cur.parentElement ? cur.parentElement.tagName.toUpperCase() : "";
      if (parentTag === "STYLE" || parentTag === "SCRIPT" || parentTag === "MARK") continue;
      if (cur.nodeValue && cur.nodeValue.trim()) nodes.push(cur);
    }
    nodes.forEach(function (txtNode) {
      var val = txtNode.nodeValue;
      var lower = val.toLowerCase();
      var hasMatch = lTerms.some(function (t) { return lower.indexOf(t) !== -1; });
      if (!hasMatch || !txtNode.parentNode) return;
      var frag = doc.createDocumentFragment();
      var pos = 0;
      while (pos < val.length) {
        var bestIdx = -1;
        var bestLen = 0;
        for (var i = 0; i < lTerms.length; i++) {
          var idx = lower.indexOf(lTerms[i], pos);
          if (idx !== -1 && (bestIdx === -1 || idx < bestIdx)) {
            bestIdx = idx;
            bestLen = lTerms[i].length;
          }
        }
        if (bestIdx === -1) {
          frag.appendChild(doc.createTextNode(val.slice(pos)));
          break;
        }
        if (bestIdx > pos) frag.appendChild(doc.createTextNode(val.slice(pos, bestIdx)));
        var mk = doc.createElement("mark");
        mk.style.background = "rgba(232, 168, 60, 0.38)";
        mk.style.color = "inherit";
        mk.style.borderRadius = "2px";
        mk.textContent = val.slice(bestIdx, bestIdx + bestLen);
        frag.appendChild(mk);
        pos = bestIdx + bestLen;
      }
      txtNode.parentNode.replaceChild(frag, txtNode);
    });
  }

  function hasExplicitSurface(doc) {
    var bodyBg = (doc.body && (doc.body.getAttribute("bgcolor") || doc.body.style.backgroundColor || doc.body.style.background)) || "";
    if (bodyBg.trim() && !/transparent/i.test(bodyBg)) return true;
    var styledEls = doc.body ? doc.body.querySelectorAll("[bgcolor], table[style*='background'], div[style*='background'], td[style*='background']") : [];
    return styledEls.length > 0;
  }

  function buildEmailSrcdoc(rawHtml, opts) {
    var parser = new DOMParser();
    var normalizedHtml = String(rawHtml || "").replace(/--!>/g, "-->");
    var parsed = parser.parseFromString(normalizedHtml, "text/html");
    var blocked = false;

    // Remove unsafe executable tags
    parsed.querySelectorAll("script, noscript, iframe, frame, frameset, object, embed, applet, base").forEach(function (n) {
      n.remove();
    });
    parsed.querySelectorAll("meta[http-equiv]").forEach(function (n) {
      var eq = (n.getAttribute("http-equiv") || "").toLowerCase();
      if (eq === "refresh" || eq === "content-security-policy") n.remove();
    });

    // Strip on* handlers, javascript: URLs, and mask remote images if requested
    parsed.querySelectorAll("*").forEach(function (elNode) {
      Array.prototype.slice.call(elNode.attributes).forEach(function (attr) {
        var name = attr.name.toLowerCase();
        var val = attr.value || "";
        if (name.indexOf("on") === 0) {
          elNode.removeAttribute(attr.name);
          return;
        }
        if ((name === "href" || name === "src" || name === "xlink:href" || name === "formaction") && /^\s*javascript:/i.test(val)) {
          elNode.setAttribute(attr.name, "#");
          return;
        }
      });

      var tag = elNode.tagName.toUpperCase();
      var src = elNode.getAttribute("src") || "";
      if (tag === "IMG" && /^https?:\/\//i.test(src.trim())) {
        if (opts.blockRemote) {
          blocked = true;
          elNode.setAttribute("data-blocked-src", src);
          elNode.setAttribute("src", "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7");
          elNode.removeAttribute("srcset");
          elNode.style.maxHeight = "16px";
          elNode.style.width = "auto";
          elNode.style.opacity = "0.25";
        }
      }
      var srcset = elNode.getAttribute("srcset");
      if (srcset && /https?:\/\//i.test(srcset) && opts.blockRemote) {
        blocked = true;
        elNode.removeAttribute("srcset");
      }
      var bgAttr = elNode.getAttribute("background");
      if (bgAttr && /^https?:\/\//i.test(bgAttr.trim()) && opts.blockRemote) {
        blocked = true;
        elNode.removeAttribute("background");
      }
      var st = elNode.getAttribute("style");
      if (st && /url\(\s*['"]?https?:\/\//i.test(st) && opts.blockRemote) {
        blocked = true;
        elNode.setAttribute("style", st.replace(/url\(\s*['"]?https?:\/\/[^)]+\)/gi, "none"));
      }
    });

    if (opts.searchTerms && opts.searchTerms.length) {
      highlightTermsInDocument(parsed, opts.searchTerms);
    }

    var darkPlain = Boolean(opts.isDark && !hasExplicitSurface(parsed));
    var cspImg = opts.blockRemote ? "img-src data: blob: 'self';" : "img-src data: blob: 'self' https: http:;";
    var cspStyle = opts.blockRemote ? "style-src 'unsafe-inline';" : "style-src 'unsafe-inline' https: http:;";
    var csp = "default-src 'none'; script-src 'none'; object-src 'none'; font-src data: 'self'; " + cspImg + " " + cspStyle;

    var baseCss = [
      "html, body {",
      "  margin: 0 !important;",
      "  padding: " + (darkPlain ? "4px 2px 16px" : "12px 14px 18px") + " !important;",
      "  min-height: 0 !important;",
      "  height: auto !important;",
      "  overflow-x: auto !important;",
      "  overflow-y: hidden !important;",
      "  background: " + (darkPlain ? "#25282C" : "#FFFFFF") + ";",
      "  color: " + (darkPlain ? "#E8EAED" : "#1F2328") + ";",
      "  font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Inter, sans-serif;",
      "  font-size: 14px;",
      "  line-height: 1.55;",
      "  word-break: break-word;",
      "}",
      "a { color: " + (darkPlain ? "#3FB8C4" : (opts.accent || "#17859C")) + "; }",
      "img { max-width: 100% !important; height: auto !important; }",
      "table { max-width: 100% !important; }",
      "pre, code { white-space: pre-wrap; word-break: break-word; max-width: 100%; }",
      "blockquote { margin: 8px 0; padding-left: 12px; border-left: 3px solid " + (darkPlain ? "#4A4F57" : "#D5D9DF") + "; }"
    ].join("\n");

    var headHtml = parsed.head ? parsed.head.innerHTML : "";
    var bodyHtml = parsed.body ? parsed.body.innerHTML : escapeHtmlText(rawHtml);

    var srcdoc = [
      "<!doctype html><html><head><meta charset=\"utf-8\">",
      "<meta http-equiv=\"Content-Security-Policy\" content=\"" + escapeHtmlText(csp) + "\">",
      "<base target=\"_blank\" rel=\"noopener noreferrer\">",
      headHtml,
      "<style>" + baseCss + "</style>",
      "</head><body>",
      bodyHtml,
      "</body></html>"
    ].join("");

    return { srcdoc: srcdoc, blocked: blocked, darkPlain: darkPlain };
  }

  function clearIframeListeners() {
    while (activeIframeCleanup.length) {
      var fn = activeIframeCleanup.pop();
      try { fn(); } catch (e) {}
    }
  }

  function mountAutoSizeIframe(frame, wrapEl) {
    var ro = null;
    var timer = null;

    var syncHeight = function () {
      try {
        var doc = frame.contentDocument;
        if (!doc || !doc.documentElement) return;
        var bodyH = doc.body ? doc.body.scrollHeight : 0;
        var rootH = doc.documentElement.scrollHeight || 0;
        var h = Math.max(bodyH, rootH, 120);
        frame.style.height = (h + 12) + "px";
      } catch (e) {}
    };

    var scheduleSync = function () {
      syncHeight();
      clearTimeout(timer);
      timer = setTimeout(syncHeight, 120);
    };

    frame.addEventListener("load", function () {
      syncHeight();
      try {
        var doc = frame.contentDocument;
        if (!doc) return;
        if (window.ResizeObserver && doc.body) {
          ro = new ResizeObserver(scheduleSync);
          ro.observe(doc.documentElement);
          ro.observe(doc.body);
        }
        doc.querySelectorAll("img").forEach(function (img) {
          if (!img.complete) {
            img.addEventListener("load", scheduleSync, { once: true });
            img.addEventListener("error", scheduleSync, { once: true });
          }
        });
      } catch (e) {}
      setTimeout(syncHeight, 250);
    });

    var onResize = function () { syncHeight(); };
    window.addEventListener("resize", onResize);
    wrapEl._syncHeight = scheduleSync;

    activeIframeCleanup.push(function () {
      clearTimeout(timer);
      window.removeEventListener("resize", onResize);
      if (ro) ro.disconnect();
    });
  }

  function openLightbox(title, srcUrl) {
    document.getElementById("lightbox-title").textContent = title || "Pratinjau Lampiran";
    document.getElementById("lightbox-img").src = srcUrl;
    var dl = document.getElementById("lightbox-download");
    dl.href = srcUrl.replace("?inline=1&", "?");
    dl.download = title || "attachment";
    document.getElementById("img-lightbox-modal").hidden = false;
  }

  document.getElementById("lightbox-close").addEventListener("click", function () {
    document.getElementById("img-lightbox-modal").hidden = true;
    document.getElementById("lightbox-img").src = "";
  });

  function printActiveThread() {
    if (!activeThread.length) return;
    var pf = document.createElement("iframe");
    pf.style.position = "fixed";
    pf.style.right = "-9999px";
    pf.style.width = "800px";
    pf.style.height = "600px";
    pf.setAttribute("aria-hidden", "true");

    var chunks = activeThread.map(function (msg) {
      var fromStr = escapeHtmlText(formatAddrs(msg.from));
      var toStr = escapeHtmlText(formatAddrs(msg.to));
      var dateStr = escapeHtmlText(msg.received_at ? new Date(msg.received_at).toLocaleString("id-ID") : "");
      var bodyHtml = msg.html_body
        ? buildEmailSrcdoc(msg.html_body, { blockRemote: Boolean(prefs.block_remote_images && !revealImagesMap[msg.id]), isDark: false }).srcdoc
        : ("<pre style='white-space:pre-wrap;font-family:sans-serif'>" + escapeHtmlText(msg.text_body || "") + "</pre>");
      return "<article style='margin-bottom:24px;border-top:1px solid #d5d9df;padding-top:12px'>" +
        "<div style='font-weight:600;font-size:14px'>" + fromStr + "</div>" +
        "<div style='color:#5b636e;font-size:12px;margin-bottom:10px'>Kepada: " + toStr + " · " + dateStr + "</div>" +
        "<div>" + bodyHtml.replace(/^[\s\S]*<body[^>]*>/i, "").replace(/<\/body>[\s\S]*$/i, "") + "</div>" +
        "</article>";
    }).join("");

    var docHtml = "<!doctype html><html><head><meta charset='utf-8'><title>" +
      escapeHtmlText(activeMessage ? activeMessage.subject : "Mercury Mail") +
      "</title><style>body{font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',sans-serif;color:#1F2328;padding:24px;line-height:1.5}img{max-width:100%!important;height:auto!important}</style></head><body>" +
      "<h1 style='margin:0 0 12px;font-size:20px'>" + escapeHtmlText(activeMessage ? activeMessage.subject : "") + "</h1>" +
      chunks + "</body></html>";

    document.body.appendChild(pf);
    pf.srcdoc = docHtml;
    pf.addEventListener("load", function () {
      try {
        pf.contentWindow.focus();
        pf.contentWindow.print();
      } catch (e) {
        window.print();
      }
      setTimeout(function () {
        if (pf.parentNode) pf.parentNode.removeChild(pf);
      }, 1000);
    });
  }

  function renderMessageActionButtons(msg, rawBox, showHead) {
    var right = el("div", "msg-card-right");
    right.appendChild(el("span", "reader-date", msg.received_at ? new Date(msg.received_at).toLocaleString("id-ID") : ""));
    if (msg.is_draft) {
      var editDraftBtn = el("button", "btn btn-primary btn-xs", "Lanjutkan Draf");
      editDraftBtn.type = "button";
      editDraftBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        openComposeFromDraft(activeMessageAccountId, msg);
      });
      right.appendChild(editDraftBtn);
    }

    var mkIcoBtn = function (icoName, title, fn) {
      var b = el("button", "icon-btn");
      b.type = "button";
      b.title = title;
      b.setAttribute("aria-label", title);
      b.appendChild(svgIcon(icoName, 15));
      b.addEventListener("click", function (ev) {
        ev.stopPropagation();
        fn(b);
      });
      return b;
    };

    right.appendChild(mkIcoBtn("reply", "Balas (R)", function () { replyToMessage(msg, false); }));
    right.appendChild(mkIcoBtn("replyAll", "Balas Semua (Shift+R)", function () { replyToMessage(msg, true); }));
    right.appendChild(mkIcoBtn("forward", "Teruskan (F)", function () { forwardMessage(msg); }));

    var moreWrap = el("div", "dropdown-wrap");
    var moreMenu = el("div", "popover-menu menu-right card-more-menu");
    moreMenu.hidden = true;

    if (msg.html_body) {
      var isPlain = Boolean(plainModeMap[msg.id]);
      var plainToggle = el("button", "menu-item", isPlain ? "Tampilkan HTML terformat" : "Tampilkan sebagai teks biasa");
      plainToggle.type = "button";
      plainToggle.addEventListener("click", function () {
        plainModeMap[msg.id] = !isPlain;
        renderReader();
      });
      moreMenu.appendChild(plainToggle);
    }

    var hdrItem = el("button", "menu-item", "Lihat header mentah email");
    hdrItem.type = "button";
    hdrItem.addEventListener("click", function () {
      moreMenu.hidden = true;
      if (showHead) showHead();
      rawBox.hidden = !rawBox.hidden;
    });
    moreMenu.appendChild(hdrItem);

    var printItem = el("button", "menu-item", "Cetak / Simpan PDF");
    printItem.type = "button";
    printItem.addEventListener("click", function () {
      moreMenu.hidden = true;
      printActiveThread();
    });
    moreMenu.appendChild(printItem);

    var moreBtn = mkIcoBtn("more", "Opsi pesan lainnya", function () {
      var wasHidden = moreMenu.hidden;
      clearPopoverMenus();
      moreMenu.hidden = !wasHidden;
    });
    moreWrap.appendChild(moreBtn);
    moreWrap.appendChild(moreMenu);
    right.appendChild(moreWrap);
    return right;
  }

  function appendMessageAttachmentsAndBody(container, msg, rawBox) {
    container.appendChild(rawBox);

    if (msg.attachments && msg.attachments.length) {
      var attBar = el("div", "att-bar");
      msg.attachments.forEach(function (att) {
        var isImage = /^image\/(png|jpe?g|gif|webp|avif)/i.test(att.mime_type || "");
        var dlUrl = "/api/v1/mercury/accounts/" + activeMessageAccountId + "/blobs/" + encodeURIComponent(att.blob_id) +
          "?name=" + encodeURIComponent(att.name) + "&type=" + encodeURIComponent(att.mime_type);
        var inlineUrl = "/api/v1/mercury/accounts/" + activeMessageAccountId + "/blobs/" + encodeURIComponent(att.blob_id) +
          "?inline=1&name=" + encodeURIComponent(att.name) + "&type=" + encodeURIComponent(att.mime_type);

        var chip = document.createElement(isImage ? "button" : "a");
        chip.className = "att-chip";
        if (isImage) {
          chip.type = "button";
          chip.addEventListener("click", function () { openLightbox(att.name, inlineUrl); });
        } else {
          chip.href = dlUrl;
          chip.download = att.name;
        }
        chip.appendChild(el("span", "ico-slot")).appendChild(svgIcon("paperclip", 13));
        chip.appendChild(el("span", "", att.name));
        chip.appendChild(el("span", "att-size", Math.max(1, Math.round(att.size / 1024)) + " KB"));
        attBar.appendChild(chip);
      });
      container.appendChild(attBar);
    }

    var searchTerms = extractSearchTerms(searchQuery);
    var usePlain = Boolean(plainModeMap[msg.id]) || !msg.html_body;

    if (!usePlain && msg.html_body) {
      var blockRemote = Boolean(prefs.block_remote_images && !revealImagesMap[msg.id]);
      var isDark = document.documentElement.getAttribute("data-theme") === "dark";
      var accentHex = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim();
      var built = buildEmailSrcdoc(msg.html_body, {
        blockRemote: blockRemote,
        isDark: isDark,
        accent: accentHex,
        searchTerms: searchTerms
      });

      var wrapFrame = el("div", "reader-iframe-wrap");
      var frame = document.createElement("iframe");
      frame.className = "reader-iframe";
      frame.sandbox = "allow-same-origin allow-popups allow-popups-to-escape-sandbox";
      frame.referrerPolicy = "no-referrer";
      mountAutoSizeIframe(frame, wrapFrame);

      if (built.blocked) {
        var pBar = el("div", "privacy-banner");
        var pLeft = el("div", "privacy-left");
        pLeft.appendChild(el("span", "ico-slot")).appendChild(svgIcon("shield", 14));
        pLeft.appendChild(el("span", "", "Gambar eksternal diblokir untuk melindungi privasi Anda."));
        pBar.appendChild(pLeft);
        var showImgBtn = el("button", "btn btn-quiet btn-xs", "Tampilkan gambar");
        showImgBtn.type = "button";
        showImgBtn.addEventListener("click", function () {
          revealImagesMap[msg.id] = true;
          var rebuilt = buildEmailSrcdoc(msg.html_body, {
            blockRemote: false,
            isDark: isDark,
            accent: accentHex,
            searchTerms: searchTerms
          });
          frame.srcdoc = rebuilt.srcdoc;
          pBar.hidden = true;
        });
        pBar.appendChild(showImgBtn);
        container.appendChild(pBar);
      }

      frame.srcdoc = built.srcdoc;
      wrapFrame.appendChild(frame);
      container.appendChild(wrapFrame);
    } else {
      var pre = el("pre", "reader-plain" + (activeThread.length > 1 ? " plain-in-card" : ""));
      appendHighlightedText(pre, msg.text_body || "(Isi pesan kosong)", searchTerms);
      container.appendChild(pre);
    }
  }

  function renderReader() {
    clearIframeListeners();
    var readerView = document.getElementById("reader-view");
    var inlineCmp = document.getElementById("inline-compose");
    var pinnedHead = document.getElementById("reader-pinned-head");
    var wrap = document.getElementById("reader-content");
    var ws = document.getElementById("workspace");

    inlineCmp.hidden = !composeOpen;
    inlineCmp.classList.toggle("compose-popout", Boolean(composeOpen && composePopout));
    readerView.hidden = Boolean(composeOpen && !composePopout);

    pinnedHead.replaceChildren();
    pinnedHead.hidden = true;
    wrap.replaceChildren();

    if (composeOpen) {
      ws.classList.add("reading");
      updateToolbarAndBulkState();
      return;
    }

    if (!activeMessage || !activeThread.length) {
      ws.classList.remove("reading");
      var sel = selectedEntries();
      if (sel.length > 1) {
        var box = el("div", "empty-state");
        box.appendChild(el("div", "empty-title", sel.length + " pesan dipilih"));
        box.appendChild(el("div", "", "Pilih aksi cepat di bawah atau klik satu email untuk membacanya"));
        var actRow = el("div", "empty-actions");
        var mkQuick = function (cls, label, bulkAct) {
          var b = el("button", cls, label);
          b.type = "button";
          b.addEventListener("click", function () { runBulkOnEntries(sel, bulkAct); });
          return b;
        };
        actRow.appendChild(mkQuick("btn btn-quiet btn-sm", "Tandai dibaca", "read"));
        actRow.appendChild(mkQuick("btn btn-quiet btn-sm", "Arsipkan", "archive"));
        actRow.appendChild(mkQuick("btn btn-danger btn-sm", isTrashOrJunkFolder() ? "Hapus Permanen" : "Hapus", isTrashOrJunkFolder() ? "delete" : "trash"));
        var clr = el("button", "btn btn-quiet btn-sm", "Batal pilih");
        clr.type = "button";
        clr.addEventListener("click", function () { selectedMap = {}; renderMessagesList(); renderReader(); });
        actRow.appendChild(clr);
        box.appendChild(actRow);
        wrap.appendChild(box);
      } else {
        renderEmpty(wrap, "Pilih email untuk dibaca", "Gunakan kotak masuk terpadu atau pilih folder akun di sebelah kiri");
      }
      updateToolbarAndBulkState();
      return;
    }

    ws.classList.add("reading");
    var searchTerms = extractSearchTerms(searchQuery);

    // Pinned thread subject bar (MailCraft reading.rs PINNED_PANE parity)
    var head = el("div", "thread-header");
    var left = el("div", "");
    var subjH2 = el("h2", "reader-subject");
    appendHighlightedText(subjH2, activeMessage.subject, searchTerms);
    left.appendChild(subjH2);

    var badges = el("div", "thread-meta-badges");
    if (activeThread.length > 1) {
      badges.appendChild(el("span", "thread-badge", activeThread.length + " pesan dalam percakapan"));
    }
    (activeMessage.categories || []).forEach(function (slug) {
      var cat = (prefs.categories || []).find(function (c) { return c.slug === slug; });
      var pill = el("span", "cat-pill", cat ? cat.label : slug);
      pill.style.backgroundColor = cat ? cat.color : "#0078D4";
      badges.appendChild(pill);
    });
    if (badges.childNodes.length) left.appendChild(badges);
    head.appendChild(left);
    pinnedHead.appendChild(head);
    pinnedHead.hidden = false;

    if (activeThread.length === 1) {
      // Seamless Single Message View (sender row pinned in #reader-pinned-head, full-height body below)
      var singleMsg = activeThread[0];
      var sRow = el("div", "msg-head-row");
      var sWrap = el("div", "msg-card-sender-wrap");
      var from0 = (singleMsg.from && singleMsg.from[0]) || { name: "", email: "" };
      var av = renderSenderAvatar(from0, from0.email || singleMsg.subject);
      sWrap.appendChild(av);
      var meta = el("div", "msg-card-meta");
      meta.appendChild(el("div", "msg-card-from", formatAddrs(singleMsg.from)));
      var toText = "Kepada: " + formatAddrs(singleMsg.to) + (singleMsg.cc && singleMsg.cc.length ? (" · Cc: " + formatAddrs(singleMsg.cc)) : "");
      meta.appendChild(el("div", "msg-card-to", toText));
      sWrap.appendChild(meta);
      sRow.appendChild(sWrap);

      var rawBox = el("pre", "raw-headers-box");
      rawBox.hidden = true;
      rawBox.textContent = (singleMsg.headers || []).map(function (kv) { return kv[0] + ": " + kv[1]; }).join("\n") || "(Header mentah tidak tersedia)";

      sRow.appendChild(renderMessageActionButtons(singleMsg, rawBox, null));
      pinnedHead.appendChild(sRow);

      appendMessageAttachmentsAndBody(wrap, singleMsg, rawBox);
    } else {
      // Conversation Thread View (cards with expand/collapse + auto-sizing iframes)
      activeThread.forEach(function (msg, idx) {
        var isLast = idx === activeThread.length - 1;
        var card = el("article", "msg-card" + (isLast ? "" : " collapsed"));
        var cardHead = el("div", "msg-card-head");

        var sWrap = el("div", "msg-card-sender-wrap");
        var from0 = (msg.from && msg.from[0]) || { name: "", email: "" };
        var av = renderSenderAvatar(from0, from0.email || msg.subject);
        sWrap.appendChild(av);
        var meta = el("div", "msg-card-meta");
        meta.appendChild(el("div", "msg-card-from", formatAddrs(msg.from)));
        var toText = "Kepada: " + formatAddrs(msg.to) + (msg.cc && msg.cc.length ? (" · Cc: " + formatAddrs(msg.cc)) : "");
        meta.appendChild(el("div", "msg-card-to", toText));
        sWrap.appendChild(meta);
        cardHead.appendChild(sWrap);

        var cardBody = el("div", "msg-card-body");
        cardBody.hidden = !isLast;
        var rawBox = el("pre", "raw-headers-box");
        rawBox.hidden = true;
        rawBox.textContent = (msg.headers || []).map(function (kv) { return kv[0] + ": " + kv[1]; }).join("\n") || "(Header mentah tidak tersedia)";

        var ensureExpanded = function () {
          if (cardBody.hidden) {
            cardBody.hidden = false;
            card.classList.remove("collapsed");
            var fWrap = cardBody.querySelector(".reader-iframe-wrap");
            if (fWrap && fWrap._syncHeight) setTimeout(fWrap._syncHeight, 40);
          }
        };

        cardHead.appendChild(renderMessageActionButtons(msg, rawBox, ensureExpanded));
        card.appendChild(cardHead);

        cardHead.addEventListener("click", function () {
          cardBody.hidden = !cardBody.hidden;
          card.classList.toggle("collapsed", cardBody.hidden);
          if (!cardBody.hidden) {
            var fWrap = cardBody.querySelector(".reader-iframe-wrap");
            if (fWrap && fWrap._syncHeight) setTimeout(fWrap._syncHeight, 40);
          }
        });

        appendMessageAttachmentsAndBody(cardBody, msg, rawBox);
        card.appendChild(cardBody);
        wrap.appendChild(card);
      });
    }

    updateToolbarAndBulkState();
  }

  function openConversation(accountId, summary) {
    activeMessageAccountId = accountId;
    var endpoint = (prefs.conversation_view && summary.thread_id && summary.thread_count > 1)
      ? ("/api/v1/mercury/accounts/" + accountId + "/threads/" + encodeURIComponent(summary.thread_id))
      : ("/api/v1/mercury/accounts/" + accountId + "/messages/" + encodeURIComponent(summary.id));

    document.getElementById("reader-pinned-head").hidden = true;
    renderLoading(document.getElementById("reader-content"), "Membuka email…");
    apiFetch(endpoint).then(function (data) {
      if (Array.isArray(data.messages) && data.messages.length) {
        activeThread = data.messages;
        activeMessage = data.messages[data.messages.length - 1];
      } else if (data.message) {
        activeThread = [data.message];
        activeMessage = data.message;
      } else {
        activeThread = [];
        activeMessage = null;
      }
      renderReader();
      renderMessagesList();

      var unreadIds = activeThread.filter(function (m) { return m.unread; }).map(function (m) { return m.id; });
      if (unreadIds.length) {
        apiFetch("/api/v1/mercury/accounts/" + accountId + "/messages/bulk", {
          method: "POST",
          headers: { "content-type": "application/json" },
          body: JSON.stringify({ ids: unreadIds, action: "read" })
        }).then(function () {
          unreadIds.forEach(function (eid) {
            var row = messages.find(function (m) { return m.id === eid; });
            if (row) row.unread = false;
          });
          activeThread.forEach(function (m) { m.unread = false; });
          renderMessagesList();
          renderAccountsSummaryOnly();
        }).catch(function () {});
      }
    }).catch(function (err) {
      renderEmpty(document.getElementById("reader-content"), "Gagal membuka email", err.message);
    });
  }

  function renderAccountsSummaryOnly() {
    apiFetch("/api/v1/mercury/accounts").then(function (data) {
      accounts = Array.isArray(data.accounts) ? data.accounts : [];
      renderAccountsTree();
    }).catch(function () {});
  }

  function currentSortString() {
    return sortField + "_" + sortDir;
  }

  function loadMessages(append, opts) {
    var silent = Boolean(opts && opts.silent);
    if (!accounts.length) {
      messages = [];
      totalMessages = 0;
      renderMessagesList();
      renderReader();
      return Promise.resolve();
    }
    var pos = append ? messages.length : 0;
    if (!append && !silent) {
      selectedMap = {};
      lastCheckedIndex = -1;
      renderLoading(document.getElementById("messages-list"), "Memuat email…");
    }
    if (!silent) setSyncStatus("Menyinkronkan…");

    var url;
    var qs = [];
    if (searchQuery) qs.push("q=" + encodeURIComponent(searchQuery));
    if (quickFilter) qs.push("filter=" + encodeURIComponent(quickFilter));
    qs.push("sort=" + encodeURIComponent(currentSortString()));
    qs.push("threaded=" + (prefs.conversation_view ? "true" : "false"));

    var useUnified = mode === "unified" || (searchQuery && searchScope === "unified");
    if (useUnified) {
      qs.push("limit=80");
      url = "/api/v1/mercury/unified/inbox?" + qs.join("&");
    } else {
      if (!activeAccountId) return Promise.resolve();
      if (activeMailboxId) qs.push("mailbox_id=" + encodeURIComponent(activeMailboxId));
      qs.push("position=" + pos);
      qs.push("limit=50");
      url = "/api/v1/mercury/accounts/" + activeAccountId + "/messages?" + qs.join("&");
    }

    return apiFetch(url).then(function (data) {
      var list = Array.isArray(data.messages) ? data.messages : [];
      messages = append ? messages.concat(list) : list;
      totalMessages = data.total || messages.length;
      currentPosition = data.position || 0;
      setSyncStatus("Terbaru " + new Date().toLocaleTimeString("id-ID", { hour: "2-digit", minute: "2-digit" }));
      renderMessagesList();
    }).catch(function (err) {
      if (!silent) {
        setSyncStatus("Galat sinkron");
        if (!append) {
          renderEmpty(document.getElementById("messages-list"), "Gagal memuat email", err.message);
        }
      }
    });
  }

  function selectUnifiedInbox() {
    mode = "unified";
    activeMailboxId = null;
    activeMessage = null;
    activeThread = [];
    renderAccountsTree();
    renderReader();
    return loadMessages(false);
  }

  function selectAccountFolder(accountId, mailboxId) {
    mode = "account";
    activeAccountId = accountId;
    expandedAccounts[accountId] = true;
    activeMessage = null;
    activeThread = [];
    renderReader();
    return ensureMailboxes(accountId).then(function (mbs) {
      if (mailboxId) {
        activeMailboxId = mailboxId;
      } else {
        var inbox = mbs.find(function (m) { return m.role === "inbox"; }) || mbs[0];
        activeMailboxId = inbox ? inbox.id : null;
      }
      renderAccountsTree();
      return loadMessages(false);
    });
  }

  // Group entries by accountId and run bulk JMAP API + Undo stack
  var INVERSE_KEYWORD_ACTION = {
    read: "unread", unread: "read",
    star: "unstar", unstar: "star",
    pin: "unpin", unpin: "pin",
    categorize: "uncategorize", uncategorize: "categorize"
  };

  function showUndoToast(label, undoPayload) {
    undoStack.push(undoPayload);
    if (undoStack.length > 15) undoStack.shift();
    updateToolbarAndBulkState();

    var toast = document.getElementById("undo-toast");
    document.getElementById("undo-msg").textContent = label;
    toast.hidden = false;
    clearTimeout(undoTimer);
    undoTimer = setTimeout(function () { toast.hidden = true; }, 6000);
  }

  function runUndo() {
    var item = undoStack.pop();
    document.getElementById("undo-toast").hidden = true;
    updateToolbarAndBulkState();
    if (!item || !item.batches || !item.batches.length) return;
    setSyncStatus("Mengurungkan…");
    Promise.all(item.batches.map(function (b) {
      return apiFetch("/api/v1/mercury/accounts/" + b.accountId + "/messages/bulk", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(b.payload)
      });
    })).then(function () {
      return reloadAfterMutation();
    });
  }

  document.getElementById("undo-btn").addEventListener("click", runUndo);
  document.getElementById("rib-undo-btn").addEventListener("click", runUndo);
  document.getElementById("undo-dismiss").addEventListener("click", function () {
    document.getElementById("undo-toast").hidden = true;
  });

  function reloadAfterMutation() {
    if (mode === "account" && activeAccountId) {
      delete mailboxesByAccount[activeAccountId];
      return ensureMailboxes(activeAccountId).then(function () {
        renderAccountsSummaryOnly();
        return loadMessages(false);
      });
    }
    Object.keys(mailboxesByAccount).forEach(function (k) { delete mailboxesByAccount[k]; });
    renderAccountsSummaryOnly();
    return loadMessages(false);
  }

  function executeBulkGrouped(entries, action, extra) {
    if (!entries.length) return Promise.resolve();
    var byAcct = {};
    entries.forEach(function (e) {
      var aid = String(e.accountId || activeAccountId);
      if (!byAcct[aid]) byAcct[aid] = [];
      byAcct[aid].push(e.id);
    });
    setSyncStatus("Memproses " + entries.length + " email…");
    var undoBatches = [];
    var isRemovalAction = action === "trash" || action === "archive" || action === "junk" || action === "move" || action === "delete";
    var removedActive = isRemovalAction && activeMessage && entries.some(function (e) { return e.id === activeMessage.id; });
    var nextCandidateId = null;
    var nextFallbackIdx = -1;
    if (removedActive) {
      var removedIds = {};
      entries.forEach(function (e) { removedIds[e.id] = true; });
      var curIdx = messages.findIndex(function (m) { return m.id === activeMessage.id; });
      if (curIdx >= 0) {
        nextFallbackIdx = curIdx;
        for (var i = curIdx + 1; i < messages.length; i++) {
          if (!removedIds[messages[i].id]) { nextCandidateId = messages[i].id; break; }
        }
        if (!nextCandidateId) {
          for (var j = curIdx - 1; j >= 0; j--) {
            if (!removedIds[messages[j].id]) { nextCandidateId = messages[j].id; break; }
          }
        }
      }
    }

    return Promise.all(Object.keys(byAcct).map(function (aid) {
      var body = Object.assign({ ids: byAcct[aid], action: action }, extra || {});
      return apiFetch("/api/v1/mercury/accounts/" + aid + "/messages/bulk", {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(body)
      }).then(function (res) {
        if (INVERSE_KEYWORD_ACTION[action]) {
          undoBatches.push({
            accountId: aid,
            payload: Object.assign({ ids: byAcct[aid], action: INVERSE_KEYWORD_ACTION[action] }, extra || {})
          });
        } else if (res.previous_mailboxes && Object.keys(res.previous_mailboxes).length) {
          undoBatches.push({
            accountId: aid,
            payload: {
              ids: Object.keys(res.previous_mailboxes),
              action: "restore_mailboxes",
              restore_map: res.previous_mailboxes
            }
          });
        }
      });
    })).then(function () {
      if (undoBatches.length) {
        var actionLbl = action === "copy" ? "disalin" : action;
        showUndoToast(entries.length + " email diperbarui (" + actionLbl + ")", { batches: undoBatches });
      }
      return reloadAfterMutation().then(function () {
        if (removedActive) {
          var nextMsg = nextCandidateId ? messages.find(function (m) { return m.id === nextCandidateId; }) : null;
          if (!nextMsg && nextFallbackIdx >= 0 && messages.length) {
            nextMsg = messages[Math.min(nextFallbackIdx, messages.length - 1)];
          }
          if (nextMsg) {
            openConversation(nextMsg.account_id || activeAccountId, nextMsg);
          } else {
            activeMessage = null;
            activeThread = [];
            renderReader();
          }
        }
      });
    });
  }

  function runBulkOnEntries(entries, action, extra) {
    if (!entries.length) return;
    if (action === "delete") {
      openConfirm(
        "Hapus permanen " + entries.length + " email?",
        "Email yang dihapus permanen dari Sampah/Spam tidak dapat dikembalikan lagi.",
        "Hapus Permanen",
        function () { executeBulkGrouped(entries, "delete", extra); }
      );
      return;
    }
    executeBulkGrouped(entries, action, extra);
  }

  // Ribbon + Bulk bar bindings
  document.getElementById("select-all-chk").addEventListener("change", function (ev) {
    var check = ev.target.checked;
    messages.forEach(function (m) {
      if (check) {
        selectedMap[m.id] = {
          accountId: m.account_id || activeAccountId,
          mailboxIds: m.mailbox_ids || [],
          subject: m.subject
        };
      } else {
        delete selectedMap[m.id];
      }
    });
    renderMessagesList();
    if (!activeMessage) renderReader();
  });

  document.getElementById("bulk-clear-btn").addEventListener("click", function () {
    selectedMap = {};
    renderMessagesList();
    if (!activeMessage) renderReader();
  });

  document.querySelectorAll("#bulk-bar [data-bulk]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      runBulkOnEntries(selectedEntries(), btn.dataset.bulk);
    });
  });

  document.getElementById("rib-delete-btn").addEventListener("click", function () {
    runBulkOnEntries(targetEntriesForRibbon(), isTrashOrJunkFolder() ? "delete" : "trash");
  });
  document.getElementById("rib-archive-btn").addEventListener("click", function () {
    runBulkOnEntries(targetEntriesForRibbon(), "archive");
  });
  document.getElementById("rib-junk-btn").addEventListener("click", function () {
    runBulkOnEntries(targetEntriesForRibbon(), "junk");
  });
  document.getElementById("rib-read-btn").addEventListener("click", function () {
    var targets = targetEntriesForRibbon();
    var act = (activeMessage && !activeMessage.unread) ? "unread" : "read";
    runBulkOnEntries(targets, act);
  });
  document.getElementById("rib-star-btn").addEventListener("click", function () {
    var act = (activeMessage && activeMessage.flagged) ? "unstar" : "star";
    runBulkOnEntries(targetEntriesForRibbon(), act);
  });
  document.getElementById("rib-pin-btn").addEventListener("click", function () {
    var act = (activeMessage && activeMessage.pinned) ? "unpin" : "pin";
    runBulkOnEntries(targetEntriesForRibbon(), act);
  });

  function bindFolderActionMenu(btnId, menuId, action) {
    document.getElementById(btnId).addEventListener("click", function (ev) {
      ev.stopPropagation();
      var menu = document.getElementById(menuId);
      var wasHidden = menu.hidden;
      clearPopoverMenus();
      if (!wasHidden) return;
      var targets = targetEntriesForRibbon();
      if (!targets.length) return;
      var acctId = targets[0].accountId;
      ensureMailboxes(acctId).then(function (mbs) {
        menu.replaceChildren();
        mbs.forEach(function (m) {
          var b = el("button", "menu-item");
          b.type = "button";
          b.appendChild(el("span", "ico-slot")).appendChild(svgIcon(roleIconName(m.role), 14));
          b.appendChild(el("span", "", m.name));
          b.addEventListener("click", function () {
            menu.hidden = true;
            runBulkOnEntries(targets, action, { mailbox_id: m.id });
          });
          menu.appendChild(b);
        });
        menu.hidden = false;
      });
    });
  }
  bindFolderActionMenu("rib-move-btn", "rib-move-menu", "move");
  bindFolderActionMenu("rib-copy-btn", "rib-copy-menu", "copy");

  document.getElementById("rib-cat-btn").addEventListener("click", function (ev) {
    ev.stopPropagation();
    var menu = document.getElementById("rib-cat-menu");
    var wasHidden = menu.hidden;
    clearPopoverMenus();
    if (!wasHidden) return;
    var targets = targetEntriesForRibbon();
    if (!targets.length) return;
    menu.replaceChildren();
    (prefs.categories || []).forEach(function (c) {
      var hasIt = activeMessage && Array.isArray(activeMessage.categories) && activeMessage.categories.indexOf(c.slug) !== -1;
      var item = el("button", "menu-item");
      item.type = "button";
      var dot = el("span", "cat-dot");
      dot.style.backgroundColor = c.color;
      item.appendChild(dot);
      item.appendChild(el("span", "", (hasIt ? "✓ Hapus: " : "Pasang: ") + c.label));
      item.addEventListener("click", function () {
        menu.hidden = true;
        runBulkOnEntries(targets, hasIt ? "uncategorize" : "categorize", { category: c.slug });
      });
      menu.appendChild(item);
    });
    menu.hidden = false;
  });

  document.getElementById("rib-more-btn").addEventListener("click", function (ev) {
    ev.stopPropagation();
    var menu = document.getElementById("rib-more-menu");
    var wasHidden = menu.hidden;
    clearPopoverMenus();
    renderMoreMenuItems();
    menu.hidden = !wasHidden;
    document.getElementById("rib-more-btn").setAttribute("aria-expanded", String(wasHidden));
  });
  document.getElementById("more-density-comfy").addEventListener("click", function () {
    prefs.density = "comfortable";
    clearPopoverMenus();
    applyPrefsUI();
    void savePrefsSilent();
  });
  document.getElementById("more-density-compact").addEventListener("click", function () {
    prefs.density = "compact";
    clearPopoverMenus();
    applyPrefsUI();
    void savePrefsSilent();
  });
  document.getElementById("more-toggle-preview").addEventListener("click", function () {
    prefs.show_preview = prefs.show_preview === false;
    clearPopoverMenus();
    applyPrefsUI();
    void savePrefsSilent();
  });

  document.getElementById("rib-print-btn").addEventListener("click", printActiveThread);
  document.getElementById("rib-thread-btn").addEventListener("click", function () {
    prefs.conversation_view = !prefs.conversation_view;
    void savePrefsSilent();
    applyPrefsUI();
    loadMessages(false);
  });

  document.getElementById("maint-mark-read").addEventListener("click", function () {
    clearPopoverMenus();
    if (!activeAccountId || !activeMailboxId) return;
    apiFetch("/api/v1/mercury/accounts/" + activeAccountId + "/mailboxes/" + encodeURIComponent(activeMailboxId) + "/mark-read", {
      method: "POST"
    }).then(function () { return reloadAfterMutation(); });
  });
  document.getElementById("maint-empty-trash").addEventListener("click", function () {
    clearPopoverMenus();
    if (!activeAccountId || !activeMailboxId) return;
    openConfirm("Kosongkan seluruh isi folder ini?", "Semua pesan di dalam folder ini akan dihapus permanen selamanya.", "Kosongkan Sekarang", function () {
      apiFetch("/api/v1/mercury/accounts/" + activeAccountId + "/mailboxes/" + encodeURIComponent(activeMailboxId) + "/empty", {
        method: "POST"
      }).then(function () {
        activeMessage = null;
        activeThread = [];
        renderReader();
        return reloadAfterMutation();
      });
    });
  });

  // Underlined MailCraft Filters, Sort + Direction, Search, Refresh, Load More
  document.querySelectorAll(".ftab").forEach(function (btn) {
    btn.addEventListener("click", function () {
      document.querySelectorAll(".ftab").forEach(function (b) { b.classList.remove("active"); });
      btn.classList.add("active");
      quickFilter = btn.dataset.filter || "";
      loadMessages(false);
    });
  });
  document.getElementById("sort-field").addEventListener("change", function (ev) {
    sortField = ev.target.value;
    sortDir = (sortField === "received" || sortField === "size") ? "desc" : "asc";
    updateToolbarAndBulkState();
    loadMessages(false);
  });
  document.getElementById("sort-dir-btn").addEventListener("click", function () {
    sortDir = sortDir === "desc" ? "asc" : "desc";
    updateToolbarAndBulkState();
    loadMessages(false);
  });
  document.getElementById("load-more-btn").addEventListener("click", function () { loadMessages(true); });
  document.getElementById("unified-inbox-btn").addEventListener("click", function () {
    closeFolderDrawer();
    selectUnifiedInbox();
  });
  document.getElementById("refresh-btn").addEventListener("click", loadAccounts);

  var sInput = document.getElementById("search-input");
  var sClear = document.getElementById("search-clear");
  document.getElementById("search-scope").addEventListener("change", function (ev) {
    searchScope = ev.target.value;
    if (searchQuery) loadMessages(false);
  });
  document.getElementById("search-form").addEventListener("submit", function (e) {
    e.preventDefault();
    clearPopoverMenus();
    searchQuery = sInput.value.trim();
    sClear.hidden = !searchQuery;
    loadMessages(false);
  });
  sClear.addEventListener("click", function () {
    sInput.value = "";
    searchQuery = "";
    sClear.hidden = true;
    loadMessages(false);
  });
  document.getElementById("search-help-btn").addEventListener("click", function (ev) {
    ev.stopPropagation();
    var h = document.getElementById("search-hints");
    var wasHidden = h.hidden;
    clearPopoverMenus();
    h.hidden = !wasHidden;
  });
  document.addEventListener("click", clearPopoverMenus);

  // Mobile drawers & back
  function closeFolderDrawer() {
    document.getElementById("folder-pane").classList.remove("open");
    document.getElementById("drawer-backdrop").hidden = true;
  }
  document.getElementById("toggle-folders-btn").addEventListener("click", function () {
    document.getElementById("folder-pane").classList.add("open");
    document.getElementById("drawer-backdrop").hidden = false;
  });
  document.getElementById("drawer-backdrop").addEventListener("click", closeFolderDrawer);
  document.getElementById("reader-back-btn").addEventListener("click", function () {
    if (composeOpen) closeComposer();
    activeMessage = null;
    activeThread = [];
    renderReader();
  });

  // Inline / Pop-out MailCraft Composer with Recipient Chips & Rich Draft Restore
  function fillComposerFromSelect(selectedAcctId) {
    var sel = document.getElementById("cmp-from");
    sel.replaceChildren();
    accounts.forEach(function (a) {
      var opt = document.createElement("option");
      opt.value = String(a.id);
      opt.textContent = a.display_name ? (a.display_name + " <" + a.email + ">") : a.email;
      if (String(a.id) === String(selectedAcctId)) opt.selected = true;
      sel.appendChild(opt);
    });
  }

  function renderChipField(fieldKey, boxId, inputId) {
    var box = document.getElementById(boxId);
    var input = document.getElementById(inputId);
    Array.prototype.slice.call(box.querySelectorAll(".addr-chip")).forEach(function (n) { n.remove(); });
    (composeState[fieldKey] || []).forEach(function (email, idx) {
      var valid = /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(email);
      var chip = el("span", "addr-chip" + (valid ? "" : " invalid"));
      chip.appendChild(el("span", "", email));
      var rm = el("button", "addr-chip-del", "×");
      rm.type = "button";
      rm.setAttribute("aria-label", "Hapus " + email);
      rm.addEventListener("click", function () {
        composeState[fieldKey].splice(idx, 1);
        renderChipField(fieldKey, boxId, inputId);
      });
      chip.appendChild(rm);
      box.insertBefore(chip, input);
    });
  }

  function addChipsFromString(fieldKey, raw, boxId, inputId) {
    var added = false;
    String(raw || "").split(/[,;\n]+/).forEach(function (part) {
      var trimmed = part.trim().replace(/^<|>$/g, "");
      var angle = trimmed.match(/<([^>]+)>/);
      if (angle) trimmed = angle[1].trim();
      if (trimmed && composeState[fieldKey].indexOf(trimmed) === -1) {
        composeState[fieldKey].push(trimmed);
        added = true;
      }
    });
    if (added) renderChipField(fieldKey, boxId, inputId);
  }

  function bindChipInput(fieldKey, boxId, inputId) {
    var box = document.getElementById(boxId);
    var input = document.getElementById(inputId);
    box.addEventListener("click", function () { input.focus(); });
    input.addEventListener("keydown", function (ev) {
      if (ev.key === "Enter" || ev.key === "," || ev.key === ";" || ev.key === "Tab") {
        var val = input.value.trim();
        if (val) {
          ev.preventDefault();
          addChipsFromString(fieldKey, val, boxId, inputId);
          input.value = "";
        }
      } else if (ev.key === "Backspace" && !input.value && composeState[fieldKey].length) {
        composeState[fieldKey].pop();
        renderChipField(fieldKey, boxId, inputId);
      }
    });
    input.addEventListener("blur", function () {
      var val = input.value.trim();
      if (val) {
        addChipsFromString(fieldKey, val, boxId, inputId);
        input.value = "";
      }
    });
  }

  bindChipInput("to", "cmp-to-chips", "cmp-to");
  bindChipInput("cc", "cmp-cc-chips", "cmp-cc");
  bindChipInput("bcc", "cmp-bcc-chips", "cmp-bcc");

  function renderComposerAttachments() {
    var box = document.getElementById("cmp-attachments");
    box.replaceChildren();
    if (!composeState.attachments.length) {
      box.hidden = true;
      return;
    }
    box.hidden = false;
    composeState.attachments.forEach(function (att, idx) {
      var chip = el("span", "cmp-att-chip");
      chip.appendChild(el("span", "ico-slot")).appendChild(svgIcon("paperclip", 12));
      chip.appendChild(el("span", "", att.name));
      var rm = el("button", "cmp-att-del", "×");
      rm.type = "button";
      rm.addEventListener("click", function () {
        composeState.attachments.splice(idx, 1);
        renderComposerAttachments();
      });
      chip.appendChild(rm);
      box.appendChild(chip);
    });
  }

  function appendPlainTextLines(editor, text) {
    String(text || "").split("\n").forEach(function (line, i) {
      if (i > 0) editor.appendChild(document.createElement("br"));
      editor.appendChild(document.createTextNode(line));
    });
  }

  function sanitizeSignatureHtml(rawHtml) {
    var parser = new DOMParser();
    var parsed = parser.parseFromString(String(rawHtml || ""), "text/html");
    parsed.querySelectorAll("script, noscript, iframe, frame, frameset, object, embed, applet, meta, style, link, form, input, button").forEach(function (n) { n.remove(); });
    var imgCount = 0;
    parsed.querySelectorAll("*").forEach(function (n) {
      Array.prototype.slice.call(n.attributes).forEach(function (a) {
        var name = a.name.toLowerCase();
        var val = a.value || "";
        if (name.indexOf("on") === 0) {
          n.removeAttribute(a.name);
          return;
        }
        if ((name === "href" || name === "src" || name === "xlink:href" || name === "formaction") && /^\s*javascript:/i.test(val)) {
          n.removeAttribute(a.name);
        }
      });
      if (n.tagName.toUpperCase() === "IMG") {
        var src = (n.getAttribute("src") || "").trim();
        var safeData = /^data:image\/(png|jpeg|gif|webp);base64,[a-z0-9+/=\s]+$/i.test(src);
        if (!safeData || imgCount >= 4) {
          n.remove();
        } else {
          imgCount++;
          n.removeAttribute("srcset");
        }
      }
    });
    return parsed.body ? parsed.body.innerHTML : "";
  }

  function populateSanitizedEditorHtml(editor, rawHtml) {
    var parser = new DOMParser();
    var parsed = parser.parseFromString(String(rawHtml || ""), "text/html");
    parsed.querySelectorAll("script, iframe, object, embed, meta, style, link").forEach(function (n) { n.remove(); });
    parsed.querySelectorAll("*").forEach(function (n) {
      Array.prototype.slice.call(n.attributes).forEach(function (a) {
        var name = a.name.toLowerCase();
        var val = a.value || "";
        if (name.indexOf("on") === 0) n.removeAttribute(a.name);
        if ((name === "href" || name === "src") && /^\s*javascript:/i.test(val)) {
          n.removeAttribute(a.name);
        }
      });
      if (n.tagName.toUpperCase() === "IMG") {
        var src = (n.getAttribute("src") || "").trim();
        var okData = /^data:image\/(png|jpeg|gif|webp);base64,[a-z0-9+/=\s]+$/i.test(src);
        var okHttp = /^https?:\/\//i.test(src);
        if (!okData && !okHttp) n.remove();
      }
    });
    while (parsed.body && parsed.body.firstChild) {
      editor.appendChild(document.importNode(parsed.body.firstChild, true));
    }
  }

  function closeComposer() {
    composeOpen = false;
    composePopout = false;
    renderReader();
  }

  function openComposeModal(prefill) {
    if (!accounts.length) { openAddAccountModal(); return; }
    var aid = (prefill && prefill.accountId) || activeAccountId || accounts[0].id;
    fillComposerFromSelect(aid);
    document.getElementById("compose-err").hidden = true;
    document.getElementById("compose-draft-status").textContent = "";
    document.getElementById("compose-title").textContent = (prefill && prefill.title) || "Email Baru";

    composeState.to = [];
    composeState.cc = [];
    composeState.bcc = [];
    document.getElementById("cmp-to").value = "";
    document.getElementById("cmp-cc").value = "";
    document.getElementById("cmp-bcc").value = "";
    addChipsFromString("to", (prefill && prefill.to) || "", "cmp-to-chips", "cmp-to");
    addChipsFromString("cc", (prefill && prefill.cc) || "", "cmp-cc-chips", "cmp-cc");
    addChipsFromString("bcc", (prefill && prefill.bcc) || "", "cmp-bcc-chips", "cmp-bcc");
    renderChipField("to", "cmp-to-chips", "cmp-to");
    renderChipField("cc", "cmp-cc-chips", "cmp-cc");
    renderChipField("bcc", "cmp-bcc-chips", "cmp-bcc");

    var showCcBcc = Boolean(composeState.cc.length || composeState.bcc.length);
    document.querySelectorAll(".cc-bcc-row").forEach(function (n) { n.hidden = !showCcBcc; });
    document.getElementById("cmp-subject").value = (prefill && prefill.subject) || "";

    composeState.inReplyTo = (prefill && prefill.inReplyTo) || null;
    composeState.references = (prefill && prefill.references) || null;
    composeState.draftId = (prefill && prefill.draftId) || null;
    composeState.attachments = Array.isArray(prefill && prefill.attachments)
      ? prefill.attachments.slice()
      : [];
    renderComposerAttachments();

    var editor = document.getElementById("cmp-editor");
    editor.replaceChildren();

    // Leave clean typing room above signature, and keep signature above quoted text (#2960, #2516)
    var sig = prefs.signatures && prefs.signatures[String(aid)];
    var quoteText = (prefill && prefill.quoteText) || "";
    if (prefill && prefill.htmlBody) {
      populateSanitizedEditorHtml(editor, prefill.htmlBody);
    } else if (prefill && prefill.draftText) {
      appendPlainTextLines(editor, prefill.draftText);
    } else {
      var topLine = document.createElement("div");
      topLine.appendChild(document.createElement("br"));
      editor.appendChild(topLine);
      if (sig && sig.enabled && (sig.html || sig.text)) {
        var sigWrap = el("div", "mercury-sig");
        var sigHtml = sig.html ? sanitizeSignatureHtml(sig.html) : "";
        if (sigHtml) {
          appendPlainTextLines(sigWrap, "-- ");
          sigWrap.appendChild(document.createElement("br"));
          populateSanitizedEditorHtml(sigWrap, sigHtml);
        } else {
          appendPlainTextLines(sigWrap, "-- \n" + sig.text);
        }
        editor.appendChild(sigWrap);
      }
      if (quoteText) {
        editor.appendChild(document.createElement("br"));
        var bq = document.createElement("blockquote");
        appendPlainTextLines(bq, quoteText);
        editor.appendChild(bq);
      }
    }

    composeOpen = true;
    composePopout = false;
    applyLightComposeUI();
    renderReader();
    setTimeout(function () {
      if (composeState.to.length) editor.focus();
      else document.getElementById("cmp-to").focus();
    }, 20);
  }

  function openComposeFromDraft(acctId, msg) {
    openComposeModal({
      title: "Edit Draf",
      accountId: acctId,
      to: (msg.to || []).map(function (x) { return x.email; }).join(", "),
      cc: (msg.cc || []).map(function (x) { return x.email; }).join(", "),
      bcc: (msg.bcc || []).map(function (x) { return x.email; }).join(", "),
      subject: msg.subject === "(Tanpa subjek)" ? "" : msg.subject,
      htmlBody: msg.html_body || "",
      draftText: msg.text_body || "",
      draftId: msg.id,
      attachments: (msg.attachments || []).map(function (a) {
        return { blob_id: a.blob_id, name: a.name, mime_type: a.mime_type, size: a.size };
      })
    });
  }

  function replyToMessage(msg, all) {
    var acct = accounts.find(function (a) { return a.id === activeMessageAccountId; });
    var myEmail = acct ? acct.email.toLowerCase() : "";
    var replyTarget = (msg.reply_to && msg.reply_to[0]) || (msg.from && msg.from[0]);
    var toEmail = replyTarget ? replyTarget.email : "";
    var ccList = [];
    if (all) {
      (msg.to || []).concat(msg.cc || []).forEach(function (addr) {
        var low = addr.email.toLowerCase();
        if (low !== myEmail && low !== toEmail.toLowerCase() && ccList.indexOf(addr.email) === -1) {
          ccList.push(addr.email);
        }
      });
    }
    var subj = /^re:/i.test(msg.subject) ? msg.subject : ("Re: " + msg.subject);
    openComposeModal({
      title: all ? "Balas Semua" : "Balas Email",
      accountId: activeMessageAccountId,
      to: toEmail,
      cc: ccList.join(", "),
      subject: subj,
      inReplyTo: msg.message_id || null,
      references: (msg.references || []).concat(msg.message_id || []),
      quoteText: "Pada " + formatShortDate(msg.received_at) + ", " + formatAddrs(msg.from) + " menulis:\n" + (msg.text_body || "")
    });
  }

  function forwardMessage(msg) {
    openComposeModal({
      title: "Teruskan Email",
      accountId: activeMessageAccountId,
      to: "",
      subject: /^fwd:/i.test(msg.subject) ? msg.subject : ("Fwd: " + msg.subject),
      attachments: (msg.attachments || []).map(function (a) {
        return { blob_id: a.blob_id, name: a.name, mime_type: a.mime_type, size: a.size };
      }),
      quoteText: "--- Pesan Diteruskan ---\nDari: " + formatAddrs(msg.from) + "\nSubjek: " + msg.subject + "\n\n" + (msg.text_body || "")
    });
  }

  document.getElementById("compose-btn").addEventListener("click", function () { openComposeModal(); });
  document.getElementById("rib-reply-btn").addEventListener("click", function () { if (activeMessage) replyToMessage(activeMessage, false); });
  document.getElementById("rib-reply-all-btn").addEventListener("click", function () { if (activeMessage) replyToMessage(activeMessage, true); });
  document.getElementById("rib-forward-btn").addEventListener("click", function () { if (activeMessage) forwardMessage(activeMessage); });

  document.getElementById("toggle-cc-bcc").addEventListener("click", function () {
    document.querySelectorAll(".cc-bcc-row").forEach(function (n) { n.hidden = !n.hidden; });
  });
  document.getElementById("compose-popout").addEventListener("click", function () {
    composePopout = !composePopout;
    renderReader();
  });
  document.getElementById("compose-cancel").addEventListener("click", closeComposer);

  document.querySelectorAll(".rte-btn[data-cmd]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      document.getElementById("cmp-editor").focus();
      document.execCommand(btn.dataset.cmd, false, btn.dataset.arg || null);
    });
  });
  document.getElementById("rte-link-btn").addEventListener("click", function () {
    var url = window.prompt("Masukkan URL tautan (https://...):", "https://");
    if (url && /^https?:\/\//i.test(url)) {
      document.getElementById("cmp-editor").focus();
      document.execCommand("createLink", false, url);
    }
  });
  document.getElementById("rte-light-compose-btn").addEventListener("click", function () {
    prefs.light_compose = !prefs.light_compose;
    applyLightComposeUI();
    void savePrefsSilent();
  });

  // Table insertion & cell editing (#2985)
  function activeEditorCell() {
    var editor = document.getElementById("cmp-editor");
    var sel = window.getSelection();
    if (!sel || !sel.rangeCount || !editor) return null;
    var node = sel.anchorNode;
    if (node && node.nodeType === 3) node = node.parentElement;
    var cell = node && node.closest ? node.closest("td, th") : null;
    return (cell && editor.contains(cell)) ? cell : null;
  }
  function syncTableToolbar() {
    var inCell = Boolean(activeEditorCell());
    document.getElementById("rte-table-row-btn").hidden = !inCell;
    document.getElementById("rte-table-col-btn").hidden = !inCell;
  }
  function appendTableRowAfter(row) {
    var tr = document.createElement("tr");
    var count = row.cells ? row.cells.length : 2;
    for (var i = 0; i < count; i++) {
      var td = document.createElement("td");
      td.appendChild(document.createElement("br"));
      tr.appendChild(td);
    }
    row.parentNode.insertBefore(tr, row.nextSibling);
    return tr;
  }
  function focusCellStart(cell) {
    if (!cell) return;
    var range = document.createRange();
    range.setStart(cell, 0);
    range.collapse(true);
    var sel = window.getSelection();
    sel.removeAllRanges();
    sel.addRange(range);
  }
  document.getElementById("rte-table-btn").addEventListener("click", function () {
    var editor = document.getElementById("cmp-editor");
    editor.focus();
    var tbl = document.createElement("table");
    tbl.setAttribute("border", "1");
    tbl.setAttribute("cellpadding", "6");
    tbl.setAttribute("cellspacing", "0");
    tbl.style.borderCollapse = "collapse";
    tbl.style.width = "100%";
    var tbody = document.createElement("tbody");
    for (var r = 0; r < 2; r++) {
      var tr = document.createElement("tr");
      for (var c = 0; c < 2; c++) {
        var td = document.createElement("td");
        td.appendChild(document.createElement("br"));
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    }
    tbl.appendChild(tbody);
    var p = document.createElement("p");
    p.appendChild(document.createElement("br"));
    var sel = window.getSelection();
    if (sel && sel.rangeCount && editor.contains(sel.anchorNode)) {
      var range = sel.getRangeAt(0);
      range.deleteContents();
      range.insertNode(p);
      range.insertNode(tbl);
    } else {
      editor.appendChild(tbl);
      editor.appendChild(p);
    }
    focusCellStart(tbl.querySelector("td"));
    syncTableToolbar();
  });
  document.getElementById("rte-table-row-btn").addEventListener("click", function () {
    var cell = activeEditorCell();
    if (!cell) return;
    var tr = appendTableRowAfter(cell.parentElement);
    focusCellStart(tr.cells[0]);
  });
  document.getElementById("rte-table-col-btn").addEventListener("click", function () {
    var cell = activeEditorCell();
    if (!cell) return;
    var tbl = cell.closest("table");
    if (!tbl) return;
    Array.prototype.forEach.call(tbl.rows, function (row) {
      var td = document.createElement("td");
      td.appendChild(document.createElement("br"));
      row.appendChild(td);
    });
  });
  var cmpEditorEl = document.getElementById("cmp-editor");
  cmpEditorEl.addEventListener("keyup", syncTableToolbar);
  cmpEditorEl.addEventListener("mouseup", syncTableToolbar);
  cmpEditorEl.addEventListener("keydown", function (ev) {
    if (ev.key !== "Tab") return;
    var cell = activeEditorCell();
    if (!cell) return;
    var tbl = cell.closest("table");
    if (!tbl) return;
    var allCells = Array.prototype.slice.call(tbl.querySelectorAll("td, th"));
    var idx = allCells.indexOf(cell);
    if (idx < 0) return;
    ev.preventDefault();
    if (ev.shiftKey) {
      if (idx > 0) focusCellStart(allCells[idx - 1]);
    } else if (idx + 1 < allCells.length) {
      focusCellStart(allCells[idx + 1]);
    } else {
      var newRow = appendTableRowAfter(cell.parentElement);
      focusCellStart(newRow.cells[0]);
    }
  });
  document.addEventListener("selectionchange", function () {
    if (composeOpen) syncTableToolbar();
  });

  document.getElementById("cmp-file-input").addEventListener("change", function (ev) {
    var files = Array.prototype.slice.call(ev.target.files || []);
    var aid = document.getElementById("cmp-from").value;
    var errEl = document.getElementById("compose-err");
    if (!files.length || !aid) return;
    errEl.hidden = true;
    files.forEach(function (file) {
      if (file.size > 24 * 1024 * 1024) {
        errEl.textContent = "Berkas " + file.name + " melebihi batas 24 MB.";
        errEl.hidden = false;
        return;
      }
      document.getElementById("compose-draft-status").textContent = "Mengunggah " + file.name + "…";
      var uploadUrl = "/api/v1/mercury/accounts/" + aid + "/blobs?name=" + encodeURIComponent(file.name) +
        "&type=" + encodeURIComponent(file.type || "application/octet-stream");
      apiFetch(uploadUrl, {
        method: "POST",
        headers: { "content-type": file.type || "application/octet-stream" },
        body: file
      }).then(function (res) {
        if (res.blob) {
          composeState.attachments.push(res.blob);
          renderComposerAttachments();
        }
        document.getElementById("compose-draft-status").textContent = "Lampiran siap";
      }).catch(function (err) {
        errEl.textContent = err.message;
        errEl.hidden = false;
        document.getElementById("compose-draft-status").textContent = "";
      });
    });
    ev.target.value = "";
  });

  function collectComposePayload() {
    addChipsFromString("to", document.getElementById("cmp-to").value, "cmp-to-chips", "cmp-to");
    document.getElementById("cmp-to").value = "";
    addChipsFromString("cc", document.getElementById("cmp-cc").value, "cmp-cc-chips", "cmp-cc");
    document.getElementById("cmp-cc").value = "";
    addChipsFromString("bcc", document.getElementById("cmp-bcc").value, "cmp-bcc-chips", "cmp-bcc");
    document.getElementById("cmp-bcc").value = "";

    var editor = document.getElementById("cmp-editor");
    var rawHtml = editor.innerHTML;
    var textBody = editor.innerText || editor.textContent || "";
    return {
      accountId: document.getElementById("cmp-from").value,
      body: {
        to: composeState.to.slice(),
        cc: composeState.cc.slice(),
        bcc: composeState.bcc.slice(),
        subject: document.getElementById("cmp-subject").value,
        text_body: textBody,
        html_body: rawHtml,
        in_reply_to: composeState.inReplyTo,
        references: composeState.references,
        attachments: composeState.attachments,
        draft_id: composeState.draftId
      }
    };
  }

  document.getElementById("compose-save-draft").addEventListener("click", function () {
    var p = collectComposePayload();
    var errEl = document.getElementById("compose-err");
    errEl.hidden = true;
    document.getElementById("compose-draft-status").textContent = "Menyimpan draf…";
    apiFetch("/api/v1/mercury/accounts/" + p.accountId + "/drafts", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(p.body)
    }).then(function (res) {
      composeState.draftId = res.id;
      document.getElementById("compose-draft-status").textContent = "Draf tersimpan";
      reloadAfterMutation();
    }).catch(function (err) {
      errEl.textContent = err.message;
      errEl.hidden = false;
    });
  });

  document.getElementById("compose-form").addEventListener("submit", function (e) {
    e.preventDefault();
    var p = collectComposePayload();
    var errEl = document.getElementById("compose-err");
    var subBtn = document.getElementById("compose-submit");
    errEl.hidden = true;
    subBtn.disabled = true;
    apiFetch("/api/v1/mercury/accounts/" + p.accountId + "/send", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(p.body)
    }).then(function () {
      closeComposer();
      return reloadAfterMutation();
    }).catch(function (err) {
      errEl.textContent = err.message;
      errEl.hidden = false;
    }).finally(function () {
      subBtn.disabled = false;
    });
  });

  // Add Account Modal
  function openAddAccountModal() {
    document.getElementById("account-err").hidden = true;
    document.getElementById("account-form").reset();
    document.getElementById("account-modal").hidden = false;
  }
  document.getElementById("add-account-btn").addEventListener("click", openAddAccountModal);
  document.getElementById("account-close").addEventListener("click", function () { document.getElementById("account-modal").hidden = true; });
  document.getElementById("account-cancel").addEventListener("click", function () { document.getElementById("account-modal").hidden = true; });
  document.getElementById("account-form").addEventListener("submit", function (e) {
    e.preventDefault();
    var errEl = document.getElementById("account-err");
    var subBtn = document.getElementById("account-submit");
    errEl.hidden = true;
    subBtn.disabled = true;
    apiFetch("/api/v1/mercury/accounts", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({
        email: document.getElementById("acct-email").value.trim(),
        password: document.getElementById("acct-pass").value,
        display_name: document.getElementById("acct-name").value.trim() || null,
        is_default: document.getElementById("acct-default").checked
      })
    }).then(function (data) {
      document.getElementById("account-modal").hidden = true;
      if (data.account && data.account.id) expandedAccounts[data.account.id] = true;
      return loadAccounts();
    }).catch(function (err) {
      errEl.textContent = err.message;
      errEl.hidden = false;
    }).finally(function () {
      subBtn.disabled = false;
    });
  });

  // Folder Create / Rename Modal
  function openFolderModal(fMode, acctId, mbId, curName) {
    folderModalState = { mode: fMode, accountId: acctId, mailboxId: mbId };
    document.getElementById("folder-err").hidden = true;
    document.getElementById("folder-modal-title").textContent = fMode === "rename" ? "Ganti Nama Folder" : "Buat Folder Baru";
    document.getElementById("folder-name-input").value = curName || "";
    document.getElementById("folder-modal").hidden = false;
    document.getElementById("folder-name-input").focus();
  }
  document.getElementById("new-folder-top-btn").addEventListener("click", function () {
    var aid = activeAccountId || (accounts[0] && accounts[0].id);
    if (!aid) { openAddAccountModal(); return; }
    openFolderModal("create", aid, null, "");
  });
  document.getElementById("folder-close").addEventListener("click", function () { document.getElementById("folder-modal").hidden = true; });
  document.getElementById("folder-cancel").addEventListener("click", function () { document.getElementById("folder-modal").hidden = true; });
  document.getElementById("folder-form").addEventListener("submit", function (e) {
    e.preventDefault();
    var errEl = document.getElementById("folder-err");
    var name = document.getElementById("folder-name-input").value.trim();
    errEl.hidden = true;
    var reqUrl = folderModalState.mode === "rename"
      ? ("/api/v1/mercury/accounts/" + folderModalState.accountId + "/mailboxes/" + encodeURIComponent(folderModalState.mailboxId))
      : ("/api/v1/mercury/accounts/" + folderModalState.accountId + "/mailboxes");
    apiFetch(reqUrl, {
      method: folderModalState.mode === "rename" ? "PATCH" : "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ name: name })
    }).then(function () {
      document.getElementById("folder-modal").hidden = true;
      delete mailboxesByAccount[folderModalState.accountId];
      expandedAccounts[folderModalState.accountId] = true;
      return ensureMailboxes(folderModalState.accountId).then(renderAccountsTree);
    }).catch(function (err) {
      errEl.textContent = err.message;
      errEl.hidden = false;
    });
  });

  // Settings Modal (Rich HTML Signatures with inline images, Categories, View/Privacy)
  function syncSignatureFieldsForAccount(aid) {
    var sig = (prefs.signatures && prefs.signatures[String(aid)]) || { enabled: false, text: "", html: "" };
    document.getElementById("sig-enabled").checked = Boolean(sig.enabled);
    var sigEditor = document.getElementById("sig-editor");
    sigEditor.replaceChildren();
    if (sig.html) {
      populateSanitizedEditorHtml(sigEditor, sanitizeSignatureHtml(sig.html));
    } else if (sig.text) {
      appendPlainTextLines(sigEditor, sig.text);
    }
  }

  document.querySelectorAll(".sig-cmd-btn[data-sig-cmd]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      document.getElementById("sig-editor").focus();
      document.execCommand(btn.dataset.sigCmd, false, null);
    });
  });
  document.getElementById("sig-link-btn").addEventListener("click", function () {
    var url = window.prompt("Masukkan URL tautan (https://...):", "https://");
    if (url && /^https?:\/\//i.test(url)) {
      document.getElementById("sig-editor").focus();
      document.execCommand("createLink", false, url);
    }
  });
  document.getElementById("sig-img-input").addEventListener("change", function (ev) {
    var file = ev.target.files && ev.target.files[0];
    ev.target.value = "";
    if (!file) return;
    var msgEl = document.getElementById("settings-msg");
    var sigEditor = document.getElementById("sig-editor");
    if (!/^image\/(png|jpeg|gif|webp)$/i.test(file.type || "")) {
      msgEl.textContent = "Format gambar harus PNG, JPEG, GIF, atau WebP.";
      return;
    }
    if (file.size > 256 * 1024) {
      msgEl.textContent = "Ukuran gambar maksimal 256 KB.";
      return;
    }
    if (sigEditor.querySelectorAll("img").length >= 4) {
      msgEl.textContent = "Maksimal 4 gambar dalam satu tanda tangan.";
      return;
    }
    var reader = new FileReader();
    reader.onload = function () {
      var img = document.createElement("img");
      img.src = String(reader.result || "");
      img.alt = file.name || "Logo";
      img.style.maxHeight = "96px";
      img.style.maxWidth = "100%";
      sigEditor.focus();
      sigEditor.appendChild(img);
      msgEl.textContent = "Gambar disisipkan.";
    };
    reader.readAsDataURL(file);
  });

  function openSettingsModal() {
    document.getElementById("settings-msg").textContent = "";
    document.getElementById("set-conv-view").checked = Boolean(prefs.conversation_view);
    document.getElementById("set-block-images").checked = Boolean(prefs.block_remote_images);
    document.getElementById("set-show-preview").checked = prefs.show_preview !== false;
    document.getElementById("set-density").value = prefs.density === "compact" ? "compact" : "comfortable";

    var sel = document.getElementById("sig-account-select");
    sel.replaceChildren();
    accounts.forEach(function (a) {
      var opt = document.createElement("option");
      opt.value = String(a.id);
      opt.textContent = a.email;
      sel.appendChild(opt);
    });
    if (accounts.length) {
      sel.value = String(activeAccountId || accounts[0].id);
      syncSignatureFieldsForAccount(sel.value);
    }

    var catRoot = document.getElementById("settings-cats-list");
    catRoot.replaceChildren();
    (prefs.categories || []).forEach(function (c, i) {
      var row = el("div", "cat-edit-row");
      var col = document.createElement("input");
      col.type = "color";
      col.value = c.color || "#0078D4";
      col.dataset.idx = String(i);
      var lbl = el("input", "field");
      lbl.type = "text";
      lbl.value = c.label || c.slug;
      lbl.dataset.idx = String(i);
      var slugSpan = el("span", "pane-sub", "$" + c.slug);
      row.appendChild(col);
      row.appendChild(lbl);
      row.appendChild(slugSpan);
      catRoot.appendChild(row);
    });
    document.getElementById("settings-modal").hidden = false;
  }

  document.getElementById("sig-account-select").addEventListener("change", function (ev) {
    syncSignatureFieldsForAccount(ev.target.value);
  });
  document.getElementById("settings-btn").addEventListener("click", openSettingsModal);
  document.getElementById("settings-close").addEventListener("click", function () { document.getElementById("settings-modal").hidden = true; });
  document.getElementById("settings-cancel").addEventListener("click", function () { document.getElementById("settings-modal").hidden = true; });
  document.getElementById("settings-save").addEventListener("click", function () {
    prefs.conversation_view = document.getElementById("set-conv-view").checked;
    prefs.block_remote_images = document.getElementById("set-block-images").checked;
    prefs.show_preview = document.getElementById("set-show-preview").checked;
    prefs.density = document.getElementById("set-density").value;
    var aid = document.getElementById("sig-account-select").value;
    if (aid) {
      if (!prefs.signatures) prefs.signatures = {};
      var sigEditor = document.getElementById("sig-editor");
      var cleanHtml = sanitizeSignatureHtml(sigEditor.innerHTML);
      var txt = (sigEditor.innerText || sigEditor.textContent || "").trim();
      prefs.signatures[aid] = {
        enabled: document.getElementById("sig-enabled").checked,
        text: txt,
        html: cleanHtml
      };
    }
    var catRows = document.querySelectorAll("#settings-cats-list .cat-edit-row");
    catRows.forEach(function (row, idx) {
      if (prefs.categories[idx]) {
        prefs.categories[idx].color = row.querySelector('input[type="color"]').value;
        prefs.categories[idx].label = row.querySelector('input[type="text"]').value.trim() || prefs.categories[idx].slug;
      }
    });
    apiFetch("/api/v1/mercury/prefs", {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(prefs)
    }).then(function (res) {
      if (res.prefs) prefs = res.prefs;
      applyPrefsUI();
      document.getElementById("settings-modal").hidden = true;
      loadMessages(false);
      renderReader();
    });
  });

  // Shortcuts help modal
  document.getElementById("shortcuts-btn").addEventListener("click", function () {
    document.getElementById("shortcuts-modal").hidden = false;
  });
  document.getElementById("shortcuts-close").addEventListener("click", function () {
    document.getElementById("shortcuts-modal").hidden = true;
  });

  // MailCraft / Outlook Keyboard Navigation & Shortcuts
  document.addEventListener("keydown", function (ev) {
    var tag = (ev.target && ev.target.tagName) ? ev.target.tagName.toUpperCase() : "";
    var isEditing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || (ev.target && ev.target.isContentEditable);

    if (ev.key === "Escape") {
      clearPopoverMenus();
      var closedAny = false;
      ["img-lightbox-modal", "settings-modal", "account-modal", "folder-modal", "confirm-modal", "shortcuts-modal"].forEach(function (id) {
        var m = document.getElementById(id);
        if (m && !m.hidden) { m.hidden = true; closedAny = true; }
      });
      if (!closedAny && composeOpen) {
        if (composePopout) { composePopout = false; renderReader(); }
        closedAny = true;
      }
      if (!closedAny && Object.keys(selectedMap).length) {
        selectedMap = {};
        renderMessagesList();
        if (!activeMessage) renderReader();
      }
      return;
    }

    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "n") {
      ev.preventDefault();
      openComposeModal();
      return;
    }
    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "z" && !isEditing) {
      ev.preventDefault();
      runUndo();
      return;
    }
    if (isEditing) return;

    if (ev.key === "/") {
      ev.preventDefault();
      sInput.focus();
    } else if (ev.key === "?") {
      document.getElementById("shortcuts-modal").hidden = false;
    } else if (ev.key === "j" || ev.key === "ArrowDown") {
      if (!messages.length) return;
      ev.preventDefault();
      var curIdx = activeMessage ? messages.findIndex(function (m) { return m.id === activeMessage.id; }) : -1;
      var nextMsg = messages[Math.min(messages.length - 1, curIdx + 1)];
      if (nextMsg) openConversation(nextMsg.account_id || activeAccountId, nextMsg);
    } else if (ev.key === "k" || ev.key === "ArrowUp") {
      if (!messages.length) return;
      ev.preventDefault();
      var curIdx2 = activeMessage ? messages.findIndex(function (m) { return m.id === activeMessage.id; }) : 0;
      var prevMsg = messages[Math.max(0, curIdx2 - 1)];
      if (prevMsg) openConversation(prevMsg.account_id || activeAccountId, prevMsg);
    } else if (ev.key === "R" && ev.shiftKey && activeMessage) {
      ev.preventDefault();
      replyToMessage(activeMessage, true);
    } else if (ev.key === "r" && !ev.ctrlKey && !ev.metaKey && activeMessage) {
      ev.preventDefault();
      replyToMessage(activeMessage, false);
    } else if (ev.key === "f" && !ev.ctrlKey && !ev.metaKey && activeMessage) {
      ev.preventDefault();
      forwardMessage(activeMessage);
    } else if (ev.key === "q") {
      var tQ = targetEntriesForRibbon();
      if (tQ.length) runBulkOnEntries(tQ, (activeMessage && !activeMessage.unread) ? "unread" : "read");
    } else if (ev.key === "s") {
      var tS = targetEntriesForRibbon();
      if (tS.length) runBulkOnEntries(tS, (activeMessage && activeMessage.flagged) ? "unstar" : "star");
    } else if (ev.key === "p") {
      var tP = targetEntriesForRibbon();
      if (tP.length) runBulkOnEntries(tP, (activeMessage && activeMessage.pinned) ? "unpin" : "pin");
    } else if (ev.key === "e") {
      var tE = targetEntriesForRibbon();
      if (tE.length) runBulkOnEntries(tE, "archive");
    } else if (ev.key === "Delete") {
      var tD = targetEntriesForRibbon();
      if (tD.length) runBulkOnEntries(tD, isTrashOrJunkFolder() ? "delete" : "trash");
    }
  });

  function loadAccounts() {
    return Promise.all([
      apiFetch("/api/v1/mercury/prefs").then(function (d) { if (d && d.prefs) prefs = d.prefs; }).catch(function () {}),
      apiFetch("/api/v1/mercury/accounts")
    ]).then(function (results) {
      var data = results[1];
      accounts = Array.isArray(data.accounts) ? data.accounts : [];
      applyPrefsUI();
      if (!accounts.length) {
        renderAccountsTree();
        renderEmpty(
          document.getElementById("messages-list"),
          "Belum ada akun email",
          "Tambahkan akun email @circleit.dev untuk mulai membaca inbox",
          "+ Tambah akun email",
          openAddAccountModal
        );
        renderReader();
        return;
      }
      if (!activeAccountId) {
        var def = accounts.find(function (a) { return a.is_default; }) || accounts[0];
        activeAccountId = def ? def.id : null;
        if (activeAccountId) expandedAccounts[activeAccountId] = true;
      }
      // Preload mailboxes for any account referenced in favorites so counts & icons show right away
      var favAccts = (prefs.favorites || []).map(function (f) { return f.account_id; });
      favAccts.forEach(function (aid) {
        if (!mailboxesByAccount[aid]) {
          ensureMailboxes(aid).then(renderFavoritesList).catch(function () {});
        }
      });
      renderAccountsTree();
      if (mode === "unified") return selectUnifiedInbox();
      return selectAccountFolder(activeAccountId, activeMailboxId);
    }).catch(function (err) {
      if (err && err.message !== "unauthorized") {
        renderEmpty(document.getElementById("messages-list"), "Gagal memuat akun", err.message);
      }
    }).finally(hideBootLoader);
  }

  // Silent 60s background auto-sync while visible and not composing
  setInterval(function () {
    if (document.visibilityState !== "visible" || composeOpen || !accounts.length) return;
    renderAccountsSummaryOnly();
    void loadMessages(false, { silent: true });
  }, 60000);

  loadAccounts();
})();
