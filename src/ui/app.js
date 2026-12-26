(() => {
  let state = {
    app_version: "",
    platform: {
      os: "desktop",
      os_label: "Desktop",
      engine_label: "Native Engine",
      supports_live: true,
      supports_startup: true,
      supports_fullscreen_pause: true,
      supports_battery_pause: true,
      supports_eco_fps: true,
    },
    wallpapers: [],
    active_wallpaper_id: null,
    per_monitor: {},
    monitors: [],
    settings: {
      fit_mode: "fill",
      theme: "dark",
      muted: true,
      volume: 0.4,
      pause_on_fullscreen: true,
      pause_on_battery: true,
      eco_mode: false,
      launch_on_startup: false,
      start_minimized: true,
      apply_to_all: true,
    },
    pause_reason: "none",
    has_live: false,
    last_error: null,
    updater: {
      install_mode: "windows_portable",
      install_mode_label: "Desktop Build",
      config: { auto_check: "daily", last_checked_at: 0, skipped_version: null, channel: "stable" },
      state: { status: "idle" },
    },
  };

  let filter = "all";
  let query = "";
  let selectedMonitor = "all";
  let activeView = "library";
  let lastGridKey = "";
  let lastGlowThumb = "";

  function updateAdaptiveGlow(url) {
    const shell = $("studio-shell");
    if (!shell || !url || url === lastGlowThumb) return;
    lastGlowThumb = url;
    const probe = new Image();
    probe.onload = () => {
      try {
        const c = document.createElement("canvas");
        c.width = 8;
        c.height = 8;
        const ctx = c.getContext("2d");
        if (!ctx) return;
        ctx.drawImage(probe, 0, 0, 8, 8);
        const data = ctx.getImageData(0, 0, 8, 8).data;
        let r = 0, g = 0, b = 0, n = 0;
        for (let i = 0; i < data.length; i += 4) {
          const lum = data[i] * 0.299 + data[i + 1] * 0.587 + data[i + 2] * 0.114;
          if (lum > 18 && lum < 245) {
            r += data[i];
            g += data[i + 1];
            b += data[i + 2];
            n++;
          }
        }
        if (n > 0) {
          shell.style.setProperty("--glow-r", String(Math.round(r / n)));
          shell.style.setProperty("--glow-g", String(Math.round(g / n)));
          shell.style.setProperty("--glow-b", String(Math.round(b / n)));
        }
      } catch (_) {}
    };
    probe.src = url;
  }

  const $ = (id) => document.getElementById(id);

  function post(type, payload = {}) {
    window.ipc.postMessage(JSON.stringify({ type, ...payload }));
  }

  function thumbUrl(item) {
    if (!item || !item.thumb_name) return null;
    if (
      item.thumb_name.includes("/") ||
      item.thumb_name.includes("\\") ||
      item.thumb_name.includes("..")
    ) {
      return null;
    }
    return `/thumb/${encodeURIComponent(item.thumb_name)}`;
  }

  function getActiveForSelection() {
    if (state.settings.apply_to_all || selectedMonitor === "all") {
      return state.wallpapers.find((w) => w.id === state.active_wallpaper_id) || null;
    }
    const id = state.per_monitor[selectedMonitor] || state.active_wallpaper_id;
    return state.wallpapers.find((w) => w.id === id) || null;
  }

  function missingCount() {
    return state.wallpapers.filter((w) => w.missing).length;
  }

  function isSettingsOpen() {
    return !$("settings-modal").classList.contains("hidden");
  }

  function closeSettingsModal() {
    $("settings-modal").classList.add("hidden");
  }

  function openSettingsModal() {
    $("settings-modal").classList.remove("hidden");
  }

  function isEditableTarget(el) {
    if (!el) return false;
    if (el.isContentEditable) return true;
    const tag = el.tagName;
    if (tag === "TEXTAREA") return true;
    if (tag === "INPUT") {
      const t = (el.type || "").toLowerCase();
      return !["checkbox", "radio", "range", "button", "submit"].includes(t);
    }
    return false;
  }

  function isInteractiveTarget(el) {
    if (!el) return false;
    if (isEditableTarget(el)) return true;
    const tag = el.tagName;
    return (
      tag === "BUTTON" ||
      tag === "SELECT" ||
      tag === "INPUT" ||
      tag === "A" ||
      !!el.closest("button, select, label")
    );
  }

  function renderStatus() {
    const pill = $("status-pill");
    const dot = $("status-dot");
    pill.className = "status-pill";
    if (dot) dot.className = "status-dot";
    pill.title = state.last_error || "";

    if (state.has_live) {
      if (state.pause_reason === "none") {
        pill.textContent = "Live · Playing";
        pill.classList.add("live");
        if (dot) dot.classList.add("live");
      } else {
        const labelMap = {
          manual: "Paused",
          fullscreen: "Paused · Fullscreen",
          battery: "Paused · Battery",
          session_locked: "Paused · Locked",
          suspended: "Paused · Sleep",
        };
        pill.textContent = labelMap[state.pause_reason] || "Paused";
        pill.classList.add("paused");
      }
      return;
    }

    if (state.last_error) {
      pill.textContent = "Attention Needed";
      pill.classList.add("paused");
    } else if (state.active_wallpaper_id) {
      pill.textContent = "Static · 0% GPU";
    } else {
      pill.textContent = "Idle";
    }
  }

  function renderFeedbackBanners() {
    const missing = missingCount();
    const banner = $("error-banner");
    const msgEl = $("error-message");
    const rescanInBanner = $("error-rescan-btn");
    const strip = $("missing-strip");
    const stripText = $("missing-strip-text");

    if (state.last_error) {
      msgEl.textContent = state.last_error;
      banner.classList.remove("hidden");
      rescanInBanner.classList.toggle("hidden", missing === 0);
      strip.classList.add("hidden");
    } else {
      banner.classList.add("hidden");
      rescanInBanner.classList.add("hidden");
      if (missing > 0) {
        stripText.textContent =
          missing === 1
            ? "1 wallpaper file is missing or on a disconnected drive."
            : `${missing} wallpaper files are missing or on disconnected drives.`;
        strip.classList.remove("hidden");
      } else {
        strip.classList.add("hidden");
      }
    }
  }

  function renderPlatform() {
    const p = state.platform || {};
    const os = p.os || "desktop";
    const osLabel = p.os_label || "Desktop";
    const engineLabel = p.engine_label || "Native Engine";
    const version = state.app_version ? `v${state.app_version}` : "";

    $("empty-headline").textContent = `Motion & Stillness for ${osLabel}`;
    $("empty-engine-tag").textContent =
      os === "windows" ? "Direct3D 11" : os === "linux" ? "X11 / wlroots" : "Native Desktop";
    $("empty-power-tag").textContent = p.supports_live ? "Auto-Pause" : "Static Wallpapers";
    $("search-input").placeholder = os === "macos" ? "Search (⌘F)" : "Search (Ctrl+F)";

    const startupTitle = $("startup-title");
    const startupDesc = $("startup-desc");
    if (os === "windows") {
      startupTitle.textContent = "Launch on Windows startup";
      startupDesc.textContent = "Starts Bloom Live Wallpaper Studio minimized in the system tray";
    } else if (os === "linux") {
      startupTitle.textContent = "Launch on desktop login";
      startupDesc.textContent = "Launches Bloom Live Wallpaper Studio automatically on desktop login (XDG autostart)";
    } else {
      startupTitle.textContent = "Launch on login";
      startupDesc.textContent = `Startup registration is not enabled automatically on ${osLabel}`;
    }

    const setSupported = (rowId, inputId, supported, descId, descText) => {
      const row = $(rowId);
      const input = $(inputId);
      row.classList.toggle("disabled", !supported);
      input.disabled = !supported;
      if (descId && descText) {
        $(descId).textContent = descText;
      }
    };

    setSupported("setting-row-startup", "opt-startup", !!p.supports_startup, null, null);
    setSupported(
      "setting-row-fullscreen",
      "opt-fullscreen",
      !!p.supports_fullscreen_pause,
      "fullscreen-desc",
      p.supports_fullscreen_pause
        ? "Pauses video playback when a game or fullscreen app is active"
        : `Fullscreen auto-pause is not supported on ${osLabel}`
    );
    setSupported(
      "setting-row-battery",
      "opt-battery",
      !!p.supports_battery_pause,
      "battery-desc",
      p.supports_battery_pause
        ? "Saves battery when unplugged or in Energy Saver"
        : `Battery status monitoring is not supported on ${osLabel}`
    );
    setSupported(
      "setting-row-eco",
      "opt-eco",
      !!p.supports_eco_fps,
      "eco-desc",
      p.supports_eco_fps
        ? "Halves desktop composition wakeups for ultra-low CPU & battery use"
        : `30 FPS eco pacing applies to the Windows D3D11 engine (${osLabel} uses native backend)`
    );
    setSupported(
      "setting-row-all-monitors",
      "opt-all-monitors",
      !!p.supports_per_monitor,
      "all-monitors-desc",
      p.supports_per_monitor
        ? "Turn off to assign wallpapers per monitor"
        : `Per-display assignment requires Windows (${osLabel} applies across displays)`
    );
    setSupported(
      "setting-row-start-min",
      "opt-start-min",
      !!p.supports_tray,
      "start-min-desc",
      p.supports_tray
        ? "Keep this window closed on launch"
        : `System tray background mode is only available on Windows (${osLabel} opens Studio on launch)`
    );

    const liveControlsHidden = p.supports_live === false;
    $("clear-btn").classList.toggle("hidden", liveControlsHidden);
    $("play-pause-btn").classList.toggle("hidden", liveControlsHidden);
    $("mute-btn").classList.toggle("hidden", liveControlsHidden);
    $("volume-slider").classList.toggle("hidden", liveControlsHidden);

    const trayHint = p.supports_tray
      ? "Closing this window releases UI memory while your wallpaper keeps running in the system tray."
      : "Your desktop wallpaper persists after closing this window.";
    const verLabel = version ? `Bloom Live Wallpaper Studio ${version}` : "Bloom Live Wallpaper Studio";
    $("setting-about").textContent = `${verLabel} · ${engineLabel} on ${osLabel}. ${trayHint}`;

    const ecoBtn = $("eco-pill-btn");
    if (ecoBtn) {
      ecoBtn.classList.toggle("hidden", !p.supports_eco_fps);
      ecoBtn.classList.toggle("active", !!state.settings.eco_mode);
      ecoBtn.setAttribute("aria-pressed", state.settings.eco_mode ? "true" : "false");
      ecoBtn.textContent = state.settings.eco_mode ? "Eco · 30 FPS" : "Eco";
    }
  }

  function renderMonitors() {
    const sel = $("monitor-select");
    const prev = selectedMonitor;
    sel.replaceChildren();

    if (state.settings.apply_to_all || !state.platform.supports_per_monitor) {
      const opt = document.createElement("option");
      opt.value = "all";
      opt.textContent = `All Displays (${state.monitors.length || 1})`;
      sel.appendChild(opt);
      selectedMonitor = "all";
    } else {
      state.monitors.forEach((m, idx) => {
        const opt = document.createElement("option");
        opt.value = m.id;
        opt.textContent = `Display ${idx + 1} (${m.width}×${m.height})${m.is_primary ? " · Primary" : ""}`;
        sel.appendChild(opt);
      });
      if (state.monitors.some((m) => m.id === prev)) {
        selectedMonitor = prev;
      } else if (state.monitors.length > 0) {
        selectedMonitor = state.monitors[0].id;
      }
      sel.value = selectedMonitor;
    }

    renderMonitorStrip();
  }

  function renderMonitorStrip() {
    const strip = $("monitor-strip");
    const countBadge = $("nav-screen-count");
    const syncBtn = $("sync-all-btn");
    const hint = $("desk-hint");
    const monitors = state.monitors || [];

    if (countBadge) {
      countBadge.textContent = String(monitors.length || 1);
    }

    if (syncBtn) {
      syncBtn.classList.toggle("hidden", monitors.length < 2 || !state.platform.supports_per_monitor);
      syncBtn.classList.toggle("active", !!state.settings.apply_to_all);
      syncBtn.textContent = state.settings.apply_to_all ? "Sync All: On" : "Sync All";
    }

    if (!strip) return;
    if (monitors.length === 0) {
      strip.classList.add("hidden");
      strip.replaceChildren();
      return;
    }

    strip.classList.remove("hidden");
    strip.replaceChildren();

    const maxW = Math.max(...monitors.map((m) => m.width || 1920), 1920);
    const _unused = maxW;

    if (hint) {
      if (state.settings.apply_to_all || monitors.length === 1) {
        hint.textContent =
          monitors.length > 1
            ? state.has_live
              ? "Synced · 1 Shared Decoder"
              : "Synced · All displays"
            : "Click any wallpaper below to apply";
      } else {
        const idx = monitors.findIndex((m) => m.id === selectedMonitor);
        hint.textContent =
          idx >= 0
            ? `Targeting Display ${idx + 1} · Drag any wallpaper onto a card`
            : "Click or drop onto a display card";
      }
    }

    monitors.forEach((m, idx) => {
      const assignedId = state.settings.apply_to_all
        ? state.active_wallpaper_id
        : state.per_monitor[m.id] || state.active_wallpaper_id;
      const wp = state.wallpapers.find((w) => w.id === assignedId) || null;
      const isSelected =
        state.settings.apply_to_all || selectedMonitor === m.id || monitors.length === 1;

      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = `bento-display-card${isSelected ? " active" : ""}`;
      btn.title = `Target Display ${idx + 1} (${m.width}×${m.height})`;

      const thumb = document.createElement("div");
      thumb.className = "display-thumb";
      const tUrl = thumbUrl(wp);
      if (tUrl) {
        const img = document.createElement("img");
        img.src = tUrl;
        img.alt = wp ? wp.name : "";
        thumb.appendChild(img);
      } else {
        thumb.textContent = wp ? (wp.kind === "video" ? "LIVE" : "STATIC") : "Empty";
      }
      btn.appendChild(thumb);

      const meta = document.createElement("div");
      meta.className = "display-meta";

      const title = document.createElement("div");
      title.className = "display-title";
      title.textContent = `Display ${idx + 1}${m.is_primary ? " · Primary" : ""}`;
      meta.appendChild(title);

      const res = document.createElement("div");
      res.className = "display-res";
      const statusTag = wp
        ? wp.kind === "video"
          ? state.pause_reason === "none"
            ? "Live"
            : "Paused"
          : "Static"
        : "Empty";
      res.textContent = `${m.width}×${m.height} · ${statusTag}`;
      meta.appendChild(res);

      const wpName = document.createElement("div");
      wpName.className = "display-wp";
      wpName.textContent = wp ? wp.name : "Click a wallpaper to assign";
      meta.appendChild(wpName);

      btn.appendChild(meta);

      btn.onclick = () => {
        if (!state.platform.supports_per_monitor || monitors.length < 2) return;
        selectedMonitor = m.id;
        if (state.settings.apply_to_all) {
          post("update_settings", { apply_to_all: false });
        } else {
          renderMonitors();
          renderGrid();
          renderDock();
        }
      };

      // Drag-and-drop wallpaper card straight onto a display card
      btn.ondragover = (e) => {
        if (e.dataTransfer && Array.from(e.dataTransfer.types).includes("application/x-bloom-wp")) {
          e.preventDefault();
          btn.classList.add("drag-target");
        }
      };
      btn.ondragleave = () => {
        btn.classList.remove("drag-target");
      };
      btn.ondrop = (e) => {
        const wpId = e.dataTransfer ? e.dataTransfer.getData("application/x-bloom-wp") : "";
        btn.classList.remove("drag-target");
        if (!wpId) return;
        e.preventDefault();
        e.stopPropagation();
        selectedMonitor = m.id;
        if (state.settings.apply_to_all && monitors.length > 1 && state.platform.supports_per_monitor) {
          post("update_settings", { apply_to_all: false });
        }
        post("apply", {
          id: wpId,
          monitor_id: monitors.length > 1 && state.platform.supports_per_monitor ? m.id : null,
        });
      };

      strip.appendChild(btn);
    });
  }

  function renderGrid() {
    const grid = $("grid");
    const empty = $("empty-state");
    const activeItem = getActiveForSelection();

    const items = state.wallpapers.filter((item) => {
      if (filter !== "all" && item.kind !== filter) return false;
      if (query && !item.name.toLowerCase().includes(query)) return false;
      return true;
    });

    if (state.wallpapers.length === 0) {
      lastGridKey = "";
      grid.replaceChildren();
      empty.classList.remove("hidden");
      return;
    }

    empty.classList.add("hidden");

    const gridKey = [
      filter,
      query,
      state.platform.supports_live === false ? "0" : "1",
      activeItem ? activeItem.id : "",
      ...items.map((i) => `${i.id}:${i.thumb_name || ""}:${i.missing ? 1 : 0}:${i.kind}`),
    ].join("|");

    if (gridKey === lastGridKey && grid.childElementCount === items.length) {
      return;
    }
    lastGridKey = gridKey;
    grid.replaceChildren();

    items.forEach((item) => {
      const isActive = activeItem && activeItem.id === item.id;
      const card = document.createElement("div");
      card.className = `card${isActive ? " active" : ""}${item.missing ? " missing" : ""}`;
      card.tabIndex = 0;
      card.draggable = !item.missing;
      card.ondragstart = (e) => {
        if (item.missing || !e.dataTransfer) return;
        e.dataTransfer.setData("application/x-bloom-wp", item.id);
        e.dataTransfer.effectAllowed = "copy";
      };

      const applyCard = () => {
        post("apply", {
          id: item.id,
          monitor_id: state.settings.apply_to_all ? null : selectedMonitor,
        });
      };

      card.onclick = applyCard;
      card.onkeydown = (e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          applyCard();
        }
      };

      const wrap = document.createElement("div");
      wrap.className = "thumb-wrap";

      const url = thumbUrl(item);
      if (url) {
        const img = document.createElement("img");
        img.src = url;
        img.loading = "lazy";
        img.alt = item.name;
        wrap.appendChild(img);
      } else {
        const fb = document.createElement("div");
        fb.className = "thumb-fallback";
        fb.textContent = item.missing
          ? "MISSING FILE"
          : item.kind === "video"
          ? "LIVE VIDEO"
          : "IMAGE";
        wrap.appendChild(fb);
      }

      const unsupportedLive = item.kind === "video" && state.platform.supports_live === false;
      const badge = document.createElement("span");
      if (item.missing) {
        badge.className = "kind-badge missing";
        badge.textContent = "MISSING";
      } else if (unsupportedLive) {
        badge.className = "kind-badge missing";
        badge.textContent = "UNSUPPORTED";
      } else {
        badge.className = `kind-badge ${item.kind}`;
        badge.textContent = item.kind === "video" ? "LIVE" : "STATIC";
      }
      wrap.appendChild(badge);

      if (item.missing) {
        const locateBtn = document.createElement("button");
        locateBtn.className = "locate-btn";
        locateBtn.title = "Locate moved or replacement source file";
        locateBtn.textContent = "Locate";
        locateBtn.onclick = (e) => {
          e.stopPropagation();
          post("relocate", { id: item.id });
        };
        wrap.appendChild(locateBtn);
      }

      const rm = document.createElement("button");
      rm.className = "remove-btn";
      rm.title = "Remove from library";
      rm.setAttribute("aria-label", `Remove ${item.name}`);
      rm.textContent = "✕";
      rm.onclick = (e) => {
        e.stopPropagation();
        post("remove", { id: item.id });
      };
      wrap.appendChild(rm);

      const footer = document.createElement("div");
      footer.className = "card-footer";

      const titleGroup = document.createElement("div");
      titleGroup.className = "card-title-group";

      const title = document.createElement("div");
      title.className = "card-title";
      title.textContent = item.name;
      titleGroup.appendChild(title);

      if (item.missing) {
        const sub = document.createElement("div");
        sub.className = "card-subtitle";
        sub.textContent = "File missing — Locate or reconnect drive";
        titleGroup.appendChild(sub);
      }

      footer.appendChild(titleGroup);

      if (isActive) {
        const dot = document.createElement("div");
        dot.className = "active-dot";
        footer.appendChild(dot);
      }

      card.appendChild(wrap);
      card.appendChild(footer);
      grid.appendChild(card);
    });
  }

  function renderDock() {
    const active = getActiveForSelection();
    $("dock-title").textContent = active ? active.name : "No wallpaper active";

    const thumbImg = $("dock-thumb-img");
    const heroEmpty = $("hero-empty");
    const url = thumbUrl(active);
    if (url) {
      thumbImg.src = url;
      thumbImg.classList.remove("hidden");
      if (heroEmpty) heroEmpty.classList.add("hidden");
      updateAdaptiveGlow(url);
    } else {
      thumbImg.removeAttribute("src");
      thumbImg.classList.add("hidden");
      if (heroEmpty) heroEmpty.classList.remove("hidden");
    }

    // Query strictly .fit-opt so .theme-opt controls are never touched
    document.querySelectorAll(".fit-opt").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.fit === state.settings.fit_mode);
    });

    const playBtn = $("play-pause-btn");
    const muteBtn = $("mute-btn");
    const volSlider = $("volume-slider");

    playBtn.disabled = !state.has_live;
    muteBtn.disabled = !state.has_live;
    volSlider.disabled = !state.has_live;

    playBtn.textContent = state.pause_reason === "none" ? "Pause" : "Resume";
    muteBtn.textContent = state.settings.muted ? "Muted" : "Audio On";
    volSlider.value = Math.round((state.settings.volume ?? 0.4) * 100);
  }

  function renderTheme() {
    const theme = state.settings.theme === "light" ? "light" : "dark";
    document.documentElement.setAttribute("data-theme", theme);
    $("theme-icon-sun").classList.toggle("hidden", theme === "light");
    $("theme-icon-moon").classList.toggle("hidden", theme === "dark");
    document.querySelectorAll(".theme-opt").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.themeOpt === theme);
    });
  }

  function renderSettings() {
    $("opt-startup").checked = !!state.settings.launch_on_startup;
    $("opt-fullscreen").checked = !!state.settings.pause_on_fullscreen;
    $("opt-battery").checked = !!state.settings.pause_on_battery;
    $("opt-eco").checked = !!state.settings.eco_mode;
    $("opt-all-monitors").checked = !!state.settings.apply_to_all;
    $("opt-start-min").checked = !!state.settings.start_minimized;
  }

  function renderUpdates() {
    const upd = state.updater || {};
    const st = upd.state || { status: "idle" };
    const cfg = upd.config || { auto_check: "daily" };
    const curVer = state.app_version ? `v${state.app_version}` : "";

    $("update-meta-line").textContent = `${curVer} · ${upd.install_mode_label || "Desktop Build"}`;
    $("opt-update-freq").value = cfg.auto_check || "daily";

    const checkBtn = $("update-check-btn");
    const statusText = $("update-status-text");
    const notesEl = $("update-notes");
    const progWrap = $("update-progress-wrap");
    const progFill = $("update-progress-fill");
    const progLabel = $("update-progress-label");
    const actionsEl = $("update-actions");
    const dlBtn = $("update-download-btn");
    const instBtn = $("update-install-btn");
    const cancelBtn = $("update-cancel-btn");
    const skipBtn = $("update-skip-btn");
    const strip = $("update-strip");
    const stripText = $("update-strip-text");

    notesEl.classList.add("hidden");
    progWrap.classList.add("hidden");
    actionsEl.classList.add("hidden");
    dlBtn.classList.add("hidden");
    instBtn.classList.add("hidden");
    cancelBtn.classList.add("hidden");
    skipBtn.classList.add("hidden");
    strip.classList.add("hidden");

    const busy =
      st.status === "checking" || st.status === "downloading" || st.status === "verifying";
    checkBtn.disabled = busy;
    $("opt-update-freq").disabled = busy;

    const fmtMb = (b) => `${(b / (1024 * 1024)).toFixed(2)} MB`;

    switch (st.status) {
      case "not_configured":
        statusText.textContent = st.reason || "Updates are not configured for this build.";
        break;
      case "checking":
        statusText.textContent = "Checking signed release manifest…";
        break;
      case "up_to_date":
        statusText.textContent = `You are running the latest version (${curVer}).`;
        break;
      case "available":
        statusText.textContent = `Update available: v${st.version} (${fmtMb(st.asset_size || 0)})`;
        if (st.release_notes) {
          notesEl.textContent = st.release_notes;
          notesEl.classList.remove("hidden");
        }
        actionsEl.classList.remove("hidden");
        dlBtn.classList.remove("hidden");
        skipBtn.classList.remove("hidden");
        stripText.textContent = `Bloom Live Wallpaper Studio v${st.version} is available.`;
        strip.classList.remove("hidden");
        break;
      case "downloading": {
        const total = st.total_bytes || 0;
        const rec = st.received_bytes || 0;
        const pct = total > 0 ? Math.min(100, Math.round((rec / total) * 100)) : 0;
        statusText.textContent = `Downloading verified v${st.version}…`;
        progFill.style.width = `${pct}%`;
        progLabel.textContent = total > 0 ? `${pct}% (${fmtMb(rec)} / ${fmtMb(total)})` : fmtMb(rec);
        progWrap.classList.remove("hidden");
        actionsEl.classList.remove("hidden");
        cancelBtn.classList.remove("hidden");
        break;
      }
      case "verifying":
        statusText.textContent = `Verifying SHA-256 integrity for v${st.version}…`;
        progFill.style.width = "100%";
        progWrap.classList.remove("hidden");
        break;
      case "ready_to_install":
        statusText.textContent = st.action_hint || `v${st.version} verified and ready to install.`;
        actionsEl.classList.remove("hidden");
        instBtn.textContent = st.can_auto_install ? "Install & Restart" : "Open Verified Download";
        instBtn.classList.remove("hidden");
        break;
      case "cancelled":
        statusText.textContent = "Update download cancelled. Temporary files removed.";
        break;
      case "error":
        statusText.textContent = `Update failed: ${st.message || "Unknown error"}`;
        break;
      default:
        statusText.textContent = `Current version ${curVer} · Click Check for Updates to check signed releases.`;
        break;
    }
  }

  function renderAll() {
    renderTheme();
    renderPlatform();
    renderStatus();
    renderFeedbackBanners();
    renderMonitors();
    renderGrid();
    renderDock();
    renderSettings();
    renderUpdates();
  }

  window.__AURAPAPER_SYNC__ = (next) => {
    state = next;
    renderAll();
  };

  window.__AURAPAPER_DRAG__ = (active) => {
    $("drop-overlay").classList.toggle("hidden", !active);
  };

  // Wire controls
  document.querySelectorAll(".filter-btn").forEach((btn) => {
    btn.onclick = () => {
      filter = btn.dataset.filter;
      document.querySelectorAll(".filter-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      renderGrid();
    };
  });

  $("search-input").oninput = (e) => {
    query = e.target.value.trim().toLowerCase();
    renderGrid();
  };

  $("add-btn").onclick = () => post("pick_files");
  $("empty-add-btn").onclick = () => post("pick_files");
  $("eco-pill-btn").onclick = () =>
    post("update_settings", { eco_mode: !state.settings.eco_mode });

  $("sync-all-btn").onclick = () => {
    const nextAll = !state.settings.apply_to_all;
    if (nextAll) {
      selectedMonitor = "all";
    } else if (state.monitors.length > 0 && selectedMonitor === "all") {
      selectedMonitor = state.monitors[0].id;
    }
    post("update_settings", { apply_to_all: nextAll });
  };

  document.querySelectorAll("[data-view]").forEach((btn) => {
    btn.onclick = () => {
      activeView = btn.dataset.view;
      document.querySelectorAll("[data-view]").forEach((b) => {
        b.classList.toggle("active", b === btn);
      });
      const shell = document.querySelector(".studio-shell");
      if (shell) {
        shell.classList.toggle("screens-mode", activeView === "screens");
      }
      renderMonitorStrip();
    };
  });
  $("error-dismiss-btn").onclick = () => post("dismiss_error");
  $("error-rescan-btn").onclick = () => post("rescan_missing");
  $("missing-rescan-btn").onclick = () => post("rescan_missing");

  $("monitor-select").onchange = (e) => {
    selectedMonitor = e.target.value;
    renderGrid();
    renderDock();
  };

  document.querySelectorAll(".fit-opt").forEach((btn) => {
    btn.onclick = () => post("update_settings", { fit_mode: btn.dataset.fit });
  });

  $("play-pause-btn").onclick = () => post("toggle_pause");
  $("mute-btn").onclick = () => post("update_settings", { muted: !state.settings.muted });
  $("volume-slider").oninput = (e) => {
    post("update_settings", { volume: Number(e.target.value) / 100 });
  };
  $("clear-btn").onclick = () => post("stop_live");

  $("theme-btn").onclick = () => {
    const next = state.settings.theme === "light" ? "dark" : "light";
    post("update_settings", { theme: next });
  };

  document.querySelectorAll(".theme-opt").forEach((btn) => {
    btn.onclick = () => post("update_settings", { theme: btn.dataset.themeOpt });
  });

  $("settings-btn").onclick = openSettingsModal;
  $("settings-close").onclick = closeSettingsModal;
  document.querySelector(".modal-backdrop").onclick = closeSettingsModal;

  $("opt-startup").onchange = (e) =>
    post("update_settings", { launch_on_startup: e.target.checked });
  $("opt-fullscreen").onchange = (e) =>
    post("update_settings", { pause_on_fullscreen: e.target.checked });
  $("opt-battery").onchange = (e) =>
    post("update_settings", { pause_on_battery: e.target.checked });
  $("opt-eco").onchange = (e) =>
    post("update_settings", { eco_mode: e.target.checked });
  $("opt-all-monitors").onchange = (e) =>
    post("update_settings", { apply_to_all: e.target.checked });
  $("opt-start-min").onchange = (e) =>
    post("update_settings", { start_minimized: e.target.checked });

  $("opt-update-freq").onchange = (e) =>
    post("set_update_frequency", { frequency: e.target.value });
  $("update-check-btn").onclick = () => post("check_updates");
  $("update-download-btn").onclick = () => post("download_update");
  $("update-install-btn").onclick = () => post("install_update");
  $("update-cancel-btn").onclick = () => post("cancel_update");
  $("update-skip-btn").onclick = () => post("skip_update_version");
  $("update-strip-view").onclick = openSettingsModal;
  $("update-strip-skip").onclick = () => post("skip_update_version");

  // Prevent stuck drag overlay when focus leaves or drag cancels externally
  window.addEventListener("blur", () => window.__AURAPAPER_DRAG__(false));
  document.addEventListener("dragleave", (e) => {
    if (e.relatedTarget === null) {
      window.__AURAPAPER_DRAG__(false);
    }
  });

  // Keyboard interactions (respecting active text inputs and interactive controls)
  document.addEventListener("keydown", (e) => {
    const key = (e.key || "").toLowerCase();

    if ((e.ctrlKey || e.metaKey) && key === "f") {
      e.preventDefault();
      if (isSettingsOpen()) {
        closeSettingsModal();
      }
      const search = $("search-input");
      search.focus();
      search.select();
      return;
    }

    if (e.key === "Escape") {
      if (!$("drop-overlay").classList.contains("hidden")) {
        window.__AURAPAPER_DRAG__(false);
        return;
      }
      if (isSettingsOpen()) {
        closeSettingsModal();
        return;
      }
      const search = $("search-input");
      if (document.activeElement === search) {
        if (search.value) {
          search.value = "";
          query = "";
          renderGrid();
        } else {
          search.blur();
        }
      }
      return;
    }

    if ((e.code === "Space" || e.key === " ") && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (isSettingsOpen() || isInteractiveTarget(e.target)) {
        return;
      }
      if (state.has_live) {
        e.preventDefault();
        post("toggle_pause");
      }
    } else if (key === "m" && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (isSettingsOpen() || isInteractiveTarget(e.target)) {
        return;
      }
      if (state.has_live) {
        e.preventDefault();
        post("update_settings", { muted: !state.settings.muted });
      }
    } else if (key === "g" && !e.ctrlKey && !e.metaKey && !e.altKey) {
      if (isSettingsOpen() || isInteractiveTarget(e.target)) {
        return;
      }
      if (state.platform.supports_eco_fps) {
        e.preventDefault();
        post("update_settings", { eco_mode: !state.settings.eco_mode });
      }
    }
  });

  post("ready");
})();
