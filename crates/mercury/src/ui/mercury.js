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
  var AVATAR_COLORS = ["#17859C", "#2E9B78", "#5B6AD0", "#CA5010", "#8764B8", "#B45309", "#0078D4"];

  var accounts = [];
  var mailboxesByAccount = {};
  var expandedAccounts = {};
  var mode = "unified"; // "unified" | "account"
  var activeAccountId = null;
  var activeMailboxId = null;
  var messages = [];
  var totalMessages = 0;
  var currentPosition = 0;
  var quickFilter = "";
  var sortOrder = "received_desc";
  var searchQuery = "";
  var activeMessage = null; // representative MessageDetail of open email/thread
  var activeMessageAccountId = null;
  var activeThread = [];
  var selectedMap = {}; // emailId -> { accountId, mailboxIds, subject }
  var lastCheckedIndex = -1;
  var undoStack = [];
  var undoTimer = null;
  var prefs = {
    signatures: {},
    categories: [],
    conversation_view: true,
    block_remote_images: true,
    density: "comfortable"
  };

  var composeState = {
    inReplyTo: null,
    references: null,
    draftId: null,
    attachments: []
  };
  var confirmCallback = null;
  var folderModalState = { mode: "create", accountId: null, mailboxId: null };

  function el(tag, cls, text) {
    var n = document.createElement(tag);
    if (cls) n.className = cls;
    if (text !== undefined && text !== null) n.textContent = text;
    return n;
  }

  function clearPopoverMenus() {
    document.getElementById("rib-move-menu").hidden = true;
    document.getElementById("rib-cat-menu").hidden = true;
    document.getElementById("search-hints").hidden = true;
    var tp = document.getElementById("mercury-theme-popover");
    if (tp) tp.hidden = true;
    var tb = document.getElementById("mercury-theme-btn");
    if (tb) tb.setAttribute("aria-expanded", "false");
  }

  // Per-app Mercury Theme Engine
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
    var norm = normalizeThemeCfg(cfg);
    var modeName = resolveMode(norm.mode);
    var root = document.documentElement;
    root.setAttribute("data-theme", modeName);
    root.style.setProperty("--orbit-loader-accent", norm.primary);
    root.style.setProperty("--accent-solid", norm.primary);

    var rgb = hexRgb(norm.primary);
    var accentText = norm.primary;
    if (modeName === "dark") {
      accentText = norm.primary === "#17859C" ? "#38B6CE" : rgbToHex(mixRgb(rgb, [255, 255, 255], 0.34));
    }
    root.style.setProperty("--accent", accentText);
    root.style.setProperty("--accent-ink", relLum(rgb) > 0.42 ? "#1F1B16" : "#FFFFFF");

    if (norm.surface) {
      var sr = hexRgb(norm.surface);
      if (modeName === "dark") {
        root.style.setProperty("--bg", rgbToHex(mixRgb([20, 19, 17], sr, 0.10)));
        root.style.setProperty("--surface", rgbToHex(mixRgb([27, 25, 23], sr, 0.08)));
        root.style.setProperty("--raised", rgbToHex(mixRgb([36, 33, 30], sr, 0.12)));
      } else {
        root.style.setProperty("--bg", rgbToHex(mixRgb([247, 244, 238], sr, 0.10)));
        root.style.setProperty("--surface", rgbToHex(mixRgb([253, 251, 247], sr, 0.06)));
        root.style.setProperty("--raised", rgbToHex(mixRgb([239, 233, 223], sr, 0.12)));
      }
    } else {
      root.style.removeProperty("--bg");
      root.style.removeProperty("--surface");
      root.style.removeProperty("--raised");
    }

    if (norm.radius === "sm" || norm.radius === "lg") root.setAttribute("data-orbit-radius", norm.radius);
    else root.removeAttribute("data-orbit-radius");

    var dot = document.getElementById("mercury-theme-dot");
    if (dot) dot.style.backgroundColor = norm.primary;
    var hub = document.getElementById("orbit-master-link");
    if (hub) hub.style.boxShadow = "0 8px 22px rgba(" + rgb.join(",") + ",0.32)";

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
    if (!icon) return norm;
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
      var p = document.createElementNS(SVG_NS, "path");
      p.setAttribute("d", "M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z");
      icon.appendChild(p);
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
    Promise.all(reqs).finally(function () { window.location.assign("/pulsar/login"); });
  });

  function setSyncStatus(text) {
    var node = document.getElementById("sync-status");
    if (node) node.textContent = text;
  }

  function apiFetch(url, opts) {
    var o = Object.assign({ credentials: "include", cache: "no-store" }, opts || {});
    return fetch(url, o).then(function (res) {
      if (res.status === 401) {
        window.location.assign("/pulsar/login?next=%2Fmercury%2F");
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
    img.src = "/pulsar/brand-assets/mercury-mark.svg";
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

  function updateToolbarAndBulkState() {
    var sel = selectedEntries();
    var targets = targetEntriesForRibbon();
    var hasTargets = targets.length > 0;
    var hasActiveMsg = Boolean(activeMessage && activeMessageAccountId);
    var permanent = isTrashOrJunkFolder();

    // Ribbon delete/read/reply controls
    document.getElementById("rib-delete-btn").disabled = !hasTargets;
    document.getElementById("rib-delete-label").textContent = permanent ? "Hapus Permanen" : "Hapus";
    document.getElementById("rib-delete-btn").classList.toggle("rbtn-danger", permanent);
    document.getElementById("rib-archive-btn").disabled = !hasTargets;
    document.getElementById("rib-junk-btn").disabled = !hasTargets;
    document.getElementById("rib-move-btn").disabled = !hasTargets;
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

    if (hasActiveMsg) {
      document.getElementById("rib-read-label").textContent = activeMessage.unread ? "Dibaca" : "Belum dibaca";
    } else {
      document.getElementById("rib-read-label").textContent = "Dibaca";
    }

    // Bulk bar & Select All checkbox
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

    // Folder maintenance bar
    var maintBar = document.getElementById("folder-maint-bar");
    var activeMb = getActiveMailboxObj();
    if (mode === "account" && activeMb) {
      maintBar.hidden = false;
      document.getElementById("maint-empty-trash").hidden = !(activeMb.role === "trash" || activeMb.role === "junk");
    } else {
      maintBar.hidden = true;
    }
  }

  function applyPrefsUI() {
    var app = document.getElementById("mercury-app");
    app.setAttribute("data-density", prefs.density === "compact" ? "compact" : "comfortable");
    updateToolbarAndBulkState();
  }

  function roleIconText(role) {
    if (role === "inbox") return "📥";
    if (role === "drafts") return "📝";
    if (role === "sent") return "📤";
    if (role === "archive") return "🗄";
    if (role === "junk") return "⚠";
    if (role === "trash") return "🗑";
    return "📁";
  }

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
      if (a.inbox_unread > 0) {
        hdr.appendChild(el("span", "acct-badge", String(a.inbox_unread)));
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
        var mbs = mailboxesByAccount[a.id];
        if (!mbs) {
          fList.appendChild(el("span", "pane-sub", "Memuat folder…"));
          ensureMailboxes(a.id).then(renderAccountsTree).catch(function () {});
        } else {
          mbs.forEach(function (m) {
            var row = el("div", "mb-row");
            var active = mode === "account" && activeAccountId === a.id && activeMailboxId === m.id;
            var btn = el("button", "mb-btn" + (active ? " active" : ""));
            btn.type = "button";
            var left = el("span", "mb-left");
            left.appendChild(el("span", "", roleIconText(m.role)));
            left.appendChild(el("span", "mb-name", m.name));
            btn.appendChild(left);
            var cnt = m.unread_emails > 0 ? String(m.unread_emails) : (m.total_emails > 0 ? String(m.total_emails) : "");
            if (cnt) btn.appendChild(el("span", "count-num", cnt));
            btn.addEventListener("click", function () {
              closeFolderDrawer();
              selectAccountFolder(a.id, m.id);
            });
            row.appendChild(btn);

            if (!m.role) {
              var ops = el("span", "mb-ops");
              var renBtn = el("button", "mb-op-btn", "✎");
              renBtn.type = "button";
              renBtn.title = "Ganti nama folder";
              renBtn.addEventListener("click", function (ev) {
                ev.stopPropagation();
                openFolderModal("rename", a.id, m.id, m.name);
              });
              var rmBtn = el("button", "mb-op-btn", "×");
              rmBtn.type = "button";
              rmBtn.title = "Hapus folder kustom";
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
              row.appendChild(ops);
            }
            fList.appendChild(row);
          });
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

  function renderMessagesList() {
    var root = document.getElementById("messages-list");
    var titleNode = document.getElementById("mailbox-title");
    if (searchQuery) {
      titleNode.textContent = "Hasil: " + searchQuery;
    } else if (mode === "unified") {
      titleNode.textContent = "Semua Kotak Masuk";
    } else {
      var mb = getActiveMailboxObj();
      titleNode.textContent = mb ? mb.name : "Email";
    }
    document.getElementById("mailbox-count").textContent = totalMessages + " pesan";

    document.getElementById("load-more-wrap").hidden = (mode !== "account" || messages.length >= totalMessages || totalMessages === 0);

    root.replaceChildren();
    if (!messages.length) {
      renderEmpty(root, "Tidak ada email", searchQuery ? "Coba kata kunci atau operator lain" : "Folder ini kosong");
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

      // Left column: checkbox + avatar
      var leftCol = el("div", "msg-left-col");
      var chk = document.createElement("input");
      chk.type = "checkbox";
      chk.className = "chk";
      chk.checked = isSel;
      chk.setAttribute("aria-label", "Pilih " + msg.subject);
      chk.addEventListener("click", function (ev) {
        ev.stopPropagation();
        toggleSelectIndex(idx, ev.shiftKey, chk.checked);
      });
      leftCol.appendChild(chk);

      var firstFrom = Array.isArray(msg.from) && msg.from[0] ? msg.from[0] : { name: "", email: "?" };
      var av = el("div", "avatar", avatarInitials(firstFrom));
      av.style.backgroundColor = avatarColor(firstFrom.email || msg.subject);
      leftCol.appendChild(av);
      row.appendChild(leftCol);

      // Middle content
      var main = el("div", "msg-main");
      var top = el("div", "msg-top");
      var senderName = firstFrom.name || firstFrom.email || "(Tanpa pengirim)";
      top.appendChild(el("span", "msg-sender", senderName));
      top.appendChild(el("span", "msg-date", formatShortDate(msg.received_at)));
      main.appendChild(top);

      var subRow = el("div", "msg-sub-row");
      subRow.appendChild(el("span", "msg-subject", (msg.has_attachment ? "📎 " : "") + msg.subject));
      if (msg.thread_count && msg.thread_count > 1) {
        subRow.appendChild(el("span", "thread-badge", String(msg.thread_count)));
      }
      main.appendChild(subRow);

      main.appendChild(el("div", "msg-preview", msg.preview || ""));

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

      // Right hover quick actions (Star + Pin)
      var hActs = el("div", "msg-hover-acts");
      var starBtn = el("button", "row-ico-btn" + (msg.flagged ? " lit" : ""), msg.flagged ? "★" : "☆");
      starBtn.type = "button";
      starBtn.title = msg.flagged ? "Hapus bintang" : "Beri bintang";
      starBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        runBulkOnEntries([{ id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject }], msg.flagged ? "unstar" : "star");
      });
      var pinBtn = el("button", "row-ico-btn" + (msg.pinned ? " pin-lit" : ""), "📌");
      pinBtn.type = "button";
      pinBtn.title = msg.pinned ? "Lepas sematan" : "Sematkan";
      pinBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        runBulkOnEntries([{ id: msg.id, accountId: acctId, mailboxIds: msg.mailbox_ids || [], subject: msg.subject }], msg.pinned ? "unpin" : "pin");
      });
      hActs.appendChild(starBtn);
      hActs.appendChild(pinBtn);
      row.appendChild(hActs);

      row.addEventListener("click", function () {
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
  }

  // Safe remote image masking on HTML string before srcdoc
  function maskRemoteImages(html) {
    var hasRemote = false;
    var sanitized = String(html).replace(/(<img\b[^>]*?\bsrc\s*=\s*)(["'])(https?:\/\/[^"']*)\2/gi, function (_, pre, q, url) {
      hasRemote = true;
      return pre + q + "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7" + q + " data-blocked-src=" + q + url.replace(/"/g, "&quot;") + q;
    });
    return { html: sanitized, blocked: hasRemote };
  }

  function printActiveThread() {
    if (!activeThread.length) return;
    window.print();
  }

  function renderReader() {
    var wrap = document.getElementById("reader-content");
    wrap.replaceChildren();
    var ws = document.getElementById("workspace");

    if (!activeMessage || !activeThread.length) {
      ws.classList.remove("reading");
      renderEmpty(wrap, "Pilih email untuk dibaca", "Gunakan kotak masuk terpadu atau pilih folder akun di sebelah kiri");
      updateToolbarAndBulkState();
      return;
    }

    ws.classList.add("reading");
    var head = el("div", "thread-header");
    var left = el("div", "");
    left.appendChild(el("h2", "reader-subject", activeMessage.subject));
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
    wrap.appendChild(head);

    activeThread.forEach(function (msg, idx) {
      var isLast = idx === activeThread.length - 1;
      var card = el("article", "msg-card" + (isLast ? "" : " collapsed"));
      var cardHead = el("div", "msg-card-head");

      var sWrap = el("div", "msg-card-sender-wrap");
      var from0 = (msg.from && msg.from[0]) || { name: "", email: "?" };
      var av = el("div", "avatar", avatarInitials(from0));
      av.style.backgroundColor = avatarColor(from0.email || msg.subject);
      sWrap.appendChild(av);
      var meta = el("div", "msg-card-meta");
      meta.appendChild(el("div", "msg-card-from", formatAddrs(msg.from)));
      var toText = "Kepada: " + formatAddrs(msg.to) + (msg.cc && msg.cc.length ? (" · Cc: " + formatAddrs(msg.cc)) : "");
      meta.appendChild(el("div", "msg-card-to", toText));
      sWrap.appendChild(meta);
      cardHead.appendChild(sWrap);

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
      var hdrBtn = el("button", "btn btn-quiet btn-xs", "Header");
      hdrBtn.type = "button";
      right.appendChild(hdrBtn);
      cardHead.appendChild(right);
      card.appendChild(cardHead);

      var cardBody = el("div", "msg-card-body");
      cardBody.hidden = !isLast;
      cardHead.addEventListener("click", function () {
        cardBody.hidden = !cardBody.hidden;
        card.classList.toggle("collapsed", cardBody.hidden);
      });

      var rawBox = el("pre", "raw-headers-box");
      rawBox.hidden = true;
      rawBox.textContent = (msg.headers || []).map(function (kv) { return kv[0] + ": " + kv[1]; }).join("\n") || "(Header mentah tidak tersedia)";
      hdrBtn.addEventListener("click", function (ev) {
        ev.stopPropagation();
        if (cardBody.hidden) {
          cardBody.hidden = false;
          card.classList.remove("collapsed");
        }
        rawBox.hidden = !rawBox.hidden;
      });
      cardBody.appendChild(rawBox);

      if (msg.attachments && msg.attachments.length) {
        var attBar = el("div", "att-bar");
        msg.attachments.forEach(function (att) {
          var a = el("a", "att-chip", "📎 " + att.name + " (" + Math.max(1, Math.round(att.size / 1024)) + " KB)");
          a.href = "/api/v1/mercury/accounts/" + activeMessageAccountId + "/blobs/" + encodeURIComponent(att.blob_id) +
            "?name=" + encodeURIComponent(att.name) + "&type=" + encodeURIComponent(att.mime_type);
          a.download = att.name;
          attBar.appendChild(a);
        });
        cardBody.appendChild(attBar);
      }

      if (msg.html_body) {
        var privacyState = Boolean(prefs.block_remote_images);
        var masked = privacyState ? maskRemoteImages(msg.html_body) : { html: msg.html_body, blocked: false };
        var frame = document.createElement("iframe");
        frame.className = "reader-iframe";
        frame.sandbox = "allow-popups allow-popups-to-escape-sandbox";
        frame.referrerPolicy = "no-referrer";
        frame.srcdoc = masked.html;

        if (masked.blocked) {
          var pBar = el("div", "privacy-banner");
          pBar.appendChild(el("span", "", "Gambar eksternal diblokir untuk melindungi privasi Anda."));
          var showImgBtn = el("button", "btn btn-quiet btn-xs", "Tampilkan gambar");
          showImgBtn.type = "button";
          showImgBtn.addEventListener("click", function () {
            frame.srcdoc = msg.html_body;
            pBar.hidden = true;
          });
          pBar.appendChild(showImgBtn);
          cardBody.appendChild(pBar);
        }
        cardBody.appendChild(frame);
      } else {
        cardBody.appendChild(el("pre", "reader-plain", msg.text_body || "(Isi pesan kosong)"));
      }

      var qActs = el("div", "card-quick-reply");
      var btnR = el("button", "btn btn-quiet btn-xs", "Balas");
      btnR.type = "button";
      btnR.addEventListener("click", function () { replyToMessage(msg, false); });
      var btnRA = el("button", "btn btn-quiet btn-xs", "Balas Semua");
      btnRA.type = "button";
      btnRA.addEventListener("click", function () { replyToMessage(msg, true); });
      var btnFwd = el("button", "btn btn-quiet btn-xs", "Teruskan");
      btnFwd.type = "button";
      btnFwd.addEventListener("click", function () { forwardMessage(msg); });
      qActs.appendChild(btnR);
      qActs.appendChild(btnRA);
      qActs.appendChild(btnFwd);
      cardBody.appendChild(qActs);

      card.appendChild(cardBody);
      wrap.appendChild(card);
    });

    updateToolbarAndBulkState();
  }

  function openConversation(accountId, summary) {
    activeMessageAccountId = accountId;
    var endpoint = (prefs.conversation_view && summary.thread_id && summary.thread_count > 1)
      ? ("/api/v1/mercury/accounts/" + accountId + "/threads/" + encodeURIComponent(summary.thread_id))
      : ("/api/v1/mercury/accounts/" + accountId + "/messages/" + encodeURIComponent(summary.id));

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

      // Auto mark unread messages in thread as read silently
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

  function loadMessages(append) {
    if (!accounts.length) {
      messages = [];
      totalMessages = 0;
      renderMessagesList();
      renderReader();
      return Promise.resolve();
    }
    var pos = append ? messages.length : 0;
    if (!append) {
      selectedMap = {};
      lastCheckedIndex = -1;
      renderLoading(document.getElementById("messages-list"), "Memuat email…");
    }
    setSyncStatus("Menyinkronkan…");

    var url;
    var qs = [];
    if (searchQuery) qs.push("q=" + encodeURIComponent(searchQuery));
    if (quickFilter) qs.push("filter=" + encodeURIComponent(quickFilter));
    if (sortOrder) qs.push("sort=" + encodeURIComponent(sortOrder));

    if (mode === "unified") {
      qs.push("limit=80");
      url = "/api/v1/mercury/unified/inbox?" + qs.join("&");
    } else {
      if (!activeAccountId) return Promise.resolve();
      if (activeMailboxId && !searchQuery) qs.push("mailbox_id=" + encodeURIComponent(activeMailboxId));
      qs.push("threaded=" + (prefs.conversation_view ? "true" : "false"));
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
      setSyncStatus("Galat sinkron");
      if (!append) {
        renderEmpty(document.getElementById("messages-list"), "Gagal memuat email", err.message);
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

  // Group entries by accountId cleanly and run bulk API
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
      if (action === "trash" || action === "archive" || action === "junk" || action === "move" || action === "delete") {
        if (activeMessage && entries.some(function (e) { return e.id === activeMessage.id; })) {
          activeMessage = null;
          activeThread = [];
          renderReader();
        }
      }
      if (undoBatches.length) {
        showUndoToast(entries.length + " email diperbarui (" + action + ")", { batches: undoBatches });
      }
      return reloadAfterMutation();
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
  });

  document.getElementById("bulk-clear-btn").addEventListener("click", function () {
    selectedMap = {};
    renderMessagesList();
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

  // Move dropdown
  document.getElementById("rib-move-btn").addEventListener("click", function (ev) {
    ev.stopPropagation();
    var menu = document.getElementById("rib-move-menu");
    var wasHidden = menu.hidden;
    clearPopoverMenus();
    if (!wasHidden) return;
    var targets = targetEntriesForRibbon();
    if (!targets.length) return;
    var acctId = targets[0].accountId;
    ensureMailboxes(acctId).then(function (mbs) {
      menu.replaceChildren();
      mbs.forEach(function (m) {
        var b = el("button", "menu-item", roleIconText(m.role) + " " + m.name);
        b.type = "button";
        b.addEventListener("click", function () {
          menu.hidden = true;
          runBulkOnEntries(targets, "move", { mailbox_id: m.id });
        });
        menu.appendChild(b);
      });
      menu.hidden = false;
    });
  });

  // Categories dropdown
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

  document.getElementById("rib-print-btn").addEventListener("click", printActiveThread);
  document.getElementById("rib-thread-btn").addEventListener("click", function () {
    prefs.conversation_view = !prefs.conversation_view;
    apiFetch("/api/v1/mercury/prefs", {
      method: "PUT",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(prefs)
    }).catch(function () {});
    applyPrefsUI();
    loadMessages(false);
  });

  // Maintenance strip
  document.getElementById("maint-mark-read").addEventListener("click", function () {
    if (!activeAccountId || !activeMailboxId) return;
    apiFetch("/api/v1/mercury/accounts/" + activeAccountId + "/mailboxes/" + encodeURIComponent(activeMailboxId) + "/mark-read", {
      method: "POST"
    }).then(function () { return reloadAfterMutation(); });
  });
  document.getElementById("maint-empty-trash").addEventListener("click", function () {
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

  // Filters, Sort, Search, Refresh, Load More
  document.querySelectorAll(".fchip").forEach(function (btn) {
    btn.addEventListener("click", function () {
      document.querySelectorAll(".fchip").forEach(function (b) { b.classList.remove("active"); });
      btn.classList.add("active");
      quickFilter = btn.dataset.filter || "";
      loadMessages(false);
    });
  });
  document.getElementById("sort-select").addEventListener("change", function (ev) {
    sortOrder = ev.target.value;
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
    activeMessage = null;
    activeThread = [];
    renderReader();
  });

  // Rich Composer & Reply/Forward/Draft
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

  function renderComposerAttachments() {
    var box = document.getElementById("cmp-attachments");
    box.replaceChildren();
    if (!composeState.attachments.length) {
      box.hidden = true;
      return;
    }
    box.hidden = false;
    composeState.attachments.forEach(function (att, idx) {
      var chip = el("span", "cmp-att-chip", "📎 " + att.name);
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

  function openComposeModal(prefill) {
    if (!accounts.length) { openAddAccountModal(); return; }
    var aid = (prefill && prefill.accountId) || activeAccountId || accounts[0].id;
    fillComposerFromSelect(aid);
    document.getElementById("compose-err").hidden = true;
    document.getElementById("compose-draft-status").textContent = "";
    document.getElementById("compose-title").textContent = (prefill && prefill.title) || "Tulis Email Baru";
    document.getElementById("cmp-to").value = (prefill && prefill.to) || "";
    document.getElementById("cmp-cc").value = (prefill && prefill.cc) || "";
    document.getElementById("cmp-bcc").value = (prefill && prefill.bcc) || "";
    var showCcBcc = Boolean(prefill && (prefill.cc || prefill.bcc));
    document.querySelectorAll(".cc-bcc-row").forEach(function (n) { n.hidden = !showCcBcc; });
    document.getElementById("cmp-subject").value = (prefill && prefill.subject) || "";

    composeState.inReplyTo = (prefill && prefill.inReplyTo) || null;
    composeState.references = (prefill && prefill.references) || null;
    composeState.draftId = (prefill && prefill.draftId) || null;
    composeState.attachments = [];
    renderComposerAttachments();

    var editor = document.getElementById("cmp-editor");
    editor.replaceChildren();
    var bodyText = (prefill && prefill.bodyText) || "";
    var sig = prefs.signatures && prefs.signatures[String(aid)];
    if (sig && sig.enabled && sig.text && (!prefill || !prefill.draftId)) {
      bodyText = (bodyText ? bodyText + "\n\n" : "\n\n") + "-- \n" + sig.text;
    }
    if (bodyText) {
      bodyText.split("\n").forEach(function (line, i) {
        if (i > 0) editor.appendChild(document.createElement("br"));
        editor.appendChild(document.createTextNode(line));
      });
    }
    document.getElementById("compose-modal").hidden = false;
  }

  function openComposeFromDraft(acctId, msg) {
    openComposeModal({
      title: "Edit Draf",
      accountId: acctId,
      to: (msg.to || []).map(function (x) { return x.email; }).join(", "),
      cc: (msg.cc || []).map(function (x) { return x.email; }).join(", "),
      bcc: (msg.bcc || []).map(function (x) { return x.email; }).join(", "),
      subject: msg.subject === "(Tanpa subjek)" ? "" : msg.subject,
      bodyText: msg.text_body || "",
      draftId: msg.id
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
      bodyText: "\n\n--- Pada " + formatShortDate(msg.received_at) + ", " + formatAddrs(msg.from) + " menulis: ---\n" + (msg.text_body || "")
    });
  }

  function forwardMessage(msg) {
    openComposeModal({
      title: "Teruskan Email",
      accountId: activeMessageAccountId,
      to: "",
      subject: /^fwd:/i.test(msg.subject) ? msg.subject : ("Fwd: " + msg.subject),
      bodyText: "\n\n--- Pesan Diteruskan ---\nDari: " + formatAddrs(msg.from) + "\nSubjek: " + msg.subject + "\n\n" + (msg.text_body || "")
    });
  }

  document.getElementById("compose-btn").addEventListener("click", function () { openComposeModal(); });
  document.getElementById("rib-reply-btn").addEventListener("click", function () { if (activeMessage) replyToMessage(activeMessage, false); });
  document.getElementById("rib-reply-all-btn").addEventListener("click", function () { if (activeMessage) replyToMessage(activeMessage, true); });
  document.getElementById("rib-forward-btn").addEventListener("click", function () { if (activeMessage) forwardMessage(activeMessage); });

  document.getElementById("toggle-cc-bcc").addEventListener("click", function () {
    document.querySelectorAll(".cc-bcc-row").forEach(function (n) { n.hidden = !n.hidden; });
  });
  document.getElementById("compose-close").addEventListener("click", function () { document.getElementById("compose-modal").hidden = true; });
  document.getElementById("compose-cancel").addEventListener("click", function () { document.getElementById("compose-modal").hidden = true; });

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
    var splitEmails = function (s) {
      return String(s || "").split(/[,;]/).map(function (x) { return x.trim(); }).filter(Boolean);
    };
    var editor = document.getElementById("cmp-editor");
    var rawHtml = editor.innerHTML;
    var textBody = editor.innerText || editor.textContent || "";
    return {
      accountId: document.getElementById("cmp-from").value,
      body: {
        to: splitEmails(document.getElementById("cmp-to").value),
        cc: splitEmails(document.getElementById("cmp-cc").value),
        bcc: splitEmails(document.getElementById("cmp-bcc").value),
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
      document.getElementById("compose-modal").hidden = true;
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

  // Settings Modal (Signatures, Categories, View/Privacy)
  function syncSignatureFieldsForAccount(aid) {
    var sig = (prefs.signatures && prefs.signatures[String(aid)]) || { enabled: false, text: "", html: "" };
    document.getElementById("sig-enabled").checked = Boolean(sig.enabled);
    document.getElementById("sig-text").value = sig.text || "";
  }

  function openSettingsModal() {
    document.getElementById("settings-msg").textContent = "";
    document.getElementById("set-conv-view").checked = Boolean(prefs.conversation_view);
    document.getElementById("set-block-images").checked = Boolean(prefs.block_remote_images);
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
    prefs.density = document.getElementById("set-density").value;
    var aid = document.getElementById("sig-account-select").value;
    if (aid) {
      if (!prefs.signatures) prefs.signatures = {};
      var txt = document.getElementById("sig-text").value;
      prefs.signatures[aid] = {
        enabled: document.getElementById("sig-enabled").checked,
        text: txt,
        html: txt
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
      ["compose-modal", "settings-modal", "account-modal", "folder-modal", "confirm-modal", "shortcuts-modal"].forEach(function (id) {
        var m = document.getElementById(id);
        if (m && !m.hidden) { m.hidden = true; closedAny = true; }
      });
      if (!closedAny && Object.keys(selectedMap).length) {
        selectedMap = {};
        renderMessagesList();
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
      renderAccountsTree();
      if (mode === "unified") return selectUnifiedInbox();
      return selectAccountFolder(activeAccountId, activeMailboxId);
    }).catch(function (err) {
      if (err && err.message !== "unauthorized") {
        renderEmpty(document.getElementById("messages-list"), "Gagal memuat akun", err.message);
      }
    }).finally(hideBootLoader);
  }

  loadAccounts();
})();
