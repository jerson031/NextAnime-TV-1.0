const { invoke } = window.__TAURI__.core;

let ANIMES = [];
let AIRING_CATALOG = [];
let TODAY_ANIMES = [];
let activeTab = "inicio";
let previousTabBeforeDetail = "inicio";
let savedCardIndexBeforeDetail = 0;

// Áreas de foco D-Pad:
// "sidebar" | "play" | "cards" | "filters" | "episodes" | "search_bar" | "detail"
let currentArea = "cards";
let cardIndex = 0;
let sideIndex = 0;
let filterIndex = 0;
let episodeIndex = 0;
let searchBarIndex = 0; // 0 = input, 1 = botón Buscar

// Sub-estado de navegación 2D dentro de #view-detail:
// "back" | "actions" | "ranges" | "grid"
let detailSection = "actions";
let detailActionIndex = 0;
let heroActionIndex = 0; // 0 = Ver detalles, 1 = + Mi lista
let detailRangeIndex = 0;
let detailGridIndex = 0;

let isSearching = false;
let isPlayerOpen = false;

let activeAnime = null;
let activeEpisodeNum = 1;
let totalSeasonEpisodes = 1;
let currentTracks = [];
let currentDuration = 0;

let loadDelayTimer = null;
let loadSecondsInterval = null;
let osdPollInterval = null;
let osdHideTimer = null;
let currentPlayAttemptId = 0;
let currentPlayingFullTitle = "";
let activeTvSelectEl = null;
let tvSelectOptionIndex = 0;

function openTvSelectDropdown(selectEl) {
  if (!selectEl || selectEl.tagName !== "SELECT") return;
  activeTvSelectEl = selectEl;
  tvSelectOptionIndex = Math.max(0, selectEl.selectedIndex);

  let modal = document.getElementById("cr-tv-dropdown");
  if (!modal) {
    modal = document.createElement("div");
    modal.id = "cr-tv-dropdown";
    modal.className = "cr-tv-dropdown hidden";
    modal.innerHTML =
      '<div class="cr-tv-dropdown-panel">' +
      '<div id="cr-tv-dropdown-header" class="cr-tv-dropdown-header">Seleccionar opción</div>' +
      '<div id="cr-tv-dropdown-list" class="cr-tv-dropdown-list"></div>' +
      "</div>";
    document.body.appendChild(modal);
  }

  const header = document.getElementById("cr-tv-dropdown-header");
  const list = document.getElementById("cr-tv-dropdown-list");
  const firstOpt = selectEl.options && selectEl.options[0];
  const firstText = firstOpt && firstOpt.textContent ? firstOpt.textContent : "Filtro";
  header.textContent = firstText.includes(":") ? firstText.split(":")[0] : "Seleccionar opción";


  list.innerHTML = "";
  Array.from(selectEl.options).forEach(function (opt, idx) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "cr-tv-dropdown-item" + (idx === selectEl.selectedIndex ? " active-opt" : "");
    btn.textContent = opt.textContent;
    btn.addEventListener("click", function () {
      selectEl.selectedIndex = idx;
      selectEl.dispatchEvent(new Event("change"));
      closeTvSelectDropdown();
    });
    list.appendChild(btn);
  });

  modal.classList.remove("hidden");
  updateTvDropdownFocus();
}

function updateTvDropdownFocus() {
  const items = document.querySelectorAll("#cr-tv-dropdown-list .cr-tv-dropdown-item");
  if (items.length === 0) return;
  tvSelectOptionIndex = Math.max(0, Math.min(tvSelectOptionIndex, items.length - 1));
  items.forEach((el, i) => el.classList.toggle("focused", i === tvSelectOptionIndex));
  items[tvSelectOptionIndex].scrollIntoView({ behavior: "smooth", block: "nearest" });
}

function closeTvSelectDropdown() {
  const modal = document.getElementById("cr-tv-dropdown");
  if (modal) modal.classList.add("hidden");
  activeTvSelectEl = null;
  updateFocus();
}


// --- NUEVO BLOQUE: MODAL SELECTOR DE FUENTES ---
let activeSourceModalContext = null; // { anime, epNum, maxKnownEp, candidates }
let sourceModalIndex = 0;

function formatSourceBadges(cand) {
  const resLabel = cand.resolution_score === 3 ? "1080p" : cand.resolution_score === 2 ? "720p" : "480p";
  const sizeLabel = cand.size_mb > 0 && cand.size_mb < 9000 ? cand.size_mb + " MB" : "Pack";
  const isDirect = cand.source === "BeatZ-Anime"; // enlace directo, sin torrent
  // Idioma según cuánta certeza hay: 100 = el nombre lo dice, 95 = multisub, 75-94 = posible (dual, multi-sub de grupos occidentales),
  // 70 = release de streaming (suele traer ES dentro del MKV, sin confirmar), el resto = inglés
  const s = cand.spanish_score;
  let lang = "";
  if (s >= 100) lang = '<span class="source-tag es">Subs ES</span>';
  else if (s >= 95) lang = '<span class="source-tag es">Multi-sub</span>';
  else if (s >= 75) lang = '<span class="source-tag es soft">Posible ES</span>';
  else if (s >= 70) lang = '<span class="source-tag es soft">Streaming · ES sin confirmar</span>';
  else lang = '<span class="source-tag en">Solo inglés</span>';
  if (cand.source === "nekoBT · Latino") lang = '<span class="source-tag es">🎧 Audio latino ✓ verificado</span>';
  else if (cand.source === "Nyaa · Latino") lang = '<span class="source-tag es">🎧 Audio latino</span>';
  else if (cand.latino_group) lang = '<span class="source-tag es">🎧 Grupo con latino confirmado</span>';
  else if (cand.possible_latino) lang = '<span class="source-tag es soft">🎧 Posible latino (multi-audio)</span>';
  let html = "";
  if (cand.other_episode) html += '<span class="source-tag dead">Otro episodio</span>';
  if (cand.is_cached) html += '<span class="source-tag cached">En caché</span>';
  else if (!isDirect && cand.seeders === 0) html += '<span class="source-tag dead">Nadie la comparte</span>';
  if (isDirect) html += '<span class="source-tag cached">Enlace directo</span>';
  html += lang;
  html += '<span class="source-tag">' + resLabel + "</span>";
  html += '<span class="source-tag dim">' + cand.source + " · " + (isDirect ? sizeLabel : sizeLabel + " · " + cand.seeders + (cand.seeders === 1 ? " persona" : " personas")) + "</span>";
  return html;
}

function openSourceSelectorModal(anime, epNum, maxKnownEp, candidates, reasonText, opts) {
  hideLoadingEvent();
  const isLatinoView = !!(opts && opts.latino);
  activeSourceModalContext = { anime, epNum, maxKnownEp, candidates: candidates || [], latino: isLatinoView };
  sourceModalIndex = 0;

  let modal = document.getElementById("cr-source-modal");
  if (!modal) {
    modal = document.createElement("div");
    modal.id = "cr-source-modal";
    modal.className = "tv-modal hidden";
    modal.innerHTML =
      '<div class="source-modal-box">' +
      '<div class="source-modal-header">' +
      '<div>' +
      '<h3 id="source-modal-title">Seleccionar Fuente</h3>' +
      '<div id="source-modal-sub" class="source-modal-sub">Elige un release (se guardará para próximas veces)</div>' +
      "</div>" +
      '<button id="source-modal-close-btn" class="osd-icon-btn">✕ Cerrar (Atrás)</button>' +
      "</div>" +
      '<div id="source-modal-list" class="source-modal-list"></div>' +
      "</div>";
    document.body.appendChild(modal);

    document.getElementById("source-modal-close-btn")?.addEventListener("click", closeSourceSelectorModal);
  }

  document.getElementById("source-modal-title").textContent =
    anime.title + " — " + episodeLabel(anime, epNum) + (isLatinoView ? " · Audio latino" : "");
  document.getElementById("source-modal-sub").textContent =
    reasonText || "Ordenado por porcentaje de coincidencia (▲ ▼ mover • OK elegir)";

  const listEl = document.getElementById("source-modal-list");
  listEl.innerHTML = "";

  // Modo audio latino activado: tarjeta extra arriba (el foco inicial sigue en la mejor fuente)
  const showLatinoBtn = crAudioModo() === "latino" && !isLatinoView;
  if (showLatinoBtn) {
    const lb = document.createElement("button");
    lb.type = "button";
    lb.className = "source-item-card";
    lb.innerHTML =
      '<div class="source-score-pill high">🎧</div>' +
      '<div class="source-item-info">' +
      '<div class="source-item-title">Buscar audio latino (beta)</div>' +
      '<div class="source-item-tags"><span class="source-tag es">Doblaje latino</span></div>' +
      "</div>";
    lb.addEventListener("click", function () { searchLatinoFromSelector(); });
    listEl.appendChild(lb);
    if (candidates && candidates.length > 0) sourceModalIndex = 1;
  }

  if (!candidates || candidates.length === 0) {
    listEl.innerHTML = '<p style="color:#aaa; padding:20px; text-align:center;">No se encontraron fuentes disponibles para este episodio.</p>';
  } else {
    candidates.forEach(function (cand, idx) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "source-item-card";
      const pctClass = cand.total_pct >= 80 ? "high" : "";
      btn.innerHTML =
        '<div class="source-score-pill ' + pctClass + '">' + cand.total_pct + "%</div>" +
        '<div class="source-item-info">' +
        '<div class="source-item-title">' + cand.title + "</div>" +
        '<div class="source-item-tags">' + formatSourceBadges(cand) + "</div>" +
        "</div>";

      btn.addEventListener("click", function () {
        confirmManualSourceSelection(cand);
      });
      listEl.appendChild(btn);
    });
  }

  modal.classList.remove("hidden");
  updateSourceModalFocus();
}

/* Grupos que ya subieron audio latino verificado (los aprende la app, se guardan en este equipo) */
const LATINO_GROUPS_KEY = "cr_latino_groups";

function latinoGroupOf(title) {
  const m = /^\s*\[([^\]]{2,40})\]/.exec(String(title || ""));
  return m ? m[1].trim().toLowerCase() : "";
}

// Grupos que se sabe que suben multi-audio con latino (verificado en nekoBT); la lista aprendida se suma a estos
const LATINO_GROUPS_SEED = ["varyg"];

function latinoGroupsRead() {
  let arr = [];
  try {
    const raw = JSON.parse(localStorage.getItem(LATINO_GROUPS_KEY) || "[]");
    if (Array.isArray(raw)) arr = raw.filter(function (g) { return typeof g === "string"; });
  } catch (_) { }
  LATINO_GROUPS_SEED.forEach(function (g) { if (arr.indexOf(g) < 0) arr.push(g); });
  return arr;
}

function latinoGroupsLearn(list) {
  try {
    const cur = latinoGroupsRead();
    let changed = false;
    (list || []).forEach(function (c) {
      if (c.source !== "nekoBT · Latino") return;
      const g = latinoGroupOf(c.title);
      if (g && cur.indexOf(g) < 0) { cur.push(g); changed = true; }
    });
    if (changed) localStorage.setItem(LATINO_GROUPS_KEY, JSON.stringify(cur.slice(-60)));
  } catch (_) { }
}

/* FLUJO AUDIO LATINO (solo si el ajuste está en "Audio latino"): busca versiones con doblaje latino
   y las mezcla con las fuentes normales ordenadas: verificado (nekoBT) > "latino" en el título >
   multi/dual audio (posible latino) > resto. Devuelve true si abrió el selector. */
async function openLatinoFlow(anime, epNum, maxEp, attemptId) {
  try {
    const statusEl = document.getElementById("load-status");
    if (statusEl) statusEl.textContent = "Buscando versiones con audio latino...";
    const [latinoList, normalList] = await Promise.all([
      invoke("search_latino_audio_sources", {
        title: anime.title,
        titleRomaji: anime.title_romaji,
        synonyms: anime.synonyms || [],
        episode: epNum,
      }).catch(function () { return []; }),
      invoke("search_episode_sources", {
        title: anime.title,
        titleRomaji: anime.title_romaji,
        synonyms: anime.synonyms || [],
        episode: epNum,
        year: anime.season_year || null,
        mediaFormat: movieModeFormat(anime),
      }).catch(function () { return []; }),
    ]);
    if (attemptId !== currentPlayAttemptId) return true; // cancelado: no seguir con el flujo normal
    const lat = latinoList || [];
    if (anime.id) latinoCacheSet(anime.id, lat.length);
    latinoGroupsLearn(lat);
    const knownGroups = latinoGroupsRead();
    const seen = new Set(lat.map(function (c) { return c.info_hash; }));
    const posiblesGrupo = [];
    const posibles = [];
    const resto = [];
    (normalList || []).forEach(function (c) {
      if (seen.has(c.info_hash)) return;
      seen.add(c.info_hash);
      if (/\bmulti(?![a-z])(?![\s._-]*sub)|\bdual\b|multi[\s._-]*audio/i.test(c.title || "")) { // "MultiSub" son subtítulos, no audio
        c.possible_latino = true;
        if (knownGroups.indexOf(latinoGroupOf(c.title)) >= 0) {
          c.latino_group = true;
          posiblesGrupo.push(c);
        } else {
          posibles.push(c);
        }
      } else {
        resto.push(c);
      }
    });
    const merged = lat.concat(posiblesGrupo, posibles, resto);
    if (merged.length === 0) return false; // nada: que siga el flujo normal y muestre su propio error
    const reason = lat.length > 0
      ? "Audio latino: elige una versión (las verificadas van primero)"
      : (posiblesGrupo.length + posibles.length) > 0
        ? "No hay audio latino confirmado. Los multi-audio pueden traerlo; si no, se usan subtítulos."
        : "No se encontró audio latino para este título. Puedes elegir otra fuente de la lista.";
    openSourceSelectorModal(anime, epNum, maxEp, merged, reason, { latino: true });
    return true;
  } catch (_) {
    return false; // ante cualquier fallo, flujo normal
  }
}

async function searchLatinoFromSelector() {
  const ctx = activeSourceModalContext;
  if (!ctx) return;
  const { anime, epNum, maxKnownEp } = ctx;
  const sub = document.getElementById("source-modal-sub");
  if (sub) sub.textContent = "Buscando versiones con audio latino...";
  try {
    const list = await invoke("search_latino_audio_sources", {
      title: anime.title,
      titleRomaji: anime.title_romaji,
      synonyms: anime.synonyms || [],
      episode: epNum,
    });
    if (anime.id) latinoCacheSet(anime.id, (list || []).length);
    if (!activeSourceModalContext) return; // se cerró mientras buscaba
    if (!list || list.length === 0) {
      if (sub) sub.textContent = "No se encontró audio latino para este título. Puedes elegir otra fuente de la lista.";
      return;
    }
    openSourceSelectorModal(
      anime, epNum, maxKnownEp, list,
      "Audio latino (beta): elige una versión • Atrás para volver",
      { latino: true }
    );
  } catch (err) {
    if (sub) sub.textContent = "No se pudo buscar audio latino: " + String(err || "");
  }
}

function updateSourceModalFocus() {
  const items = document.querySelectorAll("#source-modal-list .source-item-card");
  if (items.length === 0) {
    document.getElementById("source-modal-close-btn")?.classList.add("focused");
    return;
  }
  sourceModalIndex = Math.max(0, Math.min(sourceModalIndex, items.length - 1));
  items.forEach((el, i) => el.classList.toggle("focused", i === sourceModalIndex));
  items[sourceModalIndex].scrollIntoView({ behavior: "smooth", block: "nearest" });
}

function closeSourceSelectorModal() {
  const modal = document.getElementById("cr-source-modal");
  if (modal) modal.classList.add("hidden");
  activeSourceModalContext = null;
  updateFocus();
}

// ── SELECTOR DE SUBTÍTULOS (mismo mecanismo que "Cambiar fuente") ───────────
let activeSubModalContext = null; // { anime, epNum, startMs, options }
let subModalIndex = 0;

function escHtml(v) {
  return String(v == null ? "" : v)
    .replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;").replace(/'/g, "&#39;");
}

window.openSubtitlePickerForCurrentEpisode = function (startMs) {
  const np = readNowPlaying();
  let anime = np ? np.anime : null;
  let ep = np ? np.ep : 1;
  if (!anime && typeof activeAnime !== "undefined" && activeAnime) {
    anime = activeAnime;
    ep = activeEpisodeNum;
  }
  if (!anime) return;
  openSubtitlePicker(anime, ep, startMs || 0);
};

async function openSubtitlePicker(anime, epNum, startMs) {
  if (!anime || isSearching) return;
  const attemptId = ++currentPlayAttemptId;
  isSearching = true;
  showLoadingEvent(anime, epNum);
  const statusEl = document.getElementById("load-status");
  if (statusEl) statusEl.textContent = "Buscando subtítulos en todos los proveedores...";
  try {
    const options = await invoke("search_subtitle_options", {
      anilistId: anime.id || 0,
      title: anime.title,
      titleRomaji: anime.title_romaji || "",
      synonyms: anime.synonyms || [],
      episode: epNum,
    });
    if (attemptId !== currentPlayAttemptId) return;
    openSubtitleModal(anime, epNum, startMs, options || []);
  } catch (err) {
    if (attemptId !== currentPlayAttemptId) return;
    hideLoadingEvent();
    showTvAlert("Sin subtítulos", String(err || "No se encontraron subtítulos."));
  } finally {
    if (attemptId === currentPlayAttemptId) isSearching = false;
  }
}

function openSubtitleModal(anime, epNum, startMs, options) {
  hideLoadingEvent();
  activeSubModalContext = { anime, epNum, startMs, options };
  subModalIndex = 0;

  let modal = document.getElementById("cr-sub-modal");
  if (!modal) {
    modal = document.createElement("div");
    modal.id = "cr-sub-modal";
    modal.className = "tv-modal hidden";
    modal.innerHTML =
      '<div class="source-modal-box">' +
      '<div class="source-modal-header">' +
      "<div>" +
      '<h3 id="sub-modal-title">Seleccionar Subtítulo</h3>' +
      '<div id="sub-modal-sub" class="source-modal-sub"></div>' +
      "</div>" +
      '<button id="sub-modal-close-btn" class="osd-icon-btn">✕ Cerrar (Atrás)</button>' +
      "</div>" +
      '<div id="sub-modal-list" class="source-modal-list"></div>' +
      "</div>";
    document.body.appendChild(modal);
    document.getElementById("sub-modal-close-btn")?.addEventListener("click", closeSubtitleModal);
  }

  document.getElementById("sub-modal-title").textContent = anime.title + " — " + episodeLabel(anime, epNum);
  document.getElementById("sub-modal-sub").textContent =
    "Ordenados por coincidencia (▲ ▼ mover • OK elegir). Tu elección queda guardada para este episodio.";

  const listEl = document.getElementById("sub-modal-list");
  listEl.innerHTML = "";

  if (!options.length) {
    listEl.innerHTML =
      '<p style="color:#aaa; padding:20px; text-align:center;">No se encontraron subtítulos en español para este episodio.</p>';
  }

  options.forEach(function (opt) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "source-item-card";
    const pctClass = opt.score >= 80 ? "high" : "";
    const tags =
      '<span class="source-tag">' + escHtml(opt.provider) + "</span>" +
      '<span class="source-tag">' + escHtml(String(opt.format || "").toUpperCase()) + "</span>" +
      '<span class="source-tag">' + opt.cues + " líneas</span>" +
      (opt.exact_file ? '<span class="source-tag ok">✔ Coincide con el archivo</span>' : "");
    const notes = (opt.notes || []).length
      ? '<div class="sub-preview warn">' + escHtml(opt.notes.join(" • ")) + "</div>"
      : "";
    const preview = (opt.preview || []).length
      ? '<div class="sub-preview">' + opt.preview.map(escHtml).join("<br>") + "</div>"
      : "";
    btn.innerHTML =
      '<div class="source-score-pill ' + pctClass + '">' + opt.score + "%</div>" +
      '<div class="source-item-info">' +
      '<div class="source-item-title">' + escHtml(opt.label) + "</div>" +
      '<div class="source-item-tags">' + tags + "</div>" + notes + preview +
      "</div>";
    btn.addEventListener("click", function () { applySubtitleOption(opt); });
    listEl.appendChild(btn);
  });

  const aiBtn = document.createElement("button");
  aiBtn.type = "button";
  aiBtn.className = "source-item-card";
  aiBtn.innerHTML =
    '<div class="source-item-info"><div class="source-item-title">🤖 Traducir con IA (inglés → español)</div>' +
    '<div class="sub-preview">Toma el subtítulo en inglés hecho para tu archivo y lo traduce. ' +
    "Tarda 30-60 s la primera vez; después queda guardado para este episodio.</div></div>";
  aiBtn.addEventListener("click", translateWithAi);
  listEl.appendChild(aiBtn);

  const reset = document.createElement("button");
  reset.type = "button";
  reset.className = "source-item-card";
  reset.innerHTML =
    '<div class="source-item-info"><div class="source-item-title">↺ Volver a selección automática</div>' +
    '<div class="sub-preview">Olvida tu elección guardada para este episodio.</div></div>';
  reset.addEventListener("click", resetSubtitleChoice);
  listEl.appendChild(reset);

  modal.classList.remove("hidden");
  updateSubModalFocus();
}

function updateSubModalFocus() {
  const items = document.querySelectorAll("#sub-modal-list .source-item-card");
  if (items.length === 0) {
    document.getElementById("sub-modal-close-btn")?.classList.add("focused");
    return;
  }
  subModalIndex = Math.max(0, Math.min(subModalIndex, items.length - 1));
  items.forEach((el, i) => el.classList.toggle("focused", i === subModalIndex));
  items[subModalIndex].scrollIntoView({ behavior: "smooth", block: "nearest" });
}

function closeSubtitleModal() {
  const modal = document.getElementById("cr-sub-modal");
  if (modal) modal.classList.add("hidden");
  activeSubModalContext = null;
  updateFocus();
}

async function translateWithAi() {
  if (!activeSubModalContext) return;
  const { anime, epNum, startMs } = activeSubModalContext;
  closeSubtitleModal();
  const attemptId = ++currentPlayAttemptId;
  isSearching = true;
  showLoadingEvent(anime, epNum);
  const statusEl = document.getElementById("load-status");
  if (statusEl) statusEl.textContent = "Buscando el subtítulo en inglés...";
  try {
    const opt = await invoke("ai_translate_subtitle", {
      anilistId: anime.id || 0,
      title: anime.title || anime.title_romaji || "",
      episode: epNum,
    });
    // Si el usuario canceló mientras tanto, la traducción igual queda guardada para la próxima
    if (attemptId !== currentPlayAttemptId) return;
    activeSubModalContext = { anime, epNum, startMs, options: [] };
    await applySubtitleOption(opt);
  } catch (err) {
    if (attemptId !== currentPlayAttemptId) return;
    hideLoadingEvent();
    showTvAlert("No se pudo traducir", String(err || "Error desconocido"));
  } finally {
    if (attemptId === currentPlayAttemptId) isSearching = false;
  }
}

async function applySubtitleOption(opt) {
  if (!activeSubModalContext || !opt) return;
  const { anime, epNum, startMs } = activeSubModalContext;
  closeSubtitleModal();
  showLoadingEvent(anime, epNum);
  const statusEl = document.getElementById("load-status");
  if (statusEl) statusEl.textContent = "Aplicando subtítulo...";
  try {
    await invoke("apply_subtitle_choice", {
      anilistId: anime.id || 0,
      episode: epNum,
      option: opt,
      startMs: startMs || 0,
    });
    // El reproductor ya se abrió (o se aplicó al MPV): la pantalla de carga debe cerrarse siempre.
    // Si queda visible, al volver del reproductor las teclas caen en el catálogo de abajo.
    hideLoadingEvent();
  } catch (err) {
    hideLoadingEvent();
    showTvAlert("No se pudo aplicar", String(err || "Error desconocido"));
  }
}

async function resetSubtitleChoice() {
  if (!activeSubModalContext) return;
  const { anime, epNum } = activeSubModalContext;
  closeSubtitleModal();
  try {
    await invoke("clear_subtitle_choice_cmd", { anilistId: anime.id || 0, episode: epNum });
    showTvAlert("Listo", "Se usará la selección automática la próxima vez que abras este episodio.");
  } catch (err) {
    showTvAlert("Error", String(err));
  }
}

/* =====================================================================
   HISTORIAL LOCAL Y RECOMENDACIONES
   Todo vive en localStorage (≈1 KB por anime, máximo 60 animes).
   ===================================================================== */
const HISTORY_KEY = "cr_history_v1";
const HISTORY_MAX = 60;
const RECO_CACHE_KEY = "cr_reco_v1";
const RECO_TTL_MS = 6 * 60 * 60 * 1000;
let historyMode = "viendo"; // "viendo" | "vistos" | "guardados"
function historyFilterIdx() { return historyMode === "guardados" ? 2 : historyMode === "vistos" ? 1 : 0; }
let RECO_LIST = [];

/* El WebView guarda localStorage con retraso y, si el proceso muere justo al abrir el reproductor,
   puede perder lo último. Por eso el historial y "ahora reproduciendo" se espejan en un archivo
   nativo (escritura inmediata) y se combinan al leer. */
function nativeWrite(name, value) {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.writeKv === "function") {
      window.AndroidExo.writeKv(name, value);
    }
  } catch (_) { }
}

function nativeRead(name) {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.readKv === "function") {
      return window.AndroidExo.readKv(name) || "";
    }
  } catch (_) { }
  return "";
}

function parseObj(raw) {
  try {
    const o = JSON.parse(raw || "{}");
    return o && typeof o === "object" ? o : {};
  } catch (_) {
    return {};
  }
}

function loadHistory() {
  let local = {};
  try { local = parseObj(localStorage.getItem(HISTORY_KEY)); } catch (_) { }
  const nat = parseObj(nativeRead("history"));
  const out = Object.assign({}, local);
  Object.keys(nat).forEach(function (k) {
    const n = nat[k];
    const l = out[k];
    if (!l || (n.updatedAt || 0) > (l.updatedAt || 0)) {
      out[k] = n;
    } else if (n.resume && (!l.resume || (n.resume.at || 0) > (l.resume.at || 0))) {
      l.resume = n.resume;
    }
  });
  return out;
}

/* ── Guardados ("+ Mi lista"): lista manual, aparte del historial ── */
const SAVED_KEY = "cr_saved_v1";
const SAVED_MAX = 200;

function loadSaved() {
  let local = {};
  try { local = parseObj(localStorage.getItem(SAVED_KEY)); } catch (_) { }
  const nat = parseObj(nativeRead("saved"));
  const out = Object.assign({}, local);
  Object.keys(nat).forEach(function (k) {
    if (!out[k] || (nat[k].at || 0) > (out[k].at || 0)) out[k] = nat[k];
  });
  return out;
}

function writeSaved(s) {
  const json = JSON.stringify(s);
  try { localStorage.setItem(SAVED_KEY, json); } catch (_) { }
  nativeWrite("saved", json);
}

function isSaved(animeId) {
  return !!(animeId && loadSaved()[String(animeId)]);
}

function savedRemove(animeId) {
  try {
    const s = loadSaved();
    if (!s[String(animeId)]) return;
    delete s[String(animeId)];
    writeSaved(s);
  } catch (_) { }
}

/* Guarda o quita un anime; devuelve true si quedó guardado */
function savedToggle(anime) {
  if (!anime || !anime.id) return false;
  const s = loadSaved();
  const key = String(anime.id);
  if (s[key]) {
    delete s[key];
    writeSaved(s);
    return false;
  }
  s[key] = { anime: slimAnime(anime), at: Date.now() };
  const keys = Object.keys(s);
  if (keys.length > SAVED_MAX) {
    keys.sort(function (a, b) { return s[a].at - s[b].at; })
      .slice(0, keys.length - SAVED_MAX)
      .forEach(function (k) { delete s[k]; });
  }
  writeSaved(s);
  return true;
}

function refreshSaveButtons() {
  const hero = document.getElementById("hero-save");
  if (hero) {
    const a = ANIMES.at(cardIndex);
    hero.textContent = a && isSaved(a.id) ? "✓ En mi lista" : "+ Mi lista";
  }
  const det = document.getElementById("detail-save-btn");
  if (det && currentDetailAnime) {
    det.textContent = isSaved(currentDetailAnime.id) ? "✓ En mi lista" : "+ Mi lista";
  }
}

function saveHistory(h) {
  const json = JSON.stringify(h);
  try { localStorage.setItem(HISTORY_KEY, json); } catch (_) { }
  nativeWrite("history", json);
}

function slimAnime(a) {
  return {
    id: a.id || 0,
    title: a.title || "",
    title_romaji: a.title_romaji || "",
    synonyms: (a.synonyms || []).slice(0, 6),
    cover: a.cover || "",
    banner: a.banner || "",
    desc: String(a.desc || "").slice(0, 320),
    genres: (a.genres || []).slice(0, 5),
    total_episodes: a.total_episodes || 0,
    aired_episodes: a.aired_episodes || 0,
    cover_small: a.cover_small || "",
    season_year: a.season_year || null,
    ep: "",
  };
}

/* Duración de un episodio cuando el reproductor aún no la informa (segundos):
   1) la que el propio reproductor midió antes para este anime (durMs, se guarda en el historial)
   2) los minutos por episodio de AniList (durMin / caché de la ficha). 0 = no hay estimación. */
const detailMinCache = new Map(); // id del anime -> minutos por episodio (AniList)
let estDurCache = { id: "", sec: 0, at: 0 };
function estimatedDurationSec(animeId) {
  const key = String(animeId || "");
  if (!key) return 0;
  const now = Date.now();
  if (estDurCache.id === key && now - estDurCache.at < 5000) return estDurCache.sec;
  let sec = 0;
  try {
    const e = loadHistory()[key];
    if (e && e.durMs > 0) sec = e.durMs / 1000;
    else if (e && e.durMin > 0) sec = e.durMin * 60;
  } catch (_) { }
  if (!(sec > 0)) {
    const m = detailMinCache.get(key);
    if (m > 0) sec = m * 60;
  }
  estDurCache = { id: key, sec: sec, at: now };
  return sec;
}

/* Guarda en el historial la duración real que midió el reproductor (para estimar la próxima vez) */
function learnDuration(animeId, durSec) {
  if (!animeId || !(durSec >= 120)) return;
  try {
    const h = loadHistory();
    const e = h[String(animeId)];
    if (!e) return;
    const ms = Math.round(durSec * 1000);
    if (e.durMs && Math.abs(e.durMs - ms) < 5000) return;
    e.durMs = ms;
    saveHistory(h);
    estDurCache = { id: "", sec: 0, at: 0 };
  } catch (_) { }
}

function isCompleted(entry) {
  const total = entry && entry.anime ? entry.anime.total_episodes || 0 : 0;
  return total > 0 && entry.lastEp >= total;
}

function recordWatch(anime, ep, maxEp) {
  if (!anime || !anime.id || !ep) return;
  try {
    const h = loadHistory();
    const key = String(anime.id);
    const prev = h[key] || {};
    const seen = Array.isArray(prev.seen) ? prev.seen.slice() : [];
    if (seen.indexOf(ep) < 0) seen.push(ep);
    h[key] = {
      anime: slimAnime(anime),
      lastEp: ep,
      maxEp: Math.max(maxEp || 0, ep, prev.maxEp || 0),
      seen: seen.slice(-400),
      updatedAt: Date.now(),
      resume: prev.resume || null,
      durMs: prev.durMs || 0,
      durMin: detailMinCache.get(key) || prev.durMin || 0,
    };
    const keys = Object.keys(h);
    if (keys.length > HISTORY_MAX) {
      keys
        .sort(function (a, b) { return h[a].updatedAt - h[b].updatedAt; })
        .slice(0, keys.length - HISTORY_MAX)
        .forEach(function (k) { delete h[k]; });
    }
    saveHistory(h);
    savedRemove(key); // ya lo está viendo: deja de estar en "Guardados"
    console.log("[CR hist] guardado " + key + " ep " + ep);
    try { localStorage.removeItem(RECO_CACHE_KEY); } catch (_) { } // el perfil cambió
  } catch (_) { }
}

function historyEntriesSorted() {
  return Object.values(loadHistory()).sort(function (a, b) { return b.updatedAt - a.updatedAt; });
}

function fillListGrid(gridId, list, emptyHtml) {
  const grid = document.getElementById(gridId);
  if (!grid) return;
  grid.innerHTML = list.length > 0 ? buildCardsHtml(list, true) : emptyHtml;
  bindCardClicks(grid, list);
  grid.scrollTop = 0;
}

function emptyStateHtml(title, text) {
  return (
    '<div class="empty-state"><div class="empty-title">' + title + "</div><p>" + text + "</p></div>"
  );
}

/* ── Mi lista: Viendo / Vistos ── */
function renderHistorialTab(restoreIdx) {
  const entries = historyEntriesSorted();
  const watching = entries.filter(function (e) { return !isCompleted(e); });
  const done = entries.filter(isCompleted);
  const savedEntries = Object.values(loadSaved())
    .filter(function (e) { return e && e.anime && e.anime.id; })
    .sort(function (a, b) { return (b.at || 0) - (a.at || 0); });

  const pills = document.getElementById("historial-pills");
  if (pills) {
    pills.innerHTML = "";
    [["viendo", "Viendo (" + watching.length + ")"], ["vistos", "Vistos (" + done.length + ")"], ["guardados", "Guardados (" + savedEntries.length + ")"]].forEach(function (p) {
      const b = document.createElement("button");
      b.className = "range-pill" + (historyMode === p[0] ? " active" : "");
      b.textContent = p[1];
      b.addEventListener("click", function () {
        historyMode = p[0];
        filterIndex = historyFilterIdx();
        renderHistorialTab();
        currentArea = "filters";
        updateFocus();
      });
      pills.appendChild(b);
    });
  }

  const source = historyMode === "guardados" ? savedEntries : historyMode === "vistos" ? done : watching;
  const list = source.map(function (e) {
    const label = historyMode === "guardados"
      ? "Guardado"
      : historyMode === "vistos"
      ? "✔ Completado"
      : "Ep. " + e.lastEp +
      (e.anime.total_episodes ? " de " + e.anime.total_episodes : "") +
      (e.resume && e.resume.ep === e.lastEp && e.resume.pos >= 30000 ? " • " + formatMs(e.resume.pos) : "");
    return Object.assign({}, e.anime, { _label: label });
  });
  ANIMES = list;
  fillListGrid(
    "historial-grid",
    list,
    emptyStateHtml(
      historyMode === "guardados" ? "No tienes animes guardados" : historyMode === "vistos" ? "Aún no terminas ningún anime" : "Nada en progreso",
      historyMode === "guardados"
        ? "Usa el botón \"+ Mi lista\" en un anime para guardarlo y verlo después."
        : historyMode === "vistos"
        ? "Los animes que llegues a su último episodio aparecerán aquí."
        : "Empieza a ver un anime y aparecerá aquí para continuarlo rápido."
    )
  );
  cardIndex = typeof restoreIdx === "number" ? Math.min(restoreIdx, Math.max(0, list.length - 1)) : 0;
  currentArea = list.length > 0 ? "cards" : "filters";
  if (currentArea === "filters") filterIndex = historyFilterIdx();
  updateFocus();
}

/* ── Para ti: recomendaciones por géneros de lo visto ── */
async function computeRecommendations() {
  const h = loadHistory();
  const entries = Object.values(h);
  const seenIds = new Set(Object.keys(h));
  const now = Date.now();
  const weights = {};
  entries.forEach(function (e) {
    const ageDays = (now - e.updatedAt) / 86400000;
    const w =
      (1 + Math.max(0, 1 - ageDays / 60)) *
      (isCompleted(e) ? 1.4 : 1) *
      (1 + Math.min((e.seen || []).length, 12) / 12);
    (e.anime.genres || []).forEach(function (g) { weights[g] = (weights[g] || 0) + w; });
  });
  const top = Object.entries(weights)
    .sort(function (a, b) { return b[1] - a[1]; })
    .slice(0, 3)
    .map(function (x) { return x[0]; });

  const sig = top.join("|") + ":" + entries.length;
  try {
    const cached = JSON.parse(localStorage.getItem(RECO_CACHE_KEY) || "null");
    if (cached && cached.sig === sig && now - cached.at < RECO_TTL_MS) return cached;
  } catch (_) { }

  const calls = [];
  if (top.length === 0) {
    calls.push(invoke("get_catalog_page", { page: 1, genre: "ALL", sort: "TRENDING", year: null, format: null }));
  } else {
    top.slice(0, 2).forEach(function (g) {
      calls.push(invoke("get_catalog_page", { page: 1, genre: g, sort: "SCORE", year: null, format: null }));
    });
    calls.push(invoke("get_catalog_page", { page: 1, genre: top[0], sort: "POPULAR", year: null, format: null }));
  }
  const results = await Promise.allSettled(calls);

  const byId = {};
  results.forEach(function (r) {
    if (r.status !== "fulfilled" || !Array.isArray(r.value)) return;
    r.value.forEach(function (a, pos) {
      if (!a || !a.id || seenIds.has(String(a.id))) return;
      let score = 0;
      (a.genres || []).forEach(function (g) { score += weights[g] || 0; });
      score += Math.max(0, 25 - pos) / 25; // pequeño bonus por posición
      if (byId[a.id]) byId[a.id].score += 1.5; // aparece en varias listas
      else byId[a.id] = { anime: a, score: score };
    });
  });

  const list = Object.values(byId)
    .sort(function (a, b) { return b.score - a.score; })
    .slice(0, 30)
    .map(function (x) { return slimAnime(x.anime); });

  const out = { sig: sig, at: now, top: top, list: list };
  try {
    localStorage.setItem(RECO_CACHE_KEY, JSON.stringify(out));
  } catch (_) { }
  return out;
}

async function openRecoTab(restoreIdx) {
  const grid = document.getElementById("reco-grid");
  const sub = document.getElementById("reco-sub");
  if (typeof restoreIdx === "number" && RECO_LIST.length > 0) {
    ANIMES = RECO_LIST;
    fillListGrid("reco-grid", RECO_LIST, "");
    cardIndex = Math.min(restoreIdx, RECO_LIST.length - 1);
    currentArea = "cards";
    updateFocus();
    return;
  }
  if (grid) grid.innerHTML = '<p class="loading-note">Preparando recomendaciones…</p>';
  ANIMES = [];
  currentArea = "sidebar";
  updateFocus();
  try {
    const res = await computeRecommendations();
    if (activeTab !== "recomendados") return;
    RECO_LIST = res.list || [];
    if (sub) {
      sub.textContent = res.top && res.top.length
        ? "Basado en lo que ves: " + res.top.join(" • ")
        : "Aún no hay historial: te muestro lo que está en tendencia";
    }
    ANIMES = RECO_LIST;
    fillListGrid(
      "reco-grid",
      RECO_LIST,
      emptyStateHtml("Sin recomendaciones por ahora", "Mira algún capítulo y vuelve: aprenderemos de tus gustos.")
    );
    cardIndex = 0;
    currentArea = RECO_LIST.length > 0 ? "cards" : "sidebar";
    updateFocus();
  } catch (err) {
    if (grid) grid.innerHTML = '<p class="loading-note">No se pudieron cargar las recomendaciones: ' + escHtml(err) + "</p>";
  }
}

/* =====================================================================
   VUELTA DESDE EL REPRODUCTOR: minuto guardado y "siguiente episodio"
   ===================================================================== */
function applyProgressRaw(raw) {
  // formato: "animeId|episodio|posMs|durMs"
  try {
    const parts = String(raw || "").split("|");
    if (parts.length < 4) return;
    const key = parts[0];
    const h = loadHistory();
    if (!h[key]) return;
    h[key].resume = {
      ep: parseInt(parts[1], 10) || 0,
      pos: parseInt(parts[2], 10) || 0,
      dur: parseInt(parts[3], 10) || 0,
      at: Date.now(),
    };
    const durMsReal = parseInt(parts[3], 10) || 0;
    if (durMsReal >= 120000) h[key].durMs = durMsReal; // el reproductor sí midió la duración: se aprende
    saveHistory(h);
    console.log("[CR hist] minuto " + key + " ep " + parts[1] + " pos " + parts[2]);
  } catch (_) { }
}

function getResumeMs(animeId, ep) {
  try {
    const e = loadHistory()[String(animeId)];
    const r = e && e.resume;
    if (!r || r.ep !== ep || r.pos < 30000) return 0;
    if (r.dur > 0 && r.pos > r.dur - 60000) return 0; // casi terminado: empieza de cero
    return Math.max(0, r.pos - 3000);
  } catch (_) {
    return 0;
  }
}

function formatMs(ms) {
  const t = Math.floor(ms / 1000);
  const m = Math.floor(t / 60);
  const s = t % 60;
  return m + ":" + (s < 10 ? "0" : "") + s;
}

// Log visible en logcat (etiqueta CR_TV) además de la consola
function crLog(msg) {
  try { console.log("[CR play] " + msg); } catch (_) { }
  try {
    if (window.AndroidExo && typeof window.AndroidExo.log === "function") window.AndroidExo.log(String(msg));
  } catch (_) { }
}

function playEpisodeFromPlayer(ep) {
  // Tras volver del reproductor se ignoran teclas hasta que empiece la búsqueda del nuevo episodio:
  // una pulsación suelta del control remoto no debe activar botones del catálogo (p. ej. "Ver Episodio 1")
  window.__crInputGuardUntil = Date.now() + 4000;
  window.__crLogKeysUntil = Date.now() + 10000;
  const np = readNowPlaying();
  crLog("playEpisodeFromPlayer ep=" + ep + " np.ep=" + (np ? np.ep : "null") + " np.max=" + (np ? np.max : "null"));
  if (!np || !np.anime) return;
  // Pantalla de carga inmediata: evita ver el catálogo mientras se busca el nuevo episodio
  try { showLoadingEvent(np.anime, ep, true); } catch (_) { }
  setTimeout(function () {
    iniciarReproduccion(np.anime, ep, np.max || ep);
  }, 300);
}

window.crHandleReturnFromPlayer = function () {
  const ex = window.AndroidExo;
  if (!ex) return;
  // Red de seguridad: si quedó una pantalla de carga huérfana, se cierra al volver del reproductor
  try {
    const ov = document.getElementById("loading-overlay");
    if (!isSearching && ov && ov.style.display !== "none") hideLoadingEvent();
  } catch (_) { }
  try {
    if (typeof ex.consumeProgress === "function") {
      const raw = ex.consumeProgress();
      if (raw) applyProgressRaw(raw);
    }
  } catch (_) { }
  try {
    if (typeof ex.consumePlayEpFlag === "function") {
      const ep = ex.consumePlayEpFlag();
      crLog("crHandleReturnFromPlayer flag=" + ep + " isSearching=" + isSearching);
      if (ep > 0) playEpisodeFromPlayer(ep);
    }
  } catch (_) { }
};

// ── Episodio en reproducción (persistente) ─────────────────────────────
// Se guarda al iniciar cada episodio. openAnimeDetail() reescribe
// "cr_last_detail_anime" con lastEp:1, así que no sirve para saber qué cap. se está viendo.
const NOW_PLAYING_KEY = "cr_now_playing";
const NOW_PLAYING_MAX_AGE_MS = 12 * 60 * 60 * 1000;

function saveNowPlaying(anime, ep, maxEp) {
  if (!anime || !ep) return;
  recordWatch(anime, ep, maxEp);
  const json = JSON.stringify({ anime: anime, ep: ep, max: maxEp || ep, savedAt: Date.now() });
  try { localStorage.setItem(NOW_PLAYING_KEY, json); } catch (_) { }
  nativeWrite("now_playing", json);
}

function readNowPlaying() {
  let best = null;
  const candidates = [];
  try { candidates.push(JSON.parse(localStorage.getItem(NOW_PLAYING_KEY) || "null")); } catch (_) { }
  try { candidates.push(JSON.parse(nativeRead("now_playing") || "null")); } catch (_) { }
  candidates.forEach(function (np) {
    if (np && np.anime && np.ep && Date.now() - (np.savedAt || 0) < NOW_PLAYING_MAX_AGE_MS) {
      if (!best || (np.savedAt || 0) > (best.savedAt || 0)) best = np;
    }
  });
  return best;
}

window.openSourcesForCurrentEpisode = function () {
  let targetAnime = null;
  let targetEp = 1;
  let targetMax = 1;

  const np = readNowPlaying();
  if (np) {
    targetAnime = np.anime;
    targetEp = np.ep;
    targetMax = np.max || np.ep;
  }

  if (!targetAnime) try {
    const detailSaved = JSON.parse(
      localStorage.getItem("cr_last_detail_anime") ||
      sessionStorage.getItem("cr_last_detail_anime") ||
      "null"
    );
    if (detailSaved && detailSaved.anime) {
      targetAnime = detailSaved.anime;
      targetEp = detailSaved.lastEp || 1;
      targetMax = detailSaved.anime.aired_episodes || detailSaved.anime.total_episodes || targetEp;
    }
  } catch (_) { }

  if (!targetAnime && activeAnime) {
    targetAnime = activeAnime;
    targetEp = activeEpisodeNum;
    targetMax = totalSeasonEpisodes;
  }

  if (targetAnime) {
    openManualSourcesForDetail(targetAnime, targetEp, targetMax);
  }
};


async function openManualSourcesForDetail(anime, epNum, maxEp) {
  if (!anime || isSearching) return;
  const attemptId = ++currentPlayAttemptId;
  isSearching = true;
  showLoadingEvent(anime, epNum);
  const statusEl = document.getElementById("load-status");
  if (statusEl) statusEl.textContent = "Buscando todas las fuentes disponibles...";

  try {
    const candidates = await invoke("search_episode_sources", {
      title: anime.title,
      titleRomaji: anime.title_romaji,
      synonyms: anime.synonyms || [],
      episode: epNum,
      year: anime.season_year || null, // <-- AQUÍ VA ESTA LÍNEA
      mediaFormat: movieModeFormat(anime),
    });
    if (attemptId !== currentPlayAttemptId) return;

    openSourceSelectorModal(
      anime,
      epNum,
      maxEp,
      candidates,
      "Elige la versión que quieres ver. Se recordará para la próxima vez:"
    );
  } catch (err) {
    if (attemptId !== currentPlayAttemptId) return;
    hideLoadingEvent();
    showTvAlert("Sin fuentes", String(err || "No se encontraron releases."));
  } finally {
    if (attemptId === currentPlayAttemptId) isSearching = false;
  }
}

async function confirmManualSourceSelection(cand) {
  if (!activeSourceModalContext || !cand) return;
  const { anime, epNum, maxKnownEp, latino } = activeSourceModalContext;
  closeSourceSelectorModal();

  const attemptId = ++currentPlayAttemptId;
  isSearching = true;
  currentPlayingFullTitle = anime.title + " — " + episodeLabel(anime, epNum);
  saveNowPlaying(anime, epNum, maxKnownEp);
  showLoadingEvent(anime, epNum);

  try {
    await invoke("play_and_save_source", {
      anilistId: anime.id || 0,
      title: anime.title,
      titleRomaji: anime.title_romaji,
      synonyms: anime.synonyms || [],
      episode: epNum,
      magnet: cand.magnet,
      infoHash: cand.info_hash,
      releaseTitle: cand.title,
      spanishScore: cand.spanish_score,
      mediaFormat: movieModeFormat(anime),
      audioMode: latino ? "latino" : null,
    });

    if (attemptId !== currentPlayAttemptId) return;
    activeAnime = anime;
    activeEpisodeNum = epNum;
    totalSeasonEpisodes = maxKnownEp || epNum;
    openPlayerOverlay(anime.title, epNum, anime);
  } catch (err) {
    if (attemptId !== currentPlayAttemptId) return;
    hideLoadingEvent();
    showTvAlert("Error con la fuente elegida", String(err || ""));
  } finally {
    if (attemptId === currentPlayAttemptId) {
      hideLoadingEvent();
      isSearching = false;
    }
  }
}


function formatTime(secs) {
  if (!secs || isNaN(secs) || secs < 0) return "0:00";
  const m = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return m + ":" + (s < 10 ? "0" : "") + s;
}

/* =====================================================================
   MODAL DE AVISO / ERROR PARA TV (REEMPLAZA A ALERT())
   ===================================================================== */
function showTvAlert(title, message) {
  const modal = document.getElementById("tv-alert-modal");
  if (!modal) return;
  document.getElementById("tv-alert-title").textContent = title || "Aviso";
  document.getElementById("tv-alert-message").textContent = message || "";
  modal.classList.remove("hidden");
  setTimeout(() => {
    document.getElementById("tv-alert-ok-btn")?.focus();
  }, 30);
}

function hideTvAlert() {
  const modal = document.getElementById("tv-alert-modal");
  if (!modal || modal.classList.contains("hidden")) return false;
  modal.classList.add("hidden");
  updateFocus();
  return true;
}

/* =====================================================================
   PANTALLA DE CARGA CON CANCELACIÓN SEGURA
   ===================================================================== */
function showLoadingEvent(animeOrTitle, epNum, immediate) {
  // Si ya había una pantalla de carga en marcha, apagamos sus temporizadores: si no, quedan
  // temporizadores "huérfanos" que reabren la pantalla y pelean entre sí (contador que sube y baja).
  if (loadDelayTimer) {
    clearTimeout(loadDelayTimer);
    loadDelayTimer = null;
  }
  if (loadSecondsInterval) {
    clearInterval(loadSecondsInterval);
    loadSecondsInterval = null;
  }
  const aiToast = document.getElementById("ai-sub-toast");
  if (aiToast) {
    aiToast.classList.add("hidden");
    aiToast.style.display = "";
  }
  const isObj = typeof animeOrTitle === "object" && animeOrTitle !== null;
  const title = isObj ? animeOrTitle.title : animeOrTitle;
  const coverUrl = isObj ? animeOrTitle.cover : "";
  const bannerUrl = isObj ? (animeOrTitle.banner || animeOrTitle.cover) : "";

  let overlay = document.getElementById("loading-overlay");
  if (!overlay) {
    overlay = document.createElement("div");
    overlay.id = "loading-overlay";
    overlay.style.cssText =
      "position: fixed; inset: 0; background: #0b0b0d; overflow: hidden;" +
      "display: none; flex-direction: column; align-items: center; justify-content: center;" +
      "z-index: 2000; color: white; font-family: sans-serif;";

    overlay.innerHTML =
      '<div id="load-bg-blur" style="position:absolute; inset:0; background-size:cover; background-position:center; opacity:0.22; z-index:0;"></div>' +
      '<div style="position:relative; z-index:1; display:flex; flex-direction:column; align-items:center; text-align:center; padding:24px; width:100%; max-width:540px;">' +
      '<img id="load-cover-img" src="" alt="" style="width:155px; height:225px; object-fit:cover; border-radius:10px; box-shadow:0 12px 35px rgba(0,0,0,0.85); border:2px solid rgba(var(--accent-rgb), 0.65); margin-bottom:20px; display:none;" />' +
      '<div style="width:42px; height:42px; border:4px solid rgba(255,255,255,0.18); border-top-color:var(--accent); border-radius:50%; animation: spin 0.9s linear infinite;"></div>' +
      '<h2 id="load-title" style="margin-top:16px; font-size:22px; text-shadow:0 2px 10px rgba(0,0,0,0.9);">Preparando episodio...</h2>' +
      '<p id="load-status" style="color:#e0e0e0; margin-top:8px; font-size:15px; font-weight:500;">Conectando...</p>' +
      '<p id="load-hint" style="color:#9aa0ad; margin-top:6px; font-size:13px; line-height:1.45; max-width:460px; display:none;"></p>' +
      '<div id="load-progress-wrap" style="width:100%; margin-top:16px; display:none;">' +
      '<div style="display:flex; justify-content:space-between; font-size:13px; font-weight:700; color:var(--accent); margin-bottom:6px;">' +
      '<span id="load-progress-step">Procesando...</span>' +
      '<span id="load-progress-pct">0%</span>' +
      '</div>' +
      '<div style="width:100%; height:8px; background:rgba(255,255,255,0.15); border-radius:6px; overflow:hidden;">' +
      '<div id="load-progress-bar" style="width:0%; height:100%; background:var(--accent); border-radius:6px; transition:width 0.25s ease;"></div>' +
      '</div>' +
      '</div>' +
      '<button id="load-cancel-btn" class="osd-icon-btn focused" style="margin-top:22px;">✕ Cancelar (Atrás)</button>' +
      "</div>" +
      "<style>@keyframes spin { to { transform: rotate(360deg); } }</style>";

    document.body.appendChild(overlay);

    document.getElementById("load-cancel-btn")?.addEventListener("click", async function () {
      hideLoadingEvent();
      await invoke("cancel_episode_load").catch(() => { });
      updateFocus();
    });
  }

  const bgBlur = document.getElementById("load-bg-blur");
  const coverImg = document.getElementById("load-cover-img");
  if (bgBlur) bgBlur.style.backgroundImage = bannerUrl ? "url('" + bannerUrl + "')" : "none";
  if (coverImg) {
    if (coverUrl) {
      coverImg.src = coverUrl;
      coverImg.style.display = "block";
    } else {
      coverImg.style.display = "none";
    }
  }

  let elapsed = 0;
  const revealLoading = function () {
    document.getElementById("load-title").textContent = title + " — " + (isObj ? episodeLabel(animeOrTitle, epNum) : "Episodio " + epNum);
    document.getElementById("load-status").textContent = "Buscando fuente 1080p y seleccionando subtítulos latinos...";
    overlay.style.display = "flex";
    document.getElementById("load-cancel-btn")?.focus();

    loadSecondsInterval = setInterval(function () {
      elapsed += 1;
      const statusEl = document.getElementById("load-status");
      const hintEl = document.getElementById("load-hint");
      if (!statusEl || statusEl.dataset.aiMode === "1") {
        if (hintEl) hintEl.style.display = "none";
        return;
      }
      // Si tarda mucho, se explica por qué y qué se puede hacer (que no parezca que se pegó)
      if (hintEl && elapsed >= 15) {
        hintEl.textContent = elapsed >= 40
          ? "Está tardando más de lo normal: puede que pocas personas compartan este episodio. Puedes cancelar (Atrás) y probar otra fuente desde el selector."
          : "Está tardando más de lo normal: puede que pocas personas compartan este episodio. Sigue en marcha.";
        hintEl.style.display = "block";
      }
      if (crModoSinTorbox()) {
        statusEl.textContent = elapsed >= 4
          ? "Buscando quién tiene el episodio y preparando el video (" + elapsed + "s)..."
          : "Conectando (" + elapsed + "s)...";
      } else if (elapsed >= 5) {
        statusEl.textContent = "Preparando el video (" + elapsed + "s)...";
      } else {
        statusEl.textContent = "Conectando enlace directo (" + elapsed + "s)...";
      }
    }, 1000);
  };
  // "immediate": al volver del reproductor se muestra al instante, sin dejar ver el catálogo
  if (immediate) {
    revealLoading();
  } else {
    loadDelayTimer = setTimeout(revealLoading, 300);
  }
}

function hideLoadingEvent() {
  currentPlayAttemptId++;
  isSearching = false;
  if (loadDelayTimer) {
    clearTimeout(loadDelayTimer);
    loadDelayTimer = null;
  }
  if (loadSecondsInterval) {
    clearInterval(loadSecondsInterval);
    loadSecondsInterval = null;
  }
  const statusEl = document.getElementById("load-status");
  if (statusEl) delete statusEl.dataset.aiMode;
  const hintEl = document.getElementById("load-hint");
  if (hintEl) {
    hintEl.style.display = "none";
    hintEl.textContent = "";
  }

  const wrap = document.getElementById("load-progress-wrap");
  const bar = document.getElementById("load-progress-bar");
  const pctEl = document.getElementById("load-progress-pct");
  if (wrap) wrap.style.display = "none";
  if (bar) bar.style.width = "0%";
  if (pctEl) pctEl.textContent = "0%";

  const aiToast = document.getElementById("ai-sub-toast");
  if (aiToast) {
    aiToast.classList.add("hidden");
    aiToast.style.display = "none";
  }

  const subLoader = document.getElementById("sub-zone-loader");
  if (subLoader) subLoader.style.display = "none";

  document.body.classList.remove("osd-transparent-mode");

  const overlay = document.getElementById("loading-overlay");
  if (overlay) overlay.style.display = "none";
}

/* =====================================================================
   CONTROL DEL REPRODUCTOR OSD (PC MPV + SINCRONIZACIÓN ANDROID TV)
   ===================================================================== */
function wakeOsd() {
  const osd = document.getElementById("player-osd");
  if (!osd || !isPlayerOpen || window.AndroidExo) return;

  osd.classList.remove("idle");
  if (osdHideTimer) clearTimeout(osdHideTimer);

  osdHideTimer = setTimeout(function () {
    const menu = document.getElementById("osd-settings-menu");
    const menuOpen = menu && !menu.classList.contains("hidden");
    const epPanel = document.getElementById("osd-episodes-panel");
    const epPanelOpen = epPanel && !epPanel.classList.contains("hidden");
    if (!menuOpen && !epPanelOpen && isPlayerOpen) {
      osd.classList.add("idle");
    }
  }, 3500);
}
let pcWindowed = false;
let pcVolume = 100;
let pcMuted = false;
try {
  const sv = parseInt(localStorage.getItem("cr_pc_volume"), 10);
  if (!isNaN(sv)) pcVolume = Math.min(100, Math.max(0, sv));
} catch (_) { }

const VOL_ICON_ON = '<path d="M3 9v6h4l5 5V4L7 9zM16.5 12a4.5 4.5 0 0 0-2.5-4v8a4.5 4.5 0 0 0 2.5-4zM14 3.2v2.1a7 7 0 0 1 0 13.4v2.1a9 9 0 0 0 0-17.6z"/>';
const VOL_ICON_OFF = '<path d="M3 9v6h4l5 5V4L7 9zM16 9.4l1.4-1.4 2.6 2.6 2.6-2.6L24 9.4 21.4 12l2.6 2.6-1.4 1.4-2.6-2.6-2.6 2.6-1.4-1.4 2.6-2.6z"/>';

function refreshVolumeUi() {
  const slider = document.getElementById("osd-volume-slider");
  if (slider) slider.value = pcMuted ? 0 : pcVolume;
  const volTxt = document.getElementById("osd-vol-value");
  if (volTxt) volTxt.textContent = String(pcMuted ? 0 : pcVolume);
  const icon = document.getElementById("osd-vol-icon");
  if (icon) icon.innerHTML = pcMuted || pcVolume === 0 ? VOL_ICON_OFF : VOL_ICON_ON;
}

async function applyPcVolume(vol, save) {
  pcVolume = Math.min(100, Math.max(0, Math.round(vol)));
  if (pcVolume > 0) pcMuted = false;
  refreshVolumeUi();
  try {
    await invoke("mpv_set_volume", { volume: pcVolume });
    await invoke("mpv_set_mute", { mute: pcMuted });
  } catch (_) { }
  if (save) {
    try { localStorage.setItem("cr_pc_volume", String(pcVolume)); } catch (_) { }
  }
}

async function togglePcMute() {
  pcMuted = !pcMuted;
  refreshVolumeUi();
  try { await invoke("mpv_set_mute", { mute: pcMuted }); } catch (_) { }
}

const PC_SPEEDS = [0.75, 1, 1.25, 1.5, 2];
let pcSpeedIdx = 1;

/* "-14:06 · Termina a las 21:40": lo que falta y a qué hora acaba según la velocidad elegida */
function formatRemaining(pos, dur, approx) {
  if (!dur || isNaN(dur) || dur <= 0) return "";
  if (approx && (pos || 0) > dur) return ""; // la estimación se quedó corta: mejor no mostrar nada que un dato falso
  const left = Math.max(0, dur - (pos || 0));
  const fin = new Date(Date.now() + (left / (PC_SPEEDS[pcSpeedIdx] || 1)) * 1000);
  const hh = String(fin.getHours()).padStart(2, "0");
  const mm = String(fin.getMinutes()).padStart(2, "0");
  const mark = approx ? "≈ " : "";
  return mark + "-" + formatTime(left) + " · Termina a las " + mark + hh + ":" + mm;
}

function renderOsdEpisodes() {
  const list = document.getElementById("osd-ep-list");
  if (!list) return;
  list.innerHTML = "";
  const total = Math.max(totalSeasonEpisodes || 1, activeEpisodeNum || 1);
  // Con foto y título solo si la ficha ya trajo los datos de AniList (igual que la cuadrícula de la ficha)
  const conFotos = detailThumbsActive(activeAnime);
  const sub = document.getElementById("osd-ep-sub");
  if (sub) sub.textContent = (activeAnime && activeAnime.title ? activeAnime.title + " · " : "") + total + (total === 1 ? " episodio" : " episodios");
  for (let n = 1; n <= total; n++) {
    const item = document.createElement("div");
    const esActual = n === activeEpisodeNum;
    item.className = "osd-ep-item" + (esActual ? " current" : "") + (conFotos ? " with-thumb" : "");
    if (conFotos) {
      const info = detailThumbs.get(n);
      const img = document.createElement("img");
      img.className = "osd-ep-thumb";
      img.loading = "lazy";
      img.decoding = "async";
      img.alt = "";
      img.src = info && info.thumbnail ? info.thumbnail : (activeAnime.cover_small || activeAnime.cover || "");
      img.onerror = function () { img.style.visibility = "hidden"; };
      const caja = document.createElement("div");
      caja.className = "osd-ep-text";
      const num = document.createElement("span");
      num.className = "osd-ep-num";
      num.textContent = "Episodio " + n;
      caja.appendChild(num);
      if (info && info.title) {
        const nombre = document.createElement("span");
        nombre.className = "osd-ep-name";
        nombre.textContent = info.title;
        caja.appendChild(nombre);
      }
      if (esActual) {
        const ahora = document.createElement("span");
        ahora.className = "osd-ep-now";
        ahora.textContent = "▶ Reproduciendo";
        caja.appendChild(ahora);
      }
      item.appendChild(img);
      item.appendChild(caja);
    } else {
      item.textContent = "Episodio " + n;
    }
    item.addEventListener("click", function () {
      if (n === activeEpisodeNum || !activeAnime) return;
      document.getElementById("osd-episodes-panel")?.classList.add("hidden");
      iniciarReproduccion(activeAnime, n, totalSeasonEpisodes);
    });
    list.appendChild(item);
  }
  centrarEpisodioActualOsd();
}

// Deja el episodio que se está reproduciendo en el centro de la lista (en series largas, la lista
// empezaba arriba y había que buscarlo). Solo mueve la lista, no el resto de la pantalla.
function centrarEpisodioActualOsd() {
  const list = document.getElementById("osd-ep-list");
  const cur = list && list.querySelector(".current");
  if (!list || !cur || !list.clientHeight) return;
  const delta = cur.getBoundingClientRect().top - list.getBoundingClientRect().top -
    (list.clientHeight - cur.offsetHeight) / 2;
  list.scrollTop = Math.max(0, list.scrollTop + delta);
}

function toggleOsdEpisodes(forceHide) {
  const panel = document.getElementById("osd-episodes-panel");
  if (!panel) return;
  const show = forceHide ? false : panel.classList.contains("hidden");
  if (show) {
    document.getElementById("osd-settings-menu")?.classList.add("hidden");
    renderOsdEpisodes();
  }
  panel.classList.toggle("hidden", !show);
  if (show) {
    // El panel recién se hizo visible: ahora sí se puede medir y centrar el episodio actual
    centrarEpisodioActualOsd();
    requestAnimationFrame(centrarEpisodioActualOsd);
  }
}

async function togglePcWindowMode() {
  try {
    await invoke("pc_player_window", { mode: pcWindowed ? "fullscreen" : "windowed" });
    pcWindowed = !pcWindowed;
  } catch (_) { }
}

function playPrevEpisode() {
  if (activeAnime && activeEpisodeNum > 1) {
    iniciarReproduccion(activeAnime, activeEpisodeNum - 1, totalSeasonEpisodes);
  }
}

let lastKnownTimePos = -1;
let stalledTicks = 0;

let seekBufferSince = 0;

function setSeekBufferingOverlay(isBuffering, mode) {
  let badge = document.getElementById("seek-buffer-badge");
  if (!badge) {
    badge = document.createElement("div");
    badge.id = "seek-buffer-badge";
    badge.style.cssText =
      "position: fixed; top: 50%; left: 50%; transform: translate(-50%, -50%);" +
      "background: rgba(14, 15, 18, 0.88); border: 1px solid var(--accent); color: #ffffff;" +
      "padding: 16px 26px; border-radius: 10px; display: none; align-items: center; gap: 14px;" +
      "font-family: sans-serif; font-size: 15px; font-weight: 600; z-index: 1500;" +
      "box-shadow: 0 8px 25px rgba(0, 0, 0, 0.8); pointer-events: none;";
    badge.innerHTML =
      '<div style="width:24px; height:24px; border:3px solid #23252b; border-top-color:var(--accent); border-radius:50%; animation: spin 0.8s linear infinite;"></div>' +
      '<span id="seek-buffer-text">Cargando escena...</span>';
    const osd = document.getElementById("player-osd");
    if (osd) osd.appendChild(badge);
  }
  if (isBuffering) {
    if (!seekBufferSince) seekBufferSince = Date.now();
    const secs = Math.floor((Date.now() - seekBufferSince) / 1000);
    const txt = badge.querySelector("#seek-buffer-text");
    if (txt) {
      let msg;
      if (mode === "start") msg = "Iniciando el video...";
      else msg = crModoSinTorbox() ? "Cargando escena..." : "Cargando escena desde TorBox...";
      // Si tarda, se muestra el tiempo y un aviso (así no parece que se pegó)
      if (secs >= 15) msg += " (" + secs + "s) Puede tardar si pocas personas comparten el episodio.";
      txt.textContent = msg;
    }
  } else {
    seekBufferSince = 0;
  }
  badge.style.display = isBuffering ? "flex" : "none";
}

/* Una sola consulta a mpv a la vez: si la anterior sigue en curso (mpv lento), no se apila otra.
   `fresh` = pide un estado nuevo después de un cambio (espera a la que va y repite). */
let syncMpvPending = null;
function syncMpvState(fresh) {
  if (!isPlayerOpen || window.AndroidExo) return Promise.resolve();
  if (syncMpvPending) {
    return fresh ? syncMpvPending.then(function () { return syncMpvState(); }) : syncMpvPending;
  }
  syncMpvPending = syncMpvStateOnce().finally(function () { syncMpvPending = null; });
  return syncMpvPending;
}

let learnedDurKey = "";
async function syncMpvStateOnce() {
  if (!isPlayerOpen || window.AndroidExo) return;
  try {
    const status = await invoke("mpv_status");
    currentTracks = status.tracks || [];
    currentDuration = status.duration || 0;

    if (!status.paused) {
      if (Math.abs(status.time_pos - lastKnownTimePos) < 0.05) {
        stalledTicks += 1;
        // Sin duración todavía = el video aún está arrancando (antes salía pantalla negra sin aviso)
        if (stalledTicks >= 2) setSeekBufferingOverlay(true, status.duration > 0 ? "scene" : "start");
      } else {
        stalledTicks = 0;
        setSeekBufferingOverlay(false);
      }
      lastKnownTimePos = status.time_pos;
    } else {
      stalledTicks = 0;
      setSeekBufferingOverlay(false);
    }

    const playBtn = document.getElementById("osd-play-btn");
    if (playBtn) playBtn.textContent = status.paused ? "▶\uFE0E" : "⏸";

    const timeDisplay = document.getElementById("osd-time-display");
    if (timeDisplay) {
      timeDisplay.textContent = formatTime(status.time_pos) + " / " + formatTime(status.duration);
    }
    const remEl = document.getElementById("osd-remaining");
    if (remEl) {
      if (status.duration > 0) {
        remEl.textContent = formatRemaining(status.time_pos, status.duration);
        // Duración real conocida: se guarda una vez por episodio para estimar cuando otro archivo no la informe
        if (status.duration >= 120 && activeAnime && activeAnime.id) {
          const lk = activeAnime.id + "|" + activeEpisodeNum;
          if (learnedDurKey !== lk) {
            learnedDurKey = lk;
            learnDuration(activeAnime.id, status.duration);
          }
        }
      } else {
        const est = activeAnime && activeAnime.id ? estimatedDurationSec(activeAnime.id) : 0;
        remEl.textContent = est > 0 && status.time_pos > 0 ? formatRemaining(status.time_pos, est, true) : "";
      }
    }

    if (status.duration > 0) {
      const pct = Math.min(100, Math.max(0, (status.time_pos / status.duration) * 100));
      const fill = document.getElementById("osd-progress-fill");
      const thumb = document.getElementById("osd-progress-thumb");
      if (fill) fill.style.width = pct + "%";
      if (thumb) thumb.style.left = pct + "%";
    }

    const activeAudio = currentTracks.find((t) => t.track_type === "audio" && t.selected);
    const activeSub = currentTracks.find((t) => t.track_type === "sub" && t.selected);

    const audioLabel = document.getElementById("current-audio-label");
    const subLabel = document.getElementById("current-sub-label");
    if (audioLabel && activeAudio) audioLabel.textContent = activeAudio.title + " ›";
    if (subLabel) subLabel.textContent = activeSub ? activeSub.title + " ›" : "Desactivado ›";

    if (status.duration > 60 && status.time_pos >= status.duration - 1.5 && !isSearching) {
      setSeekBufferingOverlay(false);
      if (activeAnime && activeEpisodeNum < totalSeasonEpisodes) {
        iniciarReproduccion(activeAnime, activeEpisodeNum + 1, totalSeasonEpisodes);
      } else {
        await closePlayerOverlay();
      }
    }
  } catch (_) { }
}

function openPlayerOverlay(title, epNum, anime) {
  const epTitleEl = document.getElementById("osd-episode-title");
  if (epTitleEl) epTitleEl.textContent = title + " — " + (anime ? episodeLabel(anime, epNum) : "Episodio " + epNum);

  // En Android TV el reproductor es nativo (PlayerActivity), no mostramos el OSD WebView
  if (window.AndroidExo) {
    isPlayerOpen = true;
    return;
  }

  isPlayerOpen = true;
  pcWindowed = false;
  pcSpeedIdx = 1;
  const spLabel = document.getElementById("current-speed-label");
  if (spLabel) spLabel.textContent = "1x ›";
  document.getElementById("osd-episodes-panel")?.classList.add("hidden");
  pcMuted = false;
  refreshVolumeUi();
  // Vincula la ventana del reproductor con MPV y aplica el volumen guardado
  invoke("pc_player_link").catch(function () { });
  [1500, 4000, 8000].forEach(function (ms) {
    setTimeout(function () { if (isPlayerOpen) applyPcVolume(pcVolume, false); }, ms);
  });
  document.documentElement.classList.add("playing-mode");
  document.body.classList.add("playing-mode");

  const osd = document.getElementById("player-osd");
  if (osd) osd.classList.remove("hidden");

  wakeOsd();
  syncMpvState();

  if (osdPollInterval) clearInterval(osdPollInterval);
  osdPollInterval = setInterval(syncMpvState, 1000);
}

function resetAndroidPlayerStateOnReturn() {
  if (!window.AndroidExo) return;
  if (isPlayerOpen || document.body.classList.contains("playing-mode")) {
    isPlayerOpen = false;
    document.documentElement.classList.remove("playing-mode");
    document.body.classList.remove("playing-mode");
    document.getElementById("player-osd")?.classList.add("hidden");
    document.getElementById("osd-settings-menu")?.classList.add("hidden");
    updateFocus();
  }
}

// Exponer hook global para MainActivity.onResume() y enganchar al foco de ventana
window.onAndroidPlayerClosed = resetAndroidPlayerStateOnReturn;
window.addEventListener("focus", resetAndroidPlayerStateOnReturn);
document.addEventListener("visibilitychange", function () {
  if (!document.hidden) resetAndroidPlayerStateOnReturn();
});

async function closePlayerOverlay() {
  isPlayerOpen = false;
  if (osdPollInterval) {
    clearInterval(osdPollInterval);
    osdPollInterval = null;
  }
  if (osdHideTimer) {
    clearTimeout(osdHideTimer);
    osdHideTimer = null;
  }

  document.getElementById("player-osd")?.classList.add("hidden");
  document.getElementById("osd-settings-menu")?.classList.add("hidden");
  document.documentElement.classList.remove("playing-mode");
  document.body.classList.remove("playing-mode");

  const subLoader = document.getElementById("sub-zone-loader");
  if (subLoader) subLoader.style.display = "none";

  if (window.AndroidExo) {
    window.AndroidExo.stop();
  } else {
    await invoke("mpv_close_player").catch(() => { });
  }

  updateFocus();
}

function openTracksSubmenu(type) {
  document.getElementById("settings-main-view").classList.add("hidden");
  document.getElementById("settings-tracks-view").classList.remove("hidden");
  document.getElementById("submenu-title").textContent = type === "audio" ? "Audio" : "Subtitles/CC";

  const filtered = currentTracks.filter((t) => t.track_type === type);
  const container = document.getElementById("tracks-container");

  let html = "";
  if (type === "sub") {
    const anySelected = filtered.some((t) => t.selected);
    html +=
      '<div class="track-option ' + (!anySelected ? "selected" : "") + '" data-id="-1" data-type="sub" tabindex="0">' +
      '<div class="radio-circle"></div>' +
      "<span>Desactivado</span>" +
      "</div>";
  }

  for (let i = 0; i < filtered.length; i++) {
    const t = filtered[i];
    html +=
      '<div class="track-option ' + (t.selected ? "selected" : "") + '" data-id="' + t.id + '" data-type="' + type + '" tabindex="0">' +
      '<div class="radio-circle"></div>' +
      "<span>" + escHtml(t.title) + "</span>" +
      "</div>";
  }

  container.innerHTML = html;

  container.querySelectorAll(".track-option").forEach(function (el) {
    el.addEventListener("click", async function () {
      const id = parseInt(el.dataset.id, 10);
      if (window.AndroidExo) {
        window.AndroidExo.setTrack(type, id);
      } else {
        await invoke("mpv_set_track", { trackType: type, id: id === -1 ? 0 : id });
      }
      await syncMpvState(true);
      openTracksSubmenu(type);
    });
  });
}

/* =====================================================================
   NAVEGACIÓN ENTRE PESTAÑAS Y FICHA DE DETALLE
   ===================================================================== */
function switchTab(tabName, restoreCardIdx) {
  activeTab = tabName;

  {
    const order = Array.from(document.querySelectorAll(".nav-btn")).map(function (b) { return b.dataset.tab; });
    const found = order.indexOf(tabName);
    if (found >= 0) sideIndex = found;
  }

  document.querySelectorAll(".nav-btn").forEach(function (btn) {
    btn.classList.toggle("active", btn.dataset.tab === tabName);
  });
  document.querySelectorAll(".tab-view").forEach(function (view) {
    view.classList.toggle("hidden", view.id !== "view-" + tabName);
  });

  if (tabName === "inicio") {
    ANIMES = TODAY_ANIMES.length > 0 ? TODAY_ANIMES.slice() : AIRING_CATALOG.slice(0, 15);
    cardIndex = typeof restoreCardIdx === "number" ? Math.min(restoreCardIdx, Math.max(0, ANIMES.length - 1)) : 0;
    currentArea = "cards";
    renderCards();
    updateFocus();
  } else if (tabName === "catalogo") {
    if (typeof restoreCardIdx === "number" && ANIMES.length > 0) {
      cardIndex = Math.min(restoreCardIdx, ANIMES.length - 1);
      currentArea = "cards";
      updateFocus();
    } else {
      currentArea = "cards";
      applyCatalogFilters(1);
    }
  } else if (tabName === "recomendados") {
    openRecoTab(restoreCardIdx);
  } else if (tabName === "historial") {
    renderHistorialTab(restoreCardIdx);
  } else if (tabName === "ajustes") {
    renderSettingsTab();
    const cur = PERFIL_OPCIONES.findIndex(function (o) { return o.id === crPerfilActual(); });
    settingsIndex = window.AndroidExo && cur >= 0 && !document.querySelector("#settings-options .set-wrap") ? cur : 0;
    currentArea = "settings_view";
    updateFocus();
  } else if (tabName === "buscar") {
    const grid = document.getElementById("search-grid");
    const existingCards = grid ? grid.querySelectorAll(".anime-card").length : 0;
    if (typeof restoreCardIdx === "number" && existingCards > 0) {
      cardIndex = Math.min(restoreCardIdx, existingCards - 1);
      currentArea = "cards";
      updateFocus();
    } else {
      currentArea = "search_bar";
      searchBarIndex = 0;
      updateFocus();
    }
  }
}

/* Botones de acción de la ficha que se ven, en orden de foco */
function detailActionBtns() {
  return [
    document.getElementById("detail-play-first"),
    document.getElementById("detail-play-latest"),
    document.getElementById("detail-save-btn"),
  ].filter(function (b) { return b && !b.classList.contains("hidden"); });
}

function openAnimeDetail(anime) {
  if (!anime) return;
  if (activeTab !== "detail") {
    previousTabBeforeDetail = activeTab;
    savedCardIndexBeforeDetail = cardIndex;
    detailStack = [];
  }
  currentDetailAnime = anime;
  refreshDetailExit();
  // Las fotos de episodios de la ficha anterior no deben pasar a esta
  detailThumbs = null;
  detailThumbsFor = null;
  activeTab = "detail";
  try {
    const payload = JSON.stringify({
      anime: anime,
      previousTab: previousTabBeforeDetail,
      savedCardIndex: savedCardIndexBeforeDetail,
      lastEp: 1
    });
    sessionStorage.setItem("cr_last_detail_anime", payload);
    localStorage.setItem("cr_last_detail_anime", payload);
  } catch (_) { }
  currentArea = "detail";
  detailSection = "actions";
  detailActionIndex = 0;
  detailRangeIndex = 0;
  detailGridIndex = 0;

  document.getElementById("episode-bar")?.classList.add("hidden");
  document.querySelectorAll(".tab-view").forEach(function (v) {
    v.classList.toggle("hidden", v.id !== "view-detail");
  });

  const match = (anime.ep || "").match(/Episodio\s+(\d+)/);
  const parsedEp = match && match[1] ? parseInt(match[1], 10) : 1;
  // En emisión: solo los episodios ya emitidos (aired_episodes); si no hay dato, el cálculo anterior
  const maxEp = anime.aired_episodes > 0
    ? anime.aired_episodes
    : Math.max(anime.total_episodes || 1, parsedEp);

  document.getElementById("detail-hero").style.backgroundImage =
    "url('" + (anime.banner || anime.cover) + "')";
  document.getElementById("detail-cover").src = anime.cover;
  document.getElementById("detail-title").textContent = anime.title;
  document.getElementById("detail-desc").textContent = anime.desc;
  document.getElementById("detail-genres").textContent = (anime.genres && anime.genres.length > 0 ? anime.genres.slice(0, 3).join(" • ") : "ANIME");
  const kind = detailKind(anime, maxEp);
  document.getElementById("detail-ep-count").textContent =
    kind.single ? kind.label : "Episodios disponibles (" + maxEp + ")";
  updateLatinoTag(anime);
  const playFirstBtn = document.getElementById("detail-play-first");
  const playLatestBtn = document.getElementById("detail-play-latest");
  const sourcesBtn = document.getElementById("detail-sources-btn");
  playFirstBtn.textContent = kind.single ? "▶\uFE0E Ver " + kind.verb : "▶\uFE0E Ver Episodio 1";
  playLatestBtn.textContent = "⚡ Ver Último (Ep. " + maxEp + ")";
  playLatestBtn.classList.toggle("hidden", kind.single);
  refreshSaveButtons();
  let firstEpTarget = 1;
  try {
    const hist = anime.id ? loadHistory()[String(anime.id)] : null;
    if (hist && hist.lastEp > 0 && hist.lastEp <= maxEp) {
      firstEpTarget = hist.lastEp;
      const rMs = getResumeMs(anime.id, hist.lastEp);
      playFirstBtn.textContent = (kind.single ? "▶\uFE0E Continuar " + kind.verb : "▶\uFE0E Continuar Ep. " + hist.lastEp) + (rMs > 0 ? " (" + formatMs(rMs) + ")" : "");
    }
  } catch (_) { }
  playFirstBtn.onclick = function () {
    iniciarReproduccion(anime, firstEpTarget, maxEp);
  };
  playLatestBtn.onclick = function () {
    iniciarReproduccion(anime, maxEp, maxEp);
  };

  renderDetailEpisodes(anime, maxEp);
  document.getElementById("view-detail").scrollTop = 0;
  loadDetailInfo(anime);
  updateFocus();
}

/* Línea de datos de la ficha (nota, estudio, temporada...) y cuenta regresiva del próximo episodio.
   Llega después de dibujar la ficha; si falla o AniList no trae un dato, simplemente no se muestra. */
let detailInfoToken = 0;
let detailThumbs = null; // Map número de episodio -> { title, thumbnail }; null = sin datos
let detailThumbsFor = null; // id del anime al que pertenecen esas fotos (evita usar las de otra ficha)

/* Relacionados y recomendados + "Volver" en cadena entre fichas */
let detailStack = [];          // fichas por las que se pasó (para volver a la anterior)
let currentDetailAnime = null;
let detailExtraRow = 0;
let detailExtraIndex = 0;

function detailBack() {
  if (detailStack.length) {
    openAnimeDetail(detailStack.pop());
    return;
  }
  switchTab(previousTabBeforeDetail, savedCardIndexBeforeDetail);
}

/* "⌂ Salir (N)": de golpe a la pantalla de donde se entró a la primera ficha */
let detailExitFocus = false; // en "Volver" / "Salir": cuál de los dos botones tiene el foco
function detailExitVisible() {
  const b = document.getElementById("detail-exit-btn");
  return !!b && !b.classList.contains("hidden");
}

function refreshDetailExit() {
  const b = document.getElementById("detail-exit-btn");
  if (!b) return;
  // Aparece cuando hay 2 o más fichas atrás (con menos, Volver basta)
  const n = detailStack.length;
  b.classList.toggle("hidden", n < 2);
  if (n >= 2) b.textContent = "⌂ Salir (" + (n + 1) + ")";
  if (n < 2) detailExitFocus = false;
}

function detailExit() {
  detailStack = [];
  detailExitFocus = false;
  switchTab(previousTabBeforeDetail, savedCardIndexBeforeDetail);
}

function openRelatedAnime(anime) {
  if (!anime) return;
  if (currentDetailAnime && currentDetailAnime.id === anime.id) return; // ya estás en esta ficha
  const visitada = detailStack.findIndex(function (a) { return a && a.id === anime.id; });
  if (visitada >= 0) {
    // Volver a una ficha por la que ya pasaste (A → B → A): se corta el camino, no se alarga
    detailStack.length = visitada;
  } else if (currentDetailAnime) {
    detailStack.push(currentDetailAnime);
    if (detailStack.length > 20) detailStack.shift();
  }
  openAnimeDetail(anime);
}

function renderDetailExtra(d) {
  const host = document.getElementById("detail-extra");
  if (!host) return;
  host.textContent = "";
  host.classList.add("hidden");
  const related = Array.isArray(d.related) ? d.related : [];
  const recs = Array.isArray(d.recommended) ? d.recommended : [];
  const rows = [];
  if (related.length) rows.push({ title: "Relacionados", items: related.map(function (r) { return { anime: r.anime, label: r.label }; }) });
  if (recs.length) rows.push({ title: "Te puede gustar", items: recs.map(function (a) { return { anime: a, label: "" }; }) });
  rows.forEach(function (row, rowIdx) {
    const section = document.createElement("section");
    section.className = "detail-extra-section";
    const h = document.createElement("h2");
    h.textContent = row.title;
    section.appendChild(h);
    const strip = document.createElement("div");
    strip.className = "rel-row";
    row.items.forEach(function (it, idx) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "rel-card";
      const img = document.createElement("img");
      img.loading = "lazy";
      img.decoding = "async";
      img.alt = "";
      img.src = (window.CR_LOW_END && it.anime.cover_small) ? it.anime.cover_small : it.anime.cover;
      img.onerror = function () { img.style.visibility = "hidden"; };
      btn.appendChild(img);
      if (it.label) {
        const tag = document.createElement("span");
        tag.className = "rel-label";
        tag.textContent = it.label;
        btn.appendChild(tag);
      }
      const name = document.createElement("span");
      name.className = "rel-name";
      name.textContent = it.anime.title;
      btn.appendChild(name);
      btn.addEventListener("click", function () {
        detailSection = "extra";
        detailExtraRow = rowIdx;
        detailExtraIndex = idx;
        openRelatedAnime(it.anime);
      });
      strip.appendChild(btn);
    });
    section.appendChild(strip);
    host.appendChild(section);
  });
  // Personajes: solo informativos (sin foco). No se dibujan en equipos de gama baja.
  const chars = Array.isArray(d.characters) ? d.characters : [];
  const showChars = chars.length > 0 && !window.CR_LOW_END;
  if (showChars) {
    const section = document.createElement("section");
    section.className = "detail-extra-section";
    const h = document.createElement("h2");
    h.textContent = "Personajes";
    section.appendChild(h);
    const strip = document.createElement("div");
    strip.className = "char-row";
    chars.forEach(function (c) {
      const card = document.createElement("div");
      card.className = "char-card";
      const img = document.createElement("img");
      img.loading = "lazy";
      img.decoding = "async";
      img.alt = "";
      img.src = c.image;
      img.onerror = function () { img.style.visibility = "hidden"; };
      const name = document.createElement("span");
      name.className = "char-name";
      name.textContent = c.name;
      const role = document.createElement("span");
      role.className = "char-role";
      role.textContent = c.role;
      card.appendChild(img);
      card.appendChild(name);
      card.appendChild(role);
      strip.appendChild(card);
    });
    section.appendChild(strip);
    host.appendChild(section);
  }
  host.classList.toggle("hidden", rows.length === 0 && !showChars);
}

/* Episodios con foto y título: solo si AniList trae al menos 3 y el equipo no es de gama baja.
   Si no, la cuadrícula queda exactamente como siempre. */
function detailThumbsActive(anime) {
  return !!(detailThumbs && anime && detailThumbsFor === anime.id && detailThumbs.size >= 3 && !window.CR_LOW_END);
}

function decorateEpisodeCard(btn, anime) {
  if (btn.dataset.thumb === "1") return;
  const label = btn.textContent || "";
  if (!/^▶\uFE0E Episodio \d+$/.test(label)) return;
  const info = detailThumbs.get(parseInt(btn.dataset.ep, 10));
  btn.textContent = "";
  const img = document.createElement("img");
  img.className = "ep-thumb" + (info ? "" : " ep-thumb-fallback");
  img.loading = "lazy";
  img.decoding = "async";
  img.alt = "";
  img.src = info ? info.thumbnail : (anime.cover_small || anime.cover || "");
  img.onerror = function () { img.style.visibility = "hidden"; };
  const num = document.createElement("span");
  num.className = "ep-num";
  num.textContent = label;
  const name = document.createElement("span");
  name.className = "ep-title";
  name.textContent = info && info.title ? info.title : "";
  btn.appendChild(img);
  btn.appendChild(num);
  btn.appendChild(name);
  btn.classList.add("with-thumb");
  btn.dataset.thumb = "1";
}

function applyEpisodeThumbs(anime) {
  if (!detailThumbsActive(anime)) return;
  const grid = document.getElementById("detail-episodes-grid");
  if (!grid) return;
  grid.classList.add("with-thumbs");
  grid.querySelectorAll(".detail-ep-card").forEach(function (b) { decorateEpisodeCard(b, anime); });
}
const ESTADO_ANIME = {
  RELEASING: "En emisión", FINISHED: "Finalizado", NOT_YET_RELEASED: "Próximamente",
  CANCELLED: "Cancelado", HIATUS: "En pausa"
};

function formatCountdown(airingAtSecs) {
  const diff = airingAtSecs * 1000 - Date.now();
  // Si ya pasó, AniList probablemente va atrasado: no se afirma nada
  if (!(diff > 0)) return "";
  const min = Math.floor(diff / 60000);
  if (min < 60) return "en " + Math.max(min, 1) + " min";
  const h = Math.floor(min / 60);
  if (h < 24) return "en " + h + (h === 1 ? " hora" : " horas");
  const d = Math.floor(h / 24);
  let dia = "";
  try { dia = new Date(airingAtSecs * 1000).toLocaleDateString("es", { weekday: "long" }); } catch (_) { }
  return "en " + d + (d === 1 ? " día" : " días") + (dia ? " (" + dia + ")" : "");
}

// Limpia la lista de fotos de episodios. Con "estricto" (lista de AniList, que a veces es de otra
// temporada) una lista dudosa se descarta entera y la ficha usa el respaldo de Kitsu.
function episodiosEnRango(list, anime, estricto) {
  if (!Array.isArray(list)) return [];
  const total = (anime && (anime.total_episodes || 0)) || 0;
  if (total <= 0) return list;
  if (estricto) {
    // Un número mayor al total: la lista es de una serie más larga (varias temporadas juntas)
    if (list.some(function (e) { return e && e.number > total; })) return [];
    // Anime terminado y la lista cubre menos del 60 %: suele ser de otra temporada
    if (anime && anime.status === "FINISHED" && list.length < total * 0.6) return [];
  }
  return list.filter(function (e) { return e && e.number >= 1 && e.number <= total; });
}

// Película / OVA / especial de un solo episodio: tarjeta con su carátula en vez de un botón liso
function decorateSingleCard(anime, kind) {
  if (window.CR_LOW_END || !anime) return;
  const grid = document.getElementById("detail-episodes-grid");
  const btn = grid && grid.querySelector(".detail-ep-card");
  if (!btn || btn.dataset.thumb === "1") return;
  const src = anime.banner || anime.cover || anime.cover_small || "";
  if (!src) return;
  btn.textContent = "";
  const img = document.createElement("img");
  img.className = "ep-thumb";
  img.loading = "lazy";
  img.decoding = "async";
  img.alt = "";
  img.src = src;
  img.onerror = function () { img.style.visibility = "hidden"; };
  const num = document.createElement("span");
  num.className = "ep-num";
  num.textContent = "▶\uFE0E " + kind.label;
  const name = document.createElement("span");
  name.className = "ep-title";
  name.textContent = anime.title || "";
  btn.appendChild(img);
  btn.appendChild(num);
  btn.appendChild(name);
  btn.classList.add("with-thumb");
  btn.dataset.thumb = "1";
  grid.classList.add("with-thumbs");
}

async function cargarMiniaturasExtra(anime, token) {
  if (window.CR_LOW_END || typeof invoke !== "function") return;
  // Películas y series cortas no usan fotos de episodios: no se gasta una consulta
  const total = anime.total_episodes || anime.aired_episodes || 0;
  if (total > 0 && total < 3) return;
  let eps = null;
  try { eps = await invoke("get_episode_thumbs_extra", { id: anime.id }); } catch (_) { return; }
  eps = episodiosEnRango(eps, anime);
  if (token !== detailInfoToken || eps.length < 3) return;
  detailThumbs = new Map(eps.map(function (e) { return [e.number, e]; }));
  detailThumbsFor = anime.id;
  applyEpisodeThumbs(anime);
}

async function loadDetailInfo(anime) {
  const info = document.getElementById("detail-info");
  if (!info) return;
  info.textContent = "";
  info.classList.add("hidden");
  detailThumbs = null;
  const extraHost = document.getElementById("detail-extra");
  if (extraHost) { extraHost.textContent = ""; extraHost.classList.add("hidden"); }
  if (!anime || !anime.id || typeof invoke !== "function") return;
  const token = ++detailInfoToken;
  let d = null;
  try { d = await invoke("get_anime_detail", { id: anime.id }); } catch (_) { return; }
  // Si mientras tanto se abrió otra ficha, esta respuesta ya no sirve
  if (token !== detailInfoToken || !d) return;
  d.episodes = episodiosEnRango(d.episodes, anime, true);
  if (Array.isArray(d.episodes) && d.episodes.length) {
    detailThumbs = new Map(d.episodes.map(function (e) { return [e.number, e]; }));
    detailThumbsFor = anime.id;
    applyEpisodeThumbs(anime);
  }
  // AniList no trajo fotos de episodios (animes antiguos o recién estrenados): respaldo de Kitsu,
  // sin esperar (la ficha se muestra igual). Si no hay nada, queda como siempre.
  if (!(Array.isArray(d.episodes) && d.episodes.length >= 3)) cargarMiniaturasExtra(anime, token);
  renderDetailExtra(d);
  const parts = [];
  if (d.studio) parts.push(d.studio);
  if (anime.season_text) parts.push(anime.season_text);
  if (anime.status && ESTADO_ANIME[anime.status]) parts.push(ESTADO_ANIME[anime.status]);
  if (d.duration > 0) detailMinCache.set(String(anime.id), d.duration);
  if (d.duration) parts.push(d.duration + " min");
  if (d.popularity_rank && d.popularity_season) parts.push("#" + d.popularity_rank + " más popular de " + d.popularity_season);
  info.textContent = "";
  if (parts.length || d.score) {
    const line = document.createElement("div");
    line.className = "detail-info-line";
    if (d.score) {
      const chip = document.createElement("span");
      chip.className = "detail-score-chip";
      chip.textContent = "★ " + (d.score / 10).toFixed(1);
      line.appendChild(chip);
    }
    line.appendChild(document.createTextNode(parts.join(" · ")));
    info.appendChild(line);
  }
  const cd = d.airing_at && d.next_episode ? formatCountdown(d.airing_at) : "";
  if (cd) {
    const next = document.createElement("div");
    next.className = "detail-info-next";
    next.textContent = "Episodio " + d.next_episode + " " + cd;
    info.appendChild(next);
  }
  info.classList.toggle("hidden", info.childNodes.length === 0);
}

// Película / OVA / especial de un solo episodio: se nombra como corresponde (si AniList no
// trae el formato, todo se muestra como antes)
function detailKind(anime, maxEp) {
  const f = String((anime && anime.format) || "").toUpperCase();
  const info = f === "MOVIE" ? { label: "Película", verb: "película" }
    : f === "OVA" ? { label: "OVA", verb: "OVA" }
    : f === "SPECIAL" ? { label: "Especial", verb: "especial" }
    : null;
  if (!info || maxEp > 1) return { single: false, label: "", verb: "" };
  return { single: true, label: info.label, verb: info.verb };
}

// Formato a enviar a Rust solo para película / OVA / especial de 1 episodio (si no, null = flujo normal)
function movieModeFormat(anime) {
  const f = String((anime && anime.format) || "").toUpperCase();
  if (f === "MOVIE") return f;
  if ((f === "OVA" || f === "SPECIAL") && (anime.total_episodes || 1) <= 1) return f;
  return null;
}

// Etiqueta del "episodio" según la obra: Película / OVA / Especial, o "Episodio N" (series)
function episodeLabel(anime, epNum) {
  const k = movieModeFormat(anime);
  if (k === "MOVIE") return "Película";
  if (k === "OVA") return "OVA";
  if (k === "SPECIAL") return "Especial";
  return "Episodio " + epNum;
}

function renderDetailEpisodes(anime, maxEp) {
  const pillsContainer = document.getElementById("detail-range-pills");
  const gridContainer = document.getElementById("detail-episodes-grid");
  pillsContainer.innerHTML = "";
  gridContainer.innerHTML = "";
  gridContainer.classList.remove("with-thumbs");

  const epKind = detailKind(anime, maxEp);
  // Anime en emisión: AniList puede ir atrasado, así que se ofrece el siguiente episodio por si ya hay fuentes.
  // Si no las hay, iniciarReproduccion avisa y prueba con el anterior (comportamiento que ya existía).
  const offerNextEp = !epKind.single && anime.aired_episodes > 0 && maxEp === anime.aired_episodes &&
    (!anime.total_episodes || anime.total_episodes > anime.aired_episodes);
  const drawRange = function (startEp, endEp) {
    let html = "";
    for (let ep = startEp; ep <= endEp; ep++) {
      html +=
        '<button class="detail-ep-card" data-ep="' + ep + '">' +
        "▶\uFE0E " + (epKind.single ? epKind.label : "Episodio " + ep) +
        "</button>";
    }
    if (offerNextEp && endEp === maxEp) {
      html +=
        '<button class="detail-ep-card ep-maybe" data-ep="' + (maxEp + 1) + '">' +
        "▶\uFE0E Episodio " + (maxEp + 1) +
        '<span class="ep-maybe-note">puede estar disponible</span>' +
        "</button>";
    }
    gridContainer.innerHTML = html;
    gridContainer.querySelectorAll(".detail-ep-card").forEach(function (btn, idx) {
      btn.addEventListener("click", function () {
        detailSection = "grid";
        detailGridIndex = idx;
        const epNum = parseInt(btn.dataset.ep, 10);
        // El episodio extra se pide como "el último": así, si aún no existe, se prueba con el anterior
        iniciarReproduccion(anime, epNum, epNum > maxEp ? epNum : maxEp);
      });
    });
    applyEpisodeThumbs(anime);
    if (epKind.single) decorateSingleCard(anime, epKind);
  };

  if (maxEp <= 25) {
    drawRange(1, maxEp);
    return;
  }

  const ranges = [];
  const lastStart = Math.max(1, maxEp - 9);
  ranges.push({ label: "Últimos (" + lastStart + " - " + maxEp + ")", start: lastStart, end: maxEp });

  const step = maxEp > 200 ? 100 : 50;
  for (let start = 1; start <= maxEp; start += step) {
    const end = Math.min(maxEp, start + step - 1);
    ranges.push({ label: start + " - " + end, start: start, end: end });
  }

  ranges.forEach(function (r, idx) {
    const pill = document.createElement("button");
    pill.className = "range-pill" + (idx === 0 ? " active" : "");
    pill.textContent = r.label;
    pill.addEventListener("click", function () {
      pillsContainer.querySelectorAll(".range-pill").forEach((p) => p.classList.remove("active"));
      pill.classList.add("active");
      detailRangeIndex = idx;
      detailGridIndex = 0;
      drawRange(r.start, r.end);
      updateFocus();
    });
    pillsContainer.appendChild(pill);
  });

  // "Ir al episodio…": última pastilla de la fila de rangos. Para el D-pad es una pastilla más
  // (misma navegación de siempre); al activarla se convierte en un campo para escribir el número.
  const jumpLimit = maxEp + (offerNextEp ? 1 : 0);
  const jump = document.createElement("div");
  jump.className = "range-pill range-jump";
  const jumpIdle = function () {
    jump.classList.remove("editing");
    jump.textContent = "Ir al episodio…";
  };
  jumpIdle();
  jump.addEventListener("click", function () {
    if (jump.classList.contains("editing")) return;
    jump.classList.add("editing");
    jump.textContent = "";
    const inp = document.createElement("input");
    inp.type = "number";
    inp.min = "1";
    inp.max = String(jumpLimit);
    inp.placeholder = "1 - " + jumpLimit;
    inp.setAttribute("inputmode", "numeric");
    inp.setAttribute("aria-label", "Número de episodio");
    inp.addEventListener("keydown", function (e) {
      if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        const n = parseInt(inp.value, 10);
        if (!(n >= 1 && n <= jumpLimit)) {
          showInfoToast("Escribe un número entre 1 y " + jumpLimit);
          return;
        }
        inp.blur();
        iniciarReproduccion(anime, n, n > maxEp ? n : maxEp);
      } else if (e.key === "Escape" || e.key === "GoBack" || e.key === "ArrowUp" || e.key === "ArrowDown") {
        e.preventDefault();
        e.stopPropagation();
        inp.blur();
      }
    });
    inp.addEventListener("blur", jumpIdle);
    jump.appendChild(inp);
    inp.focus();
  });
  pillsContainer.appendChild(jump);

  drawRange(ranges[0].start, ranges[0].end);
}

/* Tarjetas grises mientras carga (no son .anime-card: no entran en el foco ni en el conteo) */
function skeletonCardsHtml(n) {
  let html = "";
  for (let i = 0; i < n; i++) {
    html += '<div class="skeleton-card"><div class="sk-poster"></div><div class="sk-line"></div><div class="sk-line short"></div></div>';
  }
  return html;
}

function buildCardsHtml(list, isCatalogMode) {
  let html = "";
  for (let idx = 0; idx < list.length; idx++) {
    const anime = list[idx];
    let subHtml;
    if (anime._label) {
      subHtml = '<div class="card-ep">' + anime._label + "</div>";
    } else if (isCatalogMode) {
      const generos = (anime.genres || []).slice(0, 2).join(" • ");
      subHtml = '<div class="card-ep">' + (generos || anime.ep) + "</div>" +
        (anime.season_text ? '<div class="card-season">' + anime.season_text + "</div>" : "");
    } else {
      subHtml = '<div class="card-ep">' + anime.ep + "</div>";
    }

    const scoreHtml = anime.score ? '<span class="card-score">★ ' + (anime.score / 10).toFixed(1) + "</span>" : "";
    html +=
      '<div class="anime-card" data-index="' + idx + '">' +
      scoreHtml +
      '<img src="' + (window.CR_LOW_END && anime.cover_small ? anime.cover_small : anime.cover) +
      '" alt="' + anime.title + '" loading="lazy" decoding="async" />' +
      '<div class="card-meta">' +
      '<div class="card-title">' + anime.title + "</div>" +
      subHtml +
      "</div></div>";
  }
  return html;
}

function bindCardClicks(container, list) {
  container.querySelectorAll(".anime-card").forEach(function (card, idx) {
    card.addEventListener("click", function () {
      ANIMES = list;
      cardIndex = idx;
      currentArea = "cards";
      updateFocus();
      openAnimeDetail(list[idx]);
    });
  });
}

function renderCards() {
  const row = document.getElementById("cards-row");
  if (!row) return;
  row.innerHTML = buildCardsHtml(ANIMES, false);
  bindCardClicks(row, ANIMES);
  renderContinueStrip();
}

/* Franja "Continuar viendo" (Inicio): hasta 5 animes empezados y sin terminar. Sin historial no se muestra. */
let continueList = [];
let continueIndex = 0;

function continueRemainingLabel(ms) {
  const m = Math.max(1, Math.round(ms / 60000));
  if (m >= 60) return Math.floor(m / 60) + ":" + String(m % 60).padStart(2, "0") + " h";
  return m + " min";
}

function renderContinueStrip() {
  const strip = document.getElementById("continue-strip");
  const row = document.getElementById("continue-row");
  if (!strip || !row) return;
  let entries = [];
  try {
    entries = historyEntriesSorted()
      .filter(function (e) { return e && e.anime && e.anime.id && e.lastEp > 0 && !isCompleted(e); })
      .slice(0, 5);
  } catch (_) { }
  continueList = entries.map(function (e) { return e.anime; });
  row.textContent = "";
  strip.classList.toggle("hidden", entries.length === 0);
  document.getElementById("view-inicio")?.classList.toggle("has-continue", entries.length > 0);
  entries.forEach(function (e, idx) {
    const r = e.resume && e.resume.ep === e.lastEp && e.resume.pos >= 30000 ? e.resume : null;
    const durMs = r && r.dur > 0 ? r.dur : e.durMs || 0;
    let sub = "Ep. " + e.lastEp;
    let pct = 0;
    if (r) {
      if (durMs > r.pos) {
        sub += " · quedan " + continueRemainingLabel(durMs - r.pos);
        pct = Math.min(100, Math.max(0, (r.pos / durMs) * 100));
      } else {
        sub += " · " + formatMs(r.pos);
      }
    }
    const chip = document.createElement("div");
    chip.className = "continue-chip";
    const img = document.createElement("img");
    img.alt = "";
    img.src = e.anime.cover_small || e.anime.cover || "";
    img.addEventListener("error", function () { img.style.visibility = "hidden"; });
    const body = document.createElement("div");
    body.className = "continue-body";
    const t = document.createElement("div");
    t.className = "continue-title";
    t.textContent = e.anime.title || "";
    const s = document.createElement("div");
    s.className = "continue-sub";
    s.textContent = sub;
    body.appendChild(t);
    body.appendChild(s);
    if (pct > 0) {
      const bar = document.createElement("div");
      bar.className = "continue-bar";
      const fill = document.createElement("span");
      fill.style.width = pct.toFixed(1) + "%";
      bar.appendChild(fill);
      body.appendChild(bar);
    }
    chip.appendChild(img);
    chip.appendChild(body);
    chip.addEventListener("click", function () {
      continueIndex = idx;
      currentArea = "continue";
      updateFocus();
      openAnimeDetail(continueList[idx]);
    });
    row.appendChild(chip);
  });
}

function continueVisible() {
  const strip = document.getElementById("continue-strip");
  return !!strip && !strip.classList.contains("hidden") && continueList.length > 0;
}

let catalogPage = 1;
const CATALOG_PAGE_SIZE = 25;
const CATALOG_MAX_PAGES = 10;

function renderCatalogRangePills() {
  const pillsWrap = document.getElementById("catalog-range-pills");
  if (!pillsWrap) return;
  pillsWrap.innerHTML = "";

  for (let p = 1; p <= CATALOG_MAX_PAGES; p++) {
    const start = (p - 1) * CATALOG_PAGE_SIZE + 1;
    const end = p * CATALOG_PAGE_SIZE;
    const pill = document.createElement("button");
    pill.className = "range-pill" + (p === catalogPage ? " active" : "");
    pill.textContent = start + " - " + end;
    pill.addEventListener("click", function () {
      applyCatalogFilters(p);
    });
    pillsWrap.appendChild(pill);
  }
}

async function applyCatalogFilters(targetPage) {
  catalogPage = typeof targetPage === "number" ? targetPage : 1;

  const genreVal = document.getElementById("filter-genre")?.value || "ALL";
  const sortVal = document.getElementById("filter-sort")?.value || "POPULAR";
  const yearVal = document.getElementById("filter-year")?.value || "";
  const formatVal = document.getElementById("filter-format")?.value || "";
  const grid = document.getElementById("catalog-grid");

  renderCatalogRangePills();
  if (grid) {
    grid.innerHTML = skeletonCardsHtml(12);
  }

  try {
    const pageItems = await invoke("get_catalog_page", {
      page: catalogPage,
      genre: genreVal,
      sort: sortVal,
      year: yearVal !== "" ? yearVal : null,
      format: formatVal !== "" ? formatVal : null,
    });
    console.log("[Catalog] respuesta en pestaña:", activeTab, "| página", catalogPage);
    // Si el usuario ya salió del catálogo (p. ej. al inicio), esta respuesta tardía no debe
    // reemplazar ANIMES ni mover el foco/hero de la pestaña actual.
    if (activeTab !== "catalogo" && activeTab !== "detail") return;
    ANIMES = pageItems || [];

    cardIndex = 0;
    if (grid) {
      grid.innerHTML =
        ANIMES.length > 0
          ? buildCardsHtml(ANIMES, true)
          : emptyStateHtml("No hay más animes en este rango o género", "Prueba con otro filtro.");
      bindCardClicks(grid, ANIMES);
      grid.scrollTop = 0;
    }
    updateFocus();
  } catch (err) {
    if (grid) {
      grid.innerHTML = emptyStateHtml("No se pudo cargar el catálogo", escHtml(String(err)));
    }
  }
}

function renderEpisodeBar(anime, maxEp, currentEp) {
  const bar = document.getElementById("episode-bar");
  const list = document.getElementById("episode-list");
  const label = document.getElementById("now-playing-text");

  if (!bar || !list || !label) return;

  label.textContent = "Último visto: " + anime.title + " — " + episodeLabel(anime, currentEp);

  const count = Math.max(maxEp, currentEp, 1);
  let html = "";
  for (let i = 1; i <= count; i++) {
    const isCurrent = i === currentEp ? "current" : "";
    html += '<button class="ep-pill ' + isCurrent + '" data-ep="' + i + '">Ep. ' + i + "</button>";
  }
  // Una película/OVA/especial no necesita la fila de "Ep. 1"
  list.innerHTML = movieModeFormat(anime) ? "" : html;
  bar.classList.remove("hidden");

  list.querySelectorAll(".ep-pill").forEach(function (btn, idx) {
    btn.addEventListener("click", function () {
      episodeIndex = idx;
      iniciarReproduccion(anime, idx + 1, count);
    });
  });
}

function updateHero(anime) {
  if (!anime) return;
  document.getElementById("hero-title").textContent = anime.title;
  document.getElementById("hero-desc").textContent = anime.desc;
  // Línea de datos: ★ puntuación · año · N episodios (solo lo que se conoce)
  const heroMeta = document.getElementById("hero-meta");
  if (heroMeta) {
    const mp = [];
    if (anime.score) mp.push("★ " + (anime.score / 10).toFixed(1));
    if (anime.season_year) mp.push(String(anime.season_year));
    const te = anime.total_episodes || 0;
    if (te > 0) mp.push(te + (te === 1 ? " episodio" : " episodios"));
    heroMeta.textContent = mp.join(" · ");
    heroMeta.classList.toggle("hidden", mp.length === 0);
  }
  const heroBadge = document.getElementById("hero-badge");
  if (heroBadge) {
    const live = anime.status === "RELEASING";
    heroBadge.textContent = live ? "EN EMISIÓN" : "";
    heroBadge.classList.toggle("hidden", !live);
  }
  document.getElementById("hero-banner").style.backgroundImage = "url('" + (anime.banner || anime.cover) + "')";
  refreshSaveButtons();
}

/* =====================================================================
   CÁLCULO DE COLUMNAS Y SISTEMA CENTRALIZADO DE FOCO D-PAD
   ===================================================================== */
function getColumnsCountInContainer(containerSelector, itemSelector) {
  const container = document.querySelector(containerSelector);
  if (!container) return 1;
  const items = container.querySelectorAll(itemSelector);
  if (items.length < 2) return 1;
  const firstTop = items[0].offsetTop;
  let cols = 0;
  for (let i = 0; i < items.length; i++) {
    if (items[i].offsetTop === firstTop) cols++;
    else break;
  }
  return Math.max(1, cols);
}

function getFilterItems() {
  if (activeTab === "historial") {
    return Array.from(document.querySelectorAll("#historial-pills .range-pill"));
  }
  return Array.from(
    document.querySelectorAll("#view-catalogo .cr-select, #catalog-range-pills .range-pill")
  );
}

function isEpisodeBarVisible() {
  const bar = document.getElementById("episode-bar");
  return bar && !bar.classList.contains("hidden");
}

function updateFocus() {
  document.querySelectorAll(".focused").forEach(function (el) {
    el.classList.remove("focused");
  });

  if (activeTab === "detail") {
    if (detailSection === "back") {
      const btn = document.getElementById(detailExitFocus && detailExitVisible() ? "detail-exit-btn" : "detail-back-btn");
      btn?.classList.add("focused");
      // Arriba del todo: así el botón no queda pegado al borde ni recortado
      document.getElementById("view-detail")?.scrollTo({ top: 0, behavior: "smooth" });
    } else if (detailSection === "actions") {
      const btns = detailActionBtns();
      detailActionIndex = Math.max(0, Math.min(detailActionIndex, btns.length - 1));
      btns[detailActionIndex]?.classList.add("focused");
      // La cabecera (con "← Volver") cabe entera arriba: al volver a los botones, subir del todo
      document.getElementById("view-detail")?.scrollTo({ top: 0, behavior: "smooth" });


    } else if (detailSection === "ranges") {
      const rangePills = document.querySelectorAll("#detail-range-pills .range-pill");
      if (rangePills.length > 0) {
        detailRangeIndex = Math.max(0, Math.min(detailRangeIndex, rangePills.length - 1));
        rangePills[detailRangeIndex].classList.add("focused");
        rangePills[detailRangeIndex].scrollIntoView({ behavior: "auto", inline: "center", block: "nearest" });
      }
    } else if (detailSection === "grid") {
      const epCards = document.querySelectorAll("#detail-episodes-grid .detail-ep-card");
      if (epCards.length > 0) {
        detailGridIndex = Math.max(0, Math.min(detailGridIndex, epCards.length - 1));
        epCards[detailGridIndex].classList.add("focused");
        epCards[detailGridIndex].scrollIntoView({ behavior: "smooth", block: "nearest" });
      }
    } else if (detailSection === "extra") {
      const extraRows = document.querySelectorAll("#detail-extra .rel-row");
      if (extraRows.length > 0) {
        detailExtraRow = Math.max(0, Math.min(detailExtraRow, extraRows.length - 1));
        const cardsInRow = extraRows[detailExtraRow].children;
        detailExtraIndex = Math.max(0, Math.min(detailExtraIndex, cardsInRow.length - 1));
        const target = cardsInRow[detailExtraIndex];
        if (target) {
          target.classList.add("focused");
          target.scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
        }
      }
    }
    return;
  }

  if (currentArea === "cards" && ANIMES.length > 0) {
    const activeContainer = document.getElementById("view-" + activeTab) || document;
    const cards = activeContainer.querySelectorAll(".anime-card");
    cardIndex = Math.max(0, Math.min(cardIndex, cards.length - 1));
    if (cards[cardIndex]) {
      cards[cardIndex].classList.add("focused");
      cards[cardIndex].scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
      if (activeTab === "inicio") {
        updateHero(ANIMES[cardIndex]);
      }
    }
  } else if (currentArea === "filters" && (activeTab === "catalogo" || activeTab === "historial")) {
    const filterItems = getFilterItems();
    filterIndex = Math.max(0, Math.min(filterIndex, filterItems.length - 1));
    if (filterItems[filterIndex]) {
      filterItems[filterIndex].classList.add("focused");
      filterItems[filterIndex].scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
    }
  } else if (currentArea === "search_bar" && activeTab === "buscar") {
    const input = document.getElementById("anime-search-input");
    const btn = document.getElementById("anime-search-btn");
    if (searchBarIndex === 0 && input) {
      input.classList.add("focused");
    } else if (btn) {
      btn.classList.add("focused");
    }
  } else if (currentArea === "continue") {
    const chips = document.querySelectorAll("#continue-row .continue-chip");
    continueIndex = Math.max(0, Math.min(continueIndex, chips.length - 1));
    if (chips[continueIndex]) {
      chips[continueIndex].classList.add("focused");
      chips[continueIndex].scrollIntoView({ behavior: "smooth", inline: "nearest", block: "nearest" });
    }
  } else if (currentArea === "play") {
    const heroSave = document.getElementById("hero-save");
    if (heroActionIndex === 1 && heroSave) heroSave.classList.add("focused");
    else { heroActionIndex = 0; document.getElementById("hero-play")?.classList.add("focused"); }
  } else if (currentArea === "settings_view") {
    const opts = document.querySelectorAll("#settings-options .settings-opt");
    settingsIndex = Math.max(0, Math.min(settingsIndex, opts.length - 1));
    if (opts[settingsIndex]) {
      opts[settingsIndex].classList.add("focused");
      opts[settingsIndex].scrollIntoView({ behavior: "auto", block: "nearest" });
    }
  } else if (currentArea === "sidebar") {
    const navBtns = document.querySelectorAll(".nav-btn");
    sideIndex = Math.max(0, Math.min(sideIndex, navBtns.length - 1));
    if (navBtns[sideIndex]) {
      navBtns[sideIndex].classList.add("focused");
    }
  } else if (currentArea === "episodes") {
    const pills = document.querySelectorAll("#episode-list .ep-pill");
    episodeIndex = Math.max(0, Math.min(episodeIndex, pills.length - 1));
    if (pills[episodeIndex]) {
      pills[episodeIndex].classList.add("focused");
      pills[episodeIndex].scrollIntoView({ behavior: "smooth", inline: "center", block: "nearest" });
    }
  }
}
/* =====================================================================
   EJECUCIÓN DE REPRODUCCIÓN
   ===================================================================== */
/* =====================================================================
   PERFIL DE RENDIMIENTO (solo Android: TV y celular)
   auto = la app detecta si el equipo es de gama baja | low = liviano | normal
   ===================================================================== */
let settingsIndex = 0;
const PERFIL_OPCIONES = [
  { id: "auto", titulo: "Automático", desc: "La app detecta si tu equipo es de gama baja (recomendado)." },
  { id: "low", titulo: "Liviano", desc: "Para equipos con poca memoria: menos animaciones y subtítulos más simples." },
  { id: "normal", titulo: "Normal", desc: "Todos los efectos y la mejor calidad. Para equipos potentes." },
];

/* Subtítulos con estilo (solo Android). auto = con estilo en TV y simples en teléfonos */
const SUBS_ESTILO_OPCIONES = [
  { id: "auto", titulo: "Automático", desc: "Con estilo en TV; en teléfonos, simples (más fiables)." },
  { id: "estilo", titulo: "Con estilo", desc: "Respeta carteles y efectos de los fansubs. Puede verse mal en algunos teléfonos." },
  { id: "simple", titulo: "Simple", desc: "Texto blanco con borde negro, siempre legible." },
];

function crSubsEstilo() {
  try {
    const v = String(nativeRead("subs_estilo") || "").replace(/"/g, "").trim();
    if (v === "estilo" || v === "simple") return v;
  } catch (_) { }
  return "auto";
}

function setSubsEstilo(id) {
  nativeWrite("subs_estilo", id);
  renderSettingsTab();
  updateFocus();
  showInfoToast("Subtítulos: " + (SUBS_ESTILO_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo + " (se aplica al abrir el siguiente episodio)");
}

/* Modo de audio. normal = como siempre | latino (beta) = botón extra en el selector para buscar doblaje latino */
const AUDIO_OPCIONES = [
  { id: "normal", titulo: "Normal", desc: "Subtítulos en español, como hasta ahora." },
  { id: "latino", titulo: "Audio latino (beta)", desc: "Busca primero versiones con doblaje latino y abre el selector ordenado: verificadas, con \"latino\" en el título y posibles multi-audio. Si el video no trae la pista, se usan los subtítulos normales." },
];

function crAudioModo() {
  try { if (localStorage.getItem("cr_audio_modo") === "latino") return "latino"; } catch (_) { }
  try { if (String(nativeRead("audio_modo") || "").replace(/"/g, "").trim() === "latino") return "latino"; } catch (_) { }
  return "normal";
}

function setAudioModo(id) {
  try { localStorage.setItem("cr_audio_modo", id); } catch (_) { }
  nativeWrite("audio_modo", id);
  renderSettingsTab();
  updateFocus();
  showInfoToast("Modo de audio: " + (AUDIO_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo);
}

/* Fuente de reproducción en PC: TorBox (como siempre) o torrent directo sin cuenta (P2P, beta). */
const FUENTE_OPCIONES = [
  { id: "torbox", titulo: "TorBox (recomendado)", desc: "Empieza rápido y casi nunca se corta. Necesitas tu clave de TorBox." },
  { id: "p2p", titulo: "Sin TorBox (beta)", desc: "No necesitas cuenta, pero puede tardar en empezar o cortarse con animes poco vistos. Otras personas pueden ver tu IP: si te importa, usa una VPN. La primera vez Windows pedirá permiso de red: pulsa Permitir." },
];

function crFuenteActual() {
  try { if (localStorage.getItem("cr_fuente") === "p2p") return "p2p"; } catch (_) { }
  return "torbox";
}

/* ¿Se está usando el modo sin TorBox? (solo PC: o lo eligió el usuario, o no hay clave de TorBox) */
function crModoSinTorbox() {
  if (window.AndroidExo) return false;
  if (crFuenteActual() === "p2p") return true;
  return !!(crClavesEstado && crClavesEstado.torbox && !crClavesEstado.torbox.set);
}

function applyFuente() {
  try {
    if (window.AndroidExo || typeof invoke !== "function") return;
    const r = invoke("set_p2p_mode", { on: crFuenteActual() === "p2p" });
    if (r && typeof r.catch === "function") r.catch(function () { });
  } catch (_) { }
}

function setFuente(id) {
  try { localStorage.setItem("cr_fuente", id); } catch (_) { }
  applyFuente();
  renderSettingsTab();
  updateFocus();
  showInfoToast("Fuente guardada: " + (FUENTE_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo);
}

/* Uso de red del reproductor en PC (buffer de mpv). normal = valores de siempre. */
const RED_OPCIONES = [
  { id: "ahorro", titulo: "Ahorro", desc: "Descarga poco por adelantado. Para internet lenta o con límite de datos." },
  { id: "normal", titulo: "Normal", desc: "El equilibrio de siempre." },
  { id: "maximo", titulo: "Máximo", desc: "Descarga mucho por adelantado. Menos cortes si tienes buena conexión." },
];

function crRedActual() {
  try {
    const v = String(localStorage.getItem("cr_red") || "");
    if (v === "ahorro" || v === "maximo") return v;
  } catch (_) { }
  return "normal";
}

function applyRedProfile() {
  try {
    if (window.AndroidExo || typeof invoke !== "function") return;
    const r = invoke("set_net_profile", { level: crRedActual() });
    if (r && typeof r.catch === "function") r.catch(function () { });
  } catch (_) { }
}

function setRed(id) {
  try { localStorage.setItem("cr_red", id); } catch (_) { }
  applyRedProfile();
  renderSettingsTab();
  updateFocus();
  showInfoToast("Uso de red guardado: " + (RED_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo + " (aplica al abrir el siguiente episodio)");
}

/* Color de acento (solo cambia las variables CSS --accent / --accent-rgb; naranja = como siempre) */
const ACENTO_OPCIONES = [
  { id: "naranja", titulo: "Naranja", desc: "Color original.", hex: "#f47521", rgb: "244, 117, 33" },
  { id: "azul", titulo: "Azul", desc: "Azul brillante.", hex: "#2e8bff", rgb: "46, 139, 255" },
  { id: "morado", titulo: "Morado", desc: "Violeta suave.", hex: "#a35cff", rgb: "163, 92, 255" },
  { id: "verde", titulo: "Verde", desc: "Verde menta.", hex: "#22c55e", rgb: "34, 197, 94" },
  { id: "rosa", titulo: "Rosa", desc: "Rosa fuerte.", hex: "#ff4d8d", rgb: "255, 77, 141" },
  { id: "rojo", titulo: "Rojo", desc: "Rojo intenso.", hex: "#ef4444", rgb: "239, 68, 68" },
];

function crAcentoActual() {
  let v = "";
  try { v = String(localStorage.getItem("cr_acento") || ""); } catch (_) { }
  if (!v) { try { v = String(nativeRead("acento") || "").replace(/"/g, "").trim(); } catch (_) { } }
  return ACENTO_OPCIONES.some(function (o) { return o.id === v; }) ? v : "naranja";
}

function applyAccent() {
  try {
    const op = ACENTO_OPCIONES.find(function (o) { return o.id === crAcentoActual(); }) || ACENTO_OPCIONES[0];
    const st = document.documentElement.style;
    if (op.id === "naranja") {
      st.removeProperty("--accent");
      st.removeProperty("--accent-rgb");
      st.removeProperty("--accent-glow");
      st.removeProperty("--accent-soft");
      st.removeProperty("--accent-line");
    } else {
      st.setProperty("--accent", op.hex);
      st.setProperty("--accent-rgb", op.rgb);
      st.setProperty("--accent-glow", "rgba(" + op.rgb + ", 0.45)");
      st.setProperty("--accent-soft", "rgba(" + op.rgb + ", 0.16)");
      st.setProperty("--accent-line", "rgba(" + op.rgb + ", 0.55)");
    }
  } catch (_) { }
}

function setAcento(id) {
  try { localStorage.setItem("cr_acento", id); } catch (_) { }
  nativeWrite("acento", id);
  applyAccent();
  renderSettingsTab();
  updateFocus();
  showInfoToast("Color guardado: " + (ACENTO_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo);
}

/* Memoria de resultados de audio latino por anime (7 días): { "<id>": { found, n, ts } } */
const LATINO_CACHE_KEY = "cr_latino_cache";
const LATINO_CACHE_TTL_MS = 7 * 24 * 3600 * 1000;

function latinoCacheRead() {
  try { return JSON.parse(localStorage.getItem(LATINO_CACHE_KEY) || "{}") || {}; } catch (_) { return {}; }
}

function latinoCacheGet(animeId) {
  const e = latinoCacheRead()[String(animeId)];
  if (!e || Date.now() - (e.ts || 0) > LATINO_CACHE_TTL_MS) return null;
  return e;
}

function latinoCacheSet(animeId, n) {
  if (!animeId) return;
  const all = latinoCacheRead();
  const prev = all[String(animeId)];
  // Un episodio sin resultados no borra que la serie sí tiene doblaje
  if (n === 0 && prev && prev.found && Date.now() - (prev.ts || 0) <= LATINO_CACHE_TTL_MS) return;
  all[String(animeId)] = { found: n > 0, n: n, ts: Date.now() };
  try { localStorage.setItem(LATINO_CACHE_KEY, JSON.stringify(all)); } catch (_) { }
}

/* Etiqueta "Audio latino disponible" en la ficha (solo con el modo activado) */
function updateLatinoTag(anime) {
  const host = document.getElementById("detail-ep-count");
  if (!host) return;
  let tag = document.getElementById("detail-latino-tag");
  if (!tag) {
    tag = document.createElement("span");
    tag.id = "detail-latino-tag";
    tag.className = "source-tag es";
    tag.style.marginLeft = "12px";
    host.insertAdjacentElement("afterend", tag);
  }
  const e = anime && anime.id ? latinoCacheGet(anime.id) : null;
  if (crAudioModo() === "latino" && e && e.found) {
    tag.textContent = "🎧 Audio latino disponible";
    tag.style.display = "";
  } else {
    tag.style.display = "none";
  }
}

/* Tamaño de interfaz (solo Android). auto = se ajusta al ancho real de la pantalla. */
const ESCALA_OPCIONES = [
  { id: "auto", titulo: "Automático", desc: "Reduce la interfaz si la pantalla es de baja resolución (recomendado)." },
  { id: "normal", titulo: "Normal", desc: "Tamaño original." },
  { id: "compact", titulo: "Compacto", desc: "Más tarjetas por fila (85%)." },
  { id: "tiny", titulo: "Muy compacto", desc: "Aún más tarjetas por fila (70%)." },
];

function crEscalaActual() {
  try {
    if (!window.AndroidExo) {
      // PC: se guarda en localStorage; por defecto "normal" (sin cambios)
      const v = String(localStorage.getItem("cr_escala") || "");
      if (v === "compact" || v === "tiny") return v;
      return "normal";
    }
    if (window.AndroidExo && typeof window.AndroidExo.readKv === "function") {
      const v = String(window.AndroidExo.readKv("escala") || "").trim().replace(/"/g, "");
      if (v === "normal" || v === "compact" || v === "tiny") return v;
    }
  } catch (_) { }
  return "auto";
}

function applyUiScale() {
  // PC: solo actúa si el usuario eligió un tamaño distinto de "normal"
  try {
    if (!window.__crBaseW) window.__crBaseW = window.innerWidth || 1280;
    const id = crEscalaActual();
    let z = 1;
    if (id === "compact") z = 0.85;
    else if (id === "tiny") z = 0.7;
    else if (id === "auto") z = Math.max(0.7, Math.min(1, Math.round((window.__crBaseW / 1280) * 20) / 20));
    document.documentElement.style.zoom = z === 1 ? "" : String(z);
    document.documentElement.style.setProperty("--ui-zoom", String(z));
    window.CR_UI_ZOOM = z;
  } catch (_) { }
}

function crPerfilActual() {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.readKv === "function") {
      const v = String(window.AndroidExo.readKv("perfil") || "").trim().replace(/"/g, "");
      if (v === "low" || v === "normal") return v;
    }
  } catch (_) { }
  return "auto";
}

function crDetectLowEnd() {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.isLowEnd === "function") {
      return !!window.AndroidExo.isLowEnd();
    }
  } catch (_) { }
  return false;
}

function applyLowEndClass() {
  const low = crDetectLowEnd();
  window.CR_LOW_END = low;
  document.documentElement.classList.toggle("low-end", low);
  // El desplazamiento suave es costoso en equipos de gama baja
  if (!window.__crOrigScrollIntoView) window.__crOrigScrollIntoView = Element.prototype.scrollIntoView;
  if (low) {
    Element.prototype.scrollIntoView = function (arg) {
      const opts = arg && typeof arg === "object" ? Object.assign({}, arg, { behavior: "auto" }) : arg;
      return window.__crOrigScrollIntoView.call(this, opts);
    };
  } else {
    Element.prototype.scrollIntoView = window.__crOrigScrollIntoView;
  }
}

function renderSettingsTabClasico() {
  const box = document.getElementById("settings-options");
  const info = document.getElementById("settings-info");
  if (!box) return;
  const actual = crPerfilActual();
  let infoTxt = "";
  try {
    if (window.AndroidExo && typeof window.AndroidExo.deviceInfo === "function") {
      const p = String(window.AndroidExo.deviceInfo()).split("|");
      infoTxt = "Memoria del equipo: " + p[0] + " MB · Detectado como " + (p[1] === "true" ? "gama baja" : "gama normal") +
        ". Perfil en uso: " + (crDetectLowEnd() ? "liviano" : "normal") + ".";
    }
  } catch (_) { }
  if (info) info.textContent = infoTxt + " Los cambios del reproductor se aplican al abrir el siguiente episodio.";
  box.innerHTML = "";
  (window.AndroidExo ? PERFIL_OPCIONES : []).forEach(function (op, i) {
    const b = document.createElement("button");
    b.className = "settings-opt" + (op.id === actual ? " selected" : "");
    b.innerHTML = '<div class="so-title">' + (op.id === actual ? "✓ " : "") + op.titulo + '</div><div class="so-desc">' + op.desc + "</div>";
    b.addEventListener("click", function () { settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b); setPerfil(op.id); });
    box.appendChild(b);
  });
  const escActual = crEscalaActual();
  const h = document.createElement("div");
  h.className = "settings-info";
  h.textContent = "Tamaño de interfaz";
  box.appendChild(h);
  ESCALA_OPCIONES.filter(function (o) { return window.AndroidExo || o.id !== "auto"; }).forEach(function (op, j) {
    const b = document.createElement("button");
    b.className = "settings-opt" + (op.id === escActual ? " selected" : "");
    b.innerHTML = '<div class="so-title">' + (op.id === escActual ? "✓ " : "") + op.titulo + '</div><div class="so-desc">' + op.desc + "</div>";
    b.addEventListener("click", function () { settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b); setEscala(op.id); });
    box.appendChild(b);
  });
  const audioActual = crAudioModo();
  const ha = document.createElement("div");
  ha.className = "settings-info";
  ha.textContent = "Audio de los episodios";
  box.appendChild(ha);
  AUDIO_OPCIONES.forEach(function (op, k) {
    const b = document.createElement("button");
    b.className = "settings-opt" + (op.id === audioActual ? " selected" : "");
    b.innerHTML = '<div class="so-title">' + (op.id === audioActual ? "✓ " : "") + op.titulo + '</div><div class="so-desc">' + op.desc + "</div>";
    b.addEventListener("click", function () { settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b); setAudioModo(op.id); });
    box.appendChild(b);
  });
  if (!window.AndroidExo) {
    const fuenteActual = crFuenteActual();
    const hf = document.createElement("div");
    hf.className = "settings-info";
    hf.textContent = "De dónde se descargan los episodios";
    box.appendChild(hf);
    FUENTE_OPCIONES.forEach(function (op) {
      const b = document.createElement("button");
      b.className = "settings-opt" + (op.id === fuenteActual ? " selected" : "");
      b.innerHTML = '<div class="so-title">' + (op.id === fuenteActual ? "✓ " : "") + op.titulo + '</div><div class="so-desc">' + op.desc + "</div>";
      b.addEventListener("click", function () { settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b); setFuente(op.id); });
      box.appendChild(b);
    });
    const redActual = crRedActual();
    const hr = document.createElement("div");
    hr.className = "settings-info";
    hr.textContent = "Uso de red del reproductor";
    box.appendChild(hr);
    RED_OPCIONES.forEach(function (op) {
      const b = document.createElement("button");
      b.className = "settings-opt" + (op.id === redActual ? " selected" : "");
      b.innerHTML = '<div class="so-title">' + (op.id === redActual ? "✓ " : "") + op.titulo + '</div><div class="so-desc">' + op.desc + "</div>";
      b.addEventListener("click", function () { settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b); setRed(op.id); });
      box.appendChild(b);
    });
  }
  const acActual = crAcentoActual();
  const hc = document.createElement("div");
  hc.className = "settings-info";
  hc.textContent = "Color de la interfaz";
  box.appendChild(hc);
  ACENTO_OPCIONES.forEach(function (op) {
    const b = document.createElement("button");
    b.className = "settings-opt" + (op.id === acActual ? " selected" : "");
    b.innerHTML = '<div class="so-title"><span style="display:inline-block;width:12px;height:12px;border-radius:50%;background:' + op.hex + ';margin-right:8px;"></span>' +
      (op.id === acActual ? "✓ " : "") + op.titulo + '</div><div class="so-desc">' + op.desc + "</div>";
    b.addEventListener("click", function () { settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b); setAcento(op.id); });
    box.appendChild(b);
  });

  /* Claves de API: cada usuario pone las suyas (se guardan solo en su equipo) */
  const hk = document.createElement("div");
  hk.className = "settings-info";
  hk.textContent = "Tus claves (solo se guardan en este equipo)";
  box.appendChild(hk);
  CLAVES_OPCIONES.forEach(function (op) {
    const st = crClavesEstado && crClavesEstado[op.id];
    const puesta = !!(st && st.set);
    const estado = !crClavesEstado ? "…" : puesta ? "✓ Guardada" + (st.last4 ? " (termina en " + st.last4 + ")" : "") : "Sin configurar";
    if (op.id === "torbox" && window.AndroidExo) box.appendChild(linkElemento());
    const b = document.createElement("button");
    b.className = "settings-opt" + (puesta ? " selected" : "");
    b.innerHTML = '<div class="so-title">' + op.titulo + " · " + estado + '</div><div class="so-desc">' + op.desc + "</div>";
    b.addEventListener("click", function () {
      settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), b);
      editarClave(op, b);
    });
    box.appendChild(b);

    // Enlace a la página donde se saca la clave
    const bl = document.createElement("button");
    bl.className = "settings-opt";
    bl.innerHTML = '<div class="so-title">🔗 Abrir la página de ' + op.sitio + '</div><div class="so-desc">' + op.url + "</div>";
    bl.addEventListener("click", function () {
      settingsIndex = Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), bl);
      abrirEnlace(op.url);
    });
    box.appendChild(bl);

    // QR para abrir esa misma página desde el celular (útil en la TV)
    const abierto = crQrAbierto === op.id;
    const bq = document.createElement("button");
    bq.className = "settings-opt";
    bq.innerHTML = '<div class="so-title">📱 ' + (abierto ? "Ocultar" : "Mostrar") + " QR de " + op.sitio + '</div>' +
      (abierto
        ? '<div class="so-desc">Escanéalo con la cámara del celular.</div><img class="settings-qr" alt="QR de ' + op.sitio + '" src="https://api.qrserver.com/v1/create-qr-code/?size=220x220&margin=8&data=' + encodeURIComponent(op.url) + '">'
        : '<div class="so-desc">Para abrir la página desde tu celular.</div>');
    bq.addEventListener("click", function () {
      crQrAbierto = abierto ? null : op.id;
      renderSettingsTab();
      const nb = document.querySelectorAll("#settings-options .settings-opt");
      settingsIndex = Math.max(0, Math.min(settingsIndex, nb.length - 1));
      updateFocus();
    });
    box.appendChild(bq);
  });

  const bb = document.createElement("button");
  bb.className = "settings-opt";
  bb.innerHTML = '<div class="so-title">👋 Ver la bienvenida otra vez</div><div class="so-desc">Un repaso rápido de cómo se usa la app.</div>';
  bb.addEventListener("click", bienvenidaAbrir);
  box.appendChild(bb);
}

/* =====================================================================
   AJUSTES EN PC (rediseño): menú de secciones a la izquierda y filas
   (título + descripción a la izquierda, control a la derecha).
   En Android se sigue usando el diseño de siempre (renderSettingsTabClasico).
   Las acciones (setEscala, setAcento, setAudioModo, setFuente, setRed,
   editarClave, abrirEnlace, bienvenidaAbrir) son las mismas de antes.
   ===================================================================== */
/* =====================================================================
   ACTUALIZACIONES REMOTAS (GitHub Releases del repo público).
   - Solo consulta ese repo (UPD_REPO). Nunca instala sin que el usuario lo pida.
   - Android: descarga el APK, Kotlin comprueba SHA-256 (del release), que sea el mismo
     paquete y una versión mayor; después abre el instalador de Android (que exige la
     misma firma). PC: abre la página de descarga.
   ===================================================================== */
const UPD_REPO = "jerson031/NextAnime-TV-1.0";
const UPD_VERSION_RESPALDO = "1.0.0";
let crUpd = { estado: "idle", actual: "", nueva: "", notas: "", pagina: "", apk: "", sha: "", pct: 0, msg: "" };
let crUpdTimer = null;

async function updVersionActual() {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.appVersion === "function") {
      const v = String(window.AndroidExo.appVersion() || "").trim();
      if (v) return v;
    }
  } catch (_) { }
  try {
    const ap = window.__TAURI__ && window.__TAURI__.app;
    if (ap && typeof ap.getVersion === "function") {
      const v = String(await ap.getVersion() || "").trim();
      if (v) return v;
    }
  } catch (_) { }
  return UPD_VERSION_RESPALDO;
}

/* Compara "v1.2.3" con "1.2" ... (solo números; ignora lo que venga tras un guion). */
function updCmp(a, b) {
  const num = function (x) { return String(x || "").replace(/^v/i, "").split("-")[0].split(".").map(function (n) { return parseInt(n, 10) || 0; }); };
  const A = num(a), B = num(b);
  for (let i = 0; i < Math.max(A.length, B.length); i++) {
    const d = (A[i] || 0) - (B[i] || 0);
    if (d !== 0) return d > 0 ? 1 : -1;
  }
  return 0;
}

function updRepintar() {
  try {
    if (typeof activeTab !== "undefined" && activeTab !== "ajustes") return;
    if (document.querySelector("#settings-options .settings-key-edit")) return;
    if (document.querySelector("#settings-options .set-wrap") && crSetSeccion === "acerca") {
      renderSettingsTabPC();
      const n = document.querySelectorAll("#settings-options .settings-opt").length;
      if (settingsIndex >= n) settingsIndex = Math.max(0, n - 1);
      if (currentArea === "settings_view") updateFocus();
    } else if (document.querySelector("#settings-options .set-wrap")) {
      renderSettingsTabPC();
      if (currentArea === "settings_view") updateFocus();
    }
  } catch (_) { }
}

async function updBuscar(silencioso) {
  if (!silencioso) { crUpd.estado = "buscando"; crUpd.msg = ""; updRepintar(); }
  try {
    crUpd.actual = await updVersionActual();
    const ctl = typeof AbortController === "function" ? new AbortController() : null;
    const to = setTimeout(function () { if (ctl) ctl.abort(); }, 12000);
    let r;
    try {
      r = await fetch("https://api.github.com/repos/" + UPD_REPO + "/releases/latest", {
        headers: { Accept: "application/vnd.github+json" },
        signal: ctl ? ctl.signal : undefined,
      });
    } finally { clearTimeout(to); }
    if (r.status === 404) {
      if (!silencioso) { crUpd.estado = "error"; crUpd.msg = "Todavía no hay versiones publicadas."; }
      updRepintar();
      return;
    }
    if (!r.ok) throw new Error("GitHub respondió " + r.status);
    const rel = await r.json();
    const tag = String(rel.tag_name || "");
    if (!tag) throw new Error("Respuesta sin versión");
    if (updCmp(tag, crUpd.actual) <= 0) {
      if (!silencioso) crUpd.estado = "al_dia";
      updRepintar();
      return;
    }
    const assets = Array.isArray(rel.assets) ? rel.assets : [];
    const apk = assets.find(function (a) { return /^NextAnime-Universal-.+\.apk$/i.test(String(a.name || "")); });
    let sha = "";
    const body = String(rel.body || "");
    if (apk) {
      const dg = String(apk.digest || "");
      if (/^sha256:[0-9a-f]{64}$/i.test(dg)) sha = dg.slice(7).toLowerCase();
      else {
        const m = body.match(/([A-Za-z0-9._-]+\.apk)\W+sha256:\s*([0-9a-f]{64})/i);
        if (m && m[1] === apk.name) sha = m[2].toLowerCase();
      }
    }
    const notas = body.replace(/^.*sha256:.*$/gim, "").replace(/[#*`>]/g, "").replace(/\s+/g, " ").trim().slice(0, 300);
    crUpd.nueva = tag.replace(/^v/i, "");
    crUpd.notas = notas;
    crUpd.pagina = String(rel.html_url || ("https://github.com/" + UPD_REPO + "/releases"));
    crUpd.apk = apk && sha ? String(apk.browser_download_url || "") : "";
    crUpd.sha = sha;
    crUpd.estado = "nueva";
    updRepintar();
    if (silencioso) showInfoToast("Hay una versión nueva de NextAnime TV (" + crUpd.nueva + "). Entra a Ajustes → Acerca de.");
  } catch (e) {
    if (!silencioso) {
      crUpd.estado = "error";
      crUpd.msg = "No se pudo comprobar las actualizaciones. Revisa tu conexión e inténtalo de nuevo.";
    }
    updRepintar();
  }
}

/* Una comprobación silenciosa al abrir la app (máximo cada 12 horas). */
function updBuscarAlIniciar() {
  try {
    const k = "cr_upd_last";
    const last = parseInt(localStorage.getItem(k) || "0", 10) || 0;
    if (Date.now() - last < 12 * 3600 * 1000) return;
    localStorage.setItem(k, String(Date.now()));
  } catch (_) { }
  updBuscar(true);
}
setTimeout(updBuscarAlIniciar, 12000);

function updDescargar() {
  const ex = window.AndroidExo;
  if (!ex || typeof ex.updateStart !== "function") { abrirEnlace(crUpd.pagina); return; }
  let r = "";
  try { r = String(ex.updateStart(crUpd.apk, crUpd.sha)); } catch (_) { r = "error:No se pudo iniciar la descarga"; }
  if (r.indexOf("error:") === 0) { crUpd.estado = "error"; crUpd.msg = r.slice(6); updRepintar(); return; }
  crUpd.estado = "descargando";
  crUpd.pct = 0;
  updRepintar();
  clearInterval(crUpdTimer);
  crUpdTimer = setInterval(function () {
    let st = null;
    try { st = JSON.parse(String(ex.updateStatus())); } catch (_) { }
    if (!st) return;
    if (st.state === "downloading") {
      if (st.pct !== crUpd.pct) { crUpd.pct = st.pct; updRepintar(); }
    } else if (st.state === "ready") {
      clearInterval(crUpdTimer);
      crUpd.estado = "listo";
      updRepintar();
    } else if (st.state === "error") {
      clearInterval(crUpdTimer);
      crUpd.estado = "error";
      crUpd.msg = st.msg || "No se pudo descargar la actualización.";
      updRepintar();
    } else if (st.state === "idle") {
      clearInterval(crUpdTimer);
      crUpd.estado = "nueva";
      updRepintar();
    }
  }, 500);
}

function updCancelar() {
  try { if (window.AndroidExo && typeof window.AndroidExo.updateCancel === "function") window.AndroidExo.updateCancel(); } catch (_) { }
  clearInterval(crUpdTimer);
  crUpd.estado = "nueva";
  updRepintar();
}

function updInstalar() {
  let r = "";
  try { r = String(window.AndroidExo.updateInstall()); } catch (_) { r = "error:No se pudo abrir el instalador"; }
  if (r === "ok") showInfoToast("Se abrió el instalador de Android. Confirma para actualizar.");
  else if (r === "permiso") showInfoToast("Activa «Instalar apps desconocidas» para NextAnime TV y pulsa «Instalar ahora» otra vez.");
  else { crUpd.estado = "error"; crUpd.msg = r.replace(/^error:/, "") || "No se pudo instalar."; updRepintar(); }
}

const SET_SECCIONES = [
  { id: "interfaz", titulo: "Interfaz" },
  { id: "reproduccion", titulo: "Reproducción" },
  { id: "descargas", titulo: "Descargas y claves" },
  { id: "acerca", titulo: "Acerca de" },
];
let crSetSeccion = "interfaz";
/* Interruptor: en Android (TV y celular) usar el Ajustes nuevo. Si algo falla en un equipo,
   ponerlo en false y vuelve el Ajustes de siempre sin tocar nada más. */
const AJUSTES_NUEVO_ANDROID = true;

function renderSettingsTab() {
  if (window.AndroidExo && !AJUSTES_NUEVO_ANDROID) { renderSettingsTabClasico(); return; }
  renderSettingsTabPC();
}

function renderSettingsTabPC() {
  const box = document.getElementById("settings-options");
  const info = document.getElementById("settings-info");
  if (!box) return;
  box.classList.add("set-pc");
  if (info) info.textContent = "Los cambios del reproductor se aplican al abrir el siguiente episodio.";
  const hint = document.querySelector("#view-ajustes .section-hint");
  if (hint) hint.style.display = "none";
  box.innerHTML = "";

  const wrap = document.createElement("div");
  wrap.className = "set-wrap";
  const nav = document.createElement("div");
  nav.className = "set-nav";
  const panel = document.createElement("div");
  panel.className = "set-panel";
  wrap.appendChild(nav);
  wrap.appendChild(panel);
  box.appendChild(wrap);

  const idxDe = function (el) { return Array.prototype.indexOf.call(box.querySelectorAll(".settings-opt"), el); };

  SET_SECCIONES.forEach(function (sec) {
    const b = document.createElement("button");
    b.className = "settings-opt set-sec" + (sec.id === crSetSeccion ? " active" : "");
    b.textContent = ((window.AndroidExo && sec.id === "descargas") ? "Claves" : sec.titulo) +
      (sec.id === "acerca" && crUpd.estado === "nueva" ? "  •" : "");
    b.dataset.row = "nav";
    b.addEventListener("click", function () {
      crSetSeccion = sec.id;
      renderSettingsTabPC();
      const i = SET_SECCIONES.findIndex(function (x) { return x.id === sec.id; });
      settingsIndex = Math.max(0, i);
      updateFocus();
    });
    nav.appendChild(b);
  });

  let fila = 0;
  /* Crea una fila y devuelve su zona de controles. */
  function nuevaFila(titulo, desc) {
    const row = document.createElement("div");
    row.className = "set-row";
    const col = document.createElement("div");
    col.className = "set-info-col";
    const t = document.createElement("div");
    t.className = "set-title";
    t.textContent = titulo;
    const d = document.createElement("div");
    d.className = "set-desc";
    d.textContent = desc || "";
    col.appendChild(t);
    if (desc) col.appendChild(d);
    const ctrl = document.createElement("div");
    ctrl.className = "set-ctrl";
    row.appendChild(col);
    row.appendChild(ctrl);
    panel.appendChild(row);
    fila++;
    return { row: row, ctrl: ctrl, n: fila - 1, cols: 0 };
  }
  /* Añade un botón (o segmento) a una fila: guarda fila/columna para moverse con el control remoto. */
  function nuevoControl(f, cls, texto, onClick) {
    const b = document.createElement("button");
    b.className = "settings-opt " + cls;
    if (texto != null) b.textContent = texto;
    b.dataset.row = String(f.n);
    b.dataset.col = String(f.cols++);
    b.addEventListener("click", function () {
      settingsIndex = idxDe(b);
      onClick();
    });
    return b;
  }
  function segmentos(titulo, opciones, actual, onPick) {
    const sel = opciones.find(function (o) { return o.id === actual; }) || opciones[0];
    const f = nuevaFila(titulo, sel ? sel.desc : "");
    const seg = document.createElement("div");
    seg.className = "set-seg";
    opciones.forEach(function (op) {
      const b = nuevoControl(f, "set-segbtn" + (op.id === actual ? " selected" : ""), op.titulo, function () { onPick(op.id); });
      seg.appendChild(b);
    });
    f.ctrl.appendChild(seg);
    return f;
  }

  if (crSetSeccion === "interfaz") {
    segmentos("Tamaño de interfaz", ESCALA_OPCIONES.filter(function (o) { return window.AndroidExo || o.id !== "auto"; }), crEscalaActual(), setEscala);

    const acActual = crAcentoActual();
    const opAc = ACENTO_OPCIONES.find(function (o) { return o.id === acActual; }) || ACENTO_OPCIONES[0];
    const fc = nuevaFila("Color de la interfaz", opAc.titulo + " · " + opAc.desc);
    const sw = document.createElement("div");
    sw.className = "set-swatches";
    ACENTO_OPCIONES.forEach(function (op) {
      const b = nuevoControl(fc, "set-sw" + (op.id === acActual ? " selected" : ""), null, function () { setAcento(op.id); });
      b.style.background = op.hex;
      b.title = op.titulo;
      b.setAttribute("aria-label", op.titulo);
      sw.appendChild(b);
    });
    fc.ctrl.appendChild(sw);

    const fb = nuevaFila("Bienvenida", "Un repaso rápido de cómo se usa la app.");
    fb.ctrl.appendChild(nuevoControl(fb, "set-btn", "Ver otra vez", bienvenidaAbrir));
  } else if (crSetSeccion === "reproduccion") {
    if (window.AndroidExo) {
      const fr = segmentos("Rendimiento del equipo", PERFIL_OPCIONES, crPerfilActual(), setPerfil);
      try {
        if (typeof window.AndroidExo.deviceInfo === "function") {
          const dp = String(window.AndroidExo.deviceInfo()).split("|");
          const extra = "Memoria: " + dp[0] + " MB · Detectado como " + (dp[1] === "true" ? "gama baja" : "gama normal") +
            ". Perfil en uso: " + (crDetectLowEnd() ? "liviano" : "normal") + ".";
          const dEl = fr.row.querySelector(".set-desc");
          if (dEl) dEl.textContent = (dEl.textContent ? dEl.textContent + " " : "") + extra;
        }
      } catch (_) { }
    }
    if (window.AndroidExo) segmentos("Subtítulos con estilo", SUBS_ESTILO_OPCIONES, crSubsEstilo(), setSubsEstilo);
    segmentos("Audio de los episodios", AUDIO_OPCIONES, crAudioModo(), setAudioModo);
    if (!window.AndroidExo) segmentos("Uso de red del reproductor", RED_OPCIONES, crRedActual(), setRed);
  } else if (crSetSeccion === "acerca") {
    const esAndroid = !!(window.AndroidExo && typeof window.AndroidExo.updateStart === "function");
    // La versión instalada se lee al abrir la pantalla (antes solo aparecía tras buscar)
    if (!crUpd.actual) updVersionActual().then(function (v) { crUpd.actual = v; updRepintar(); });
    const e = crUpd.estado;
    let d1 = "Versión instalada: " + (crUpd.actual || "…");
    if (e === "buscando") d1 = "Buscando actualizaciones…";
    else if (e === "al_dia") d1 = "Versión " + crUpd.actual + " · Ya tienes la última versión.";
    else if (e === "nueva" || e === "descargando" || e === "listo") d1 = "Versión instalada: " + crUpd.actual + " · Hay una nueva: " + crUpd.nueva;
    else if (e === "error") d1 = crUpd.msg || "No se pudo comprobar. Revisa tu conexión.";
    const f1 = nuevaFila("NextAnime TV", d1);
    f1.ctrl.appendChild(nuevoControl(f1, "set-btn" + (e === "nueva" ? "" : " primary"), e === "buscando" ? "Buscando…" : "Buscar actualizaciones", function () { if (crUpd.estado !== "buscando" && crUpd.estado !== "descargando") updBuscar(false); }));
    if (e === "nueva") {
      const f2 = nuevaFila("Hay una versión nueva: " + crUpd.nueva, crUpd.notas || "Ya se puede actualizar.");
      f2.ctrl.appendChild(nuevoControl(f2, "set-btn primary", esAndroid && crUpd.apk ? "Descargar e instalar" : "Abrir página de descarga", function () {
        if (esAndroid && crUpd.apk) updDescargar(); else abrirEnlace(crUpd.pagina);
      }));
    } else if (e === "descargando") {
      const f2 = nuevaFila("Descargando " + crUpd.nueva + "…", crUpd.pct + " %");
      f2.ctrl.appendChild(nuevoControl(f2, "set-btn", "Cancelar", updCancelar));
    } else if (e === "listo") {
      const f2 = nuevaFila("Lista para instalar", "La descarga se verificó. Android te pedirá confirmar la instalación.");
      f2.ctrl.appendChild(nuevoControl(f2, "set-btn primary", "Instalar ahora", updInstalar));
    }
    const f3 = nuevaFila("Versiones anteriores y novedades", "Todas las versiones se publican en GitHub.");
    f3.ctrl.appendChild(nuevoControl(f3, "set-btn", "Abrir GitHub", function () { abrirEnlace("https://github.com/" + UPD_REPO + "/releases"); }));
  } else {
    if (!window.AndroidExo) segmentos("De dónde se descargan los episodios", FUENTE_OPCIONES, crFuenteActual(), setFuente);
    CLAVES_OPCIONES.forEach(function (op) {
      const st = crClavesEstado && crClavesEstado[op.id];
      const puesta = !!(st && st.set);
      const estado = !crClavesEstado ? "…" : puesta ? "✓ Guardada" + (st.last4 ? " · termina en " + st.last4 : "") : "Sin configurar";
      const f = nuevaFila(op.titulo, op.desc);
      const badge = document.createElement("span");
      badge.className = "set-badge" + (puesta ? " ok" : "");
      badge.textContent = estado;
      f.ctrl.appendChild(badge);
      /* Android: conectar TorBox desde el celular (QR + código). Si ya está en curso, se muestra el panel debajo. */
      const conectar = window.AndroidExo && op.id === "torbox";
      if (conectar && !crLink) {
        f.ctrl.appendChild(nuevoControl(f, "set-btn primary", "Conectar con TorBox", linkIniciar));
      }
      const bp = nuevoControl(f, "set-btn" + (conectar ? "" : " primary"), puesta ? "Cambiar clave" : "Pegar clave", function () { editarClave(op, bp); });
      bp.dataset.clave = op.id;
      f.ctrl.appendChild(bp);
      f.ctrl.appendChild(nuevoControl(f, "set-btn", "Abrir página", function () { abrirEnlace(op.url); }));
      const abierto = crQrAbierto === op.id;
      f.ctrl.appendChild(nuevoControl(f, "set-btn", (abierto ? "Ocultar" : "Mostrar") + " QR", function () {
        crQrAbierto = abierto ? null : op.id;
        renderSettingsTabPC();
        const nb = document.querySelectorAll("#settings-options .settings-opt");
        settingsIndex = Math.max(0, Math.min(settingsIndex, nb.length - 1));
        updateFocus();
      }));
      if (conectar && crLink) {
        const fl = nuevaFila("", "");
        fl.row.className = "set-row set-linkrow";
        fl.row.innerHTML = "";
        const card = linkElemento();
        card.classList.add("set-linkcard");
        card.dataset.row = String(fl.n);
        card.dataset.col = "0";
        fl.cols = 1;
        fl.row.appendChild(card);
      }
      if (abierto) {
        const q = document.createElement("div");
        q.className = "set-qr";
        const im = document.createElement("img");
        im.className = "settings-qr";
        im.alt = "QR de " + op.sitio;
        im.src = "https://api.qrserver.com/v1/create-qr-code/?size=220x220&margin=8&data=" + encodeURIComponent(op.url);
        const tx = document.createElement("div");
        tx.textContent = "Escanéalo con la cámara del celular para abrir " + op.url;
        q.appendChild(im);
        q.appendChild(tx);
        panel.appendChild(q);
      }
    });
  }
}

/* Control remoto / teclado en el nuevo Ajustes de PC: ▲▼ cambian de fila, ◄► de control dentro de la fila.
   Devuelve true si ya manejó la tecla Enter (para que el llamador salga sin repintar). */
function settingsKeyPC(e, opts) {
  const cur = opts.item(settingsIndex);
  if (!cur) return false;
  const todos = Array.prototype.slice.call(opts);
  const navs = todos.filter(function (o) { return o.dataset.row === "nav"; });
  const panel = todos.filter(function (o) { return o.dataset.row !== "nav"; });
  const idx = function (el) { return todos.indexOf(el); };
  const fila = function (n) { return panel.filter(function (o) { return o.dataset.row === String(n); }); };
  const enNav = cur.dataset.row === "nav";
  const navActiva = navs.find(function (o) { return o.classList.contains("active"); }) || navs[0];
  if (e.key === "ArrowDown" || e.key === "ArrowUp") {
    e.preventDefault();
    const d = e.key === "ArrowDown" ? 1 : -1;
    if (enNav) {
      const i = navs.indexOf(cur) + d;
      if (i >= 0 && i < navs.length) settingsIndex = idx(navs[i]);
    } else {
      const f = fila(parseInt(cur.dataset.row, 10) + d);
      if (f.length) settingsIndex = idx(f[Math.min(parseInt(cur.dataset.col, 10), f.length - 1)]);
    }
  } else if (e.key === "ArrowLeft") {
    e.preventDefault();
    if (enNav) {
      currentArea = "sidebar";
    } else {
      const c = parseInt(cur.dataset.col, 10);
      const f = fila(cur.dataset.row);
      if (c > 0 && f[c - 1]) settingsIndex = idx(f[c - 1]);
      else if (navActiva) settingsIndex = idx(navActiva);
    }
  } else if (e.key === "ArrowRight") {
    e.preventDefault();
    if (enNav) {
      if (panel[0]) settingsIndex = idx(panel[0]);
    } else {
      const c = parseInt(cur.dataset.col, 10);
      const f = fila(cur.dataset.row);
      if (f[c + 1]) settingsIndex = idx(f[c + 1]);
    }
  } else if (e.key === "Enter") {
    e.preventDefault();
    cur.click();
    return true;
  }
  return false;
}

let crQrAbierto = null;

/* Conectar TorBox desde el celular (solo Android): TorBox da un código, se aprueba en torbox.app
   y la app recibe la clave sola (el trabajo de red y el guardado los hace Rust; la clave nunca
   pasa por aquí). */
let crLink = null;

function linkRender() {
  if (!document.getElementById("settings-options")) return;
  renderSettingsTab();
  const nb = document.querySelectorAll("#settings-options .settings-opt");
  settingsIndex = Math.max(0, Math.min(settingsIndex, nb.length - 1));
  updateFocus();
}

function linkCancelarRust() {
  try {
    const r = invoke("torbox_link_cancel");
    if (r && typeof r.catch === "function") r.catch(function () { });
  } catch (_) { }
}

function linkCerrar(cancelar) {
  const l = crLink;
  crLink = null;
  if (l && l.timer) clearInterval(l.timer);
  if (cancelar) {
    linkCancelarRust();
  }
}

function linkTiempo(seg) {
  const m = Math.floor(seg / 60);
  const s = seg % 60;
  return m + ":" + (s < 10 ? "0" : "") + s;
}

async function linkIniciar() {
  if (crLink || typeof invoke !== "function") return;
  const mio = { estado: "pidiendo" };
  crLink = mio;
  linkRender();
  try {
    const d = await invoke("torbox_link_start");
    if (crLink !== mio) {
      linkCancelarRust();
      return;
    }
    mio.estado = "espera";
    mio.code = String(d.code || "");
    mio.url = String(d.verification_url || "");
    mio.amable = String(d.friendly_url || "");
    mio.vence = Date.now() + (Number(d.expira_seg) || 600) * 1000;
    mio.ultimo = 0;
    mio.sondeando = false;
    mio.timer = setInterval(linkTick, 1000);
  } catch (err) {
    if (crLink === mio) crLink = null;
    showInfoToast("No se pudo pedir el código a TorBox: " + err);
  }
  linkRender();
}

async function linkTick() {
  const l = crLink;
  if (!l || l.estado !== "espera") return;
  if (typeof activeTab !== "undefined" && activeTab !== "ajustes") {
    linkCerrar(true);
    return;
  }
  const resta = Math.max(0, Math.round((l.vence - Date.now()) / 1000));
  const el = document.getElementById("cr-link-tiempo");
  if (el) el.textContent = linkTiempo(resta);
  if (resta <= 0) {
    clearInterval(l.timer);
    l.estado = "vencido";
    linkCancelarRust();
    linkRender();
    return;
  }
  if (l.sondeando || Date.now() - l.ultimo < 5000) return;
  l.sondeando = true;
  l.ultimo = Date.now();
  let r;
  try { r = await invoke("torbox_link_poll"); } catch (_) { r = { state: "pending" }; }
  l.sondeando = false;
  if (crLink !== l) return;
  const est = r && r.state;
  if (est === "ok") {
    linkCerrar(false);
    showInfoToast("✓ TorBox conectado" + (r.last4 ? " (termina en " + r.last4 + ")" : ""));
    refreshClavesStatus();
    linkRender();
  } else if (est === "expired") {
    clearInterval(l.timer);
    l.estado = "vencido";
    linkRender();
  } else if (est === "invalid") {
    linkCerrar(false);
    showInfoToast("TorBox no aceptó la clave recibida. Pégala a mano en la opción de abajo.");
    linkRender();
  } else if (est === "error") {
    linkCerrar(false);
    showInfoToast("No se pudo conectar con TorBox (" + (r.detail || "error") + "). Pega la clave a mano.");
    linkRender();
  }
}

function linkElemento() {
  const b = document.createElement("button");
  b.className = "settings-opt";
  const l = crLink;
  const titulo = document.createElement("div");
  titulo.className = "so-title";
  const desc = document.createElement("div");
  desc.className = "so-desc";
  b.appendChild(titulo);
  b.appendChild(desc);
  let accion;
  if (!l) {
    titulo.textContent = "📲 Conectar con TorBox (recomendado)";
    desc.textContent = "Sin escribir la clave: la apruebas desde tu celular, con un QR o un código.";
    accion = linkIniciar;
  } else if (l.estado === "pidiendo") {
    titulo.textContent = "Conectar con TorBox";
    desc.textContent = "Pidiendo el código…";
    accion = function () { linkCerrar(true); linkRender(); };
  } else if (l.estado === "vencido") {
    titulo.textContent = "Código vencido";
    desc.textContent = "Pulsa OK para pedir uno nuevo.";
    accion = function () { linkCerrar(false); linkIniciar(); };
  } else {
    titulo.textContent = "Conectar con TorBox";
    const pasos = document.createElement("div");
    pasos.textContent = "1. En tu celular escanea el QR" + (l.amable ? " o entra a " + l.amable : "") + ".";
    const p2 = document.createElement("div");
    p2.textContent = "2. Escribe este código y aprueba:";
    const cod = document.createElement("div");
    cod.className = "settings-link-code";
    cod.textContent = l.code.replace(/(\d{3})(?=\d)/, "$1 ");
    const espera = document.createElement("div");
    espera.textContent = "⟳ Esperando tu aprobación… vence en ";
    const t = document.createElement("span");
    t.id = "cr-link-tiempo";
    t.textContent = linkTiempo(Math.max(0, Math.round((l.vence - Date.now()) / 1000)));
    espera.appendChild(t);
    const cancel = document.createElement("div");
    cancel.textContent = "Pulsa OK para cancelar.";
    desc.appendChild(pasos);
    desc.appendChild(p2);
    desc.appendChild(cod);
    if (l.url) {
      const img = document.createElement("img");
      img.className = "settings-qr";
      img.alt = "QR para conectar TorBox";
      img.src = "https://api.qrserver.com/v1/create-qr-code/?size=220x220&margin=8&data=" + encodeURIComponent(l.url);
      desc.appendChild(img);
    }
    desc.appendChild(espera);
    desc.appendChild(cancel);
    accion = function () { linkCerrar(true); linkRender(); };
  }
  b.addEventListener("click", function () {
    settingsIndex = Array.prototype.indexOf.call(document.querySelectorAll("#settings-options .settings-opt"), b);
    accion();
  });
  return b;
}

/* Abre una página web en el navegador del sistema (PC y teléfono). */
function abrirEnlace(url) {
  try {
    const op = window.__TAURI__ && window.__TAURI__.opener;
    if (op && typeof op.openUrl === "function") {
      const r = op.openUrl(url);
      if (r && typeof r.catch === "function") {
        r.catch(function () { showInfoToast("No se pudo abrir el navegador. Usa el QR o entra a " + url); });
      }
      return;
    }
  } catch (_) { }
  showInfoToast("No se pudo abrir el navegador. Usa el QR o entra a " + url);
}

/* Claves de API (TorBox y Gemini). La app ya no trae claves incluidas. */
const CLAVES_OPCIONES = [
  { id: "torbox", sitio: "TorBox", url: "https://torbox.app/settings", titulo: "Clave de TorBox", desc: "Es como la contraseña del servicio que descarga los episodios. La sacas en tu cuenta de TorBox. Sin ella, en PC se usa el modo sin TorBox." },
  { id: "gemini", sitio: "Gemini", url: "https://aistudio.google.com/apikey", titulo: "Clave de Gemini", desc: "Sirve para traducir subtítulos con IA. Google tiene un plan gratis." },
];
let crClavesEstado = null;

async function refreshClavesStatus() {
  try {
    if (typeof invoke !== "function") return;
    crClavesEstado = await invoke("get_api_keys_status");
    if (document.getElementById("settings-options")) renderSettingsTab();
  } catch (_) { }
}

function editarClave(op, btn) {
  const wrap = document.createElement("div");
  wrap.className = "settings-opt settings-key-edit";
  const t = document.createElement("div");
  t.className = "so-title";
  t.textContent = op.titulo;
  const inp = document.createElement("input");
  inp.type = "password";
  inp.className = "settings-key-input";
  inp.autocomplete = "off";
  inp.spellcheck = false;
  inp.placeholder = "Pega tu clave y pulsa Enter (vacío = borrar, Esc = cancelar)";
  wrap.appendChild(t);
  wrap.appendChild(inp);
  btn.replaceWith(wrap);
  let hecho = false;
  const cerrar = function () {
    if (hecho) return;
    hecho = true;
    renderSettingsTab();
    updateFocus();
  };
  inp.addEventListener("keydown", async function (e) {
    if (e.key === "Escape" || e.key === "GoBack") {
      e.preventDefault();
      e.stopPropagation();
      cerrar();
    } else if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      if (hecho) return;
      hecho = true;
      const args = {};
      args[op.id] = inp.value;
      try {
        crClavesEstado = await invoke("set_api_keys", args);
        showInfoToast(op.titulo + (inp.value.trim() ? " guardada" : " borrada"));
      } catch (err) {
        showInfoToast("No se pudo guardar: " + err);
      }
      renderSettingsTab();
      updateFocus();
    }
  });
  inp.addEventListener("blur", cerrar);
  inp.focus();
}

function setEscala(id) {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.writeKv === "function") window.AndroidExo.writeKv("escala", id);
    else if (!window.AndroidExo) localStorage.setItem("cr_escala", id);
  } catch (_) { }
  applyUiScale();
  renderSettingsTab();
  updateFocus();
  showInfoToast("Tamaño guardado: " + (ESCALA_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo);
}

function setPerfil(id) {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.writeKv === "function") window.AndroidExo.writeKv("perfil", id);
  } catch (_) { }
  applyLowEndClass();
  renderSettingsTab();
  updateFocus();
  showInfoToast("Perfil guardado: " + (PERFIL_OPCIONES.find(function (o) { return o.id === id; }) || {}).titulo);
}

// Aviso breve que no bloquea el control remoto (se cierra solo)
function showInfoToast(text) {
  try {
    let t = document.getElementById("cr-info-toast");
    if (!t) {
      t = document.createElement("div");
      t.id = "cr-info-toast";
      t.style.cssText =
        "position:fixed;left:50%;bottom:48px;transform:translateX(-50%);max-width:80%;" +
        "background:rgba(18,20,25,0.96);border:1px solid var(--accent);color:#fff;padding:14px 24px;" +
        "border-radius:10px;font:600 15px sans-serif;z-index:4000;box-shadow:0 8px 25px rgba(0,0,0,.8);" +
        "pointer-events:none;text-align:center;";
      document.body.appendChild(t);
    }
    t.textContent = text;
    t.style.display = "block";
    clearTimeout(window.__crInfoToastTimer);
    window.__crInfoToastTimer = setTimeout(function () { t.style.display = "none"; }, 6000);
  } catch (_) { }
}

async function iniciarReproduccion(anime, customEp, maxKnownEp, isFallback) {
  if (!anime) return;
  try {
    crLog("iniciarReproduccion custom=" + customEp + " max=" + maxKnownEp +
      " isSearching=" + isSearching + " activeEp=" + activeEpisodeNum +
      " from=" + String(new Error().stack || "").split("\n").slice(2, 5).map(function (s) { return s.trim(); }).join(" <- "));
  } catch (_) { }
  if (isSearching) {
    currentPlayAttemptId++;
    isSearching = false;
    hideLoadingEvent();
    // Se espera la respuesta: si llegara tarde, cancelaría también el episodio nuevo
    await invoke("cancel_episode_load").catch(() => { });
  }

  const attemptId = ++currentPlayAttemptId;
  isSearching = true;

  const aiToast = document.getElementById("ai-sub-toast");
  if (aiToast) aiToast.classList.add("hidden");
  document.body.classList.remove("osd-transparent-mode");

  const match = (anime.ep || "").match(/Episodio\s+(\d+)/);
  const matchedEpStr = match ? match.at(1) : null;
  const latestEp = maxKnownEp || (matchedEpStr ? parseInt(matchedEpStr, 10) : 12);
  const epToPlay = customEp || latestEp;
  const playBtn = document.getElementById("hero-play");
  const statusText = document.getElementById("now-playing-text");
  const textoOriginal = playBtn ? playBtn.textContent : "▶\uFE0E Ver Detalles y Episodios";

  if (playBtn && activeTab === "inicio") {
    playBtn.textContent = "⏳ Cargando Ep. " + epToPlay + "...";
  }
  if (statusText) {
    statusText.textContent = "⏳ Preparando: " + anime.title + " — " + episodeLabel(anime, epToPlay) + "...";
  }

  currentPlayingFullTitle = anime.title + " — " + episodeLabel(anime, epToPlay);
  saveNowPlaying(anime, epToPlay, latestEp);
  const epTitleEl = document.getElementById("osd-episode-title");
  if (epTitleEl) epTitleEl.textContent = currentPlayingFullTitle;

  try {
    localStorage.setItem("cr_last_detail_anime", JSON.stringify({
      anime: anime,
      previousTab: previousTabBeforeDetail,
      savedCardIndex: savedCardIndexBeforeDetail,
      lastEp: epToPlay,
      savedAt: Date.now()
    }));
  } catch (_) { }


  showLoadingEvent(anime, epToPlay);

  try {
    if (crAudioModo() === "latino") {
      const handledLatino = await openLatinoFlow(anime, epToPlay, latestEp, attemptId);
      if (handledLatino) return;
    }
    const res = await invoke("play_anime_episode", {
      title: anime.title,
      titleRomaji: anime.title_romaji,
      synonyms: anime.synonyms || [],
      episode: epToPlay,
      anilistId: anime.id || 0,
      year: anime.season_year || null, // <-- AQUÍ VA LA SEGUNDA LÍNEA
      mediaFormat: movieModeFormat(anime),
    });

    if (attemptId !== currentPlayAttemptId) return;


    // Si Rust detectó puntaje < 75% o sin caché directo, abre el selector automáticamente
    if (res && res.status === "select_source") {
      openSourceSelectorModal(anime, epToPlay, latestEp, res.candidates || [], res.reason);
      return;
    }

    activeAnime = anime;

    try {
      const savedRaw = sessionStorage.getItem("cr_last_detail_anime");
      const savedObj = savedRaw ? JSON.parse(savedRaw) : { anime: anime, previousTab: previousTabBeforeDetail, savedCardIndex: savedCardIndexBeforeDetail };
      savedObj.anime = anime;
      savedObj.lastEp = epToPlay;
      sessionStorage.setItem("cr_last_detail_anime", JSON.stringify(savedObj));
    } catch (_) { }
    activeEpisodeNum = epToPlay;
    totalSeasonEpisodes = latestEp;
    episodeIndex = epToPlay - 1;

    if (activeTab !== "detail") {
      renderEpisodeBar(anime, totalSeasonEpisodes, activeEpisodeNum);
      currentArea = "episodes";
    } else {
      detailSection = "grid";
      const epCards = Array.from(document.querySelectorAll("#detail-episodes-grid .detail-ep-card"));
      const foundIdx = epCards.findIndex((c) => parseInt(c.dataset.ep, 10) === epToPlay);
      if (foundIdx >= 0) detailGridIndex = foundIdx;
    }

    openPlayerOverlay(anime.title, epToPlay, anime);
  } catch (err) {
    if (attemptId !== currentPlayAttemptId) return;

    if (aiToast) aiToast.classList.add("hidden");
    hideLoadingEvent();
    document.body.classList.remove("osd-transparent-mode");

    // El último episodio de un anime en emisión puede no tener fuentes todavía (AniList va por
    // el horario de Japón): se prueba automáticamente con el anterior, una sola vez.
    const errText = String(err || "").toLowerCase();
    const isAiringAnime =
      !!matchedEpStr || (anime.aired_episodes > 0 && anime.total_episodes > anime.aired_episodes);
    if (
      !isFallback &&
      isAiringAnime &&
      epToPlay === latestEp &&
      epToPlay > 1 &&
      !errText.includes("cancelada")
    ) {
      isSearching = false;
      showInfoToast("El episodio " + epToPlay + " aún no está disponible. Probando con el " + (epToPlay - 1) + "…");
      await iniciarReproduccion(anime, epToPlay - 1, epToPlay - 1, true);
      return;
    }

    const msg = String(err || "");
    if (!msg.toLowerCase().includes("cancelada")) {
      showTvAlert("Error al reproducir", msg);
    }
  } finally {
    if (attemptId === currentPlayAttemptId) {
      hideLoadingEvent();
      if (playBtn && activeTab === "inicio") playBtn.textContent = textoOriginal;
      isSearching = false;
    }
  }
}

/* =====================================================================
   EVENTOS DE TECLADO, RATÓN Y CONTROL REMOTO (D-PAD / GOOGLE TV)
   ===================================================================== */
window.addEventListener("mousemove", wakeOsd);
window.addEventListener("keydown", async function (e) {
  if (bienvenidaTecla(e)) return;
  if (Date.now() < (window.__crLogKeysUntil || 0)) {
    crLog("key=" + e.key + " tab=" + activeTab + " detail=" + detailSection + " isSearching=" + isSearching +
      " guard=" + (Date.now() < (window.__crInputGuardUntil || 0)));
  }
  if (!isSearching && Date.now() < (window.__crInputGuardUntil || 0)) {
    e.preventDefault();
    e.stopPropagation();
    return;
  }
  if (activeTvSelectEl) {
    const items = document.querySelectorAll("#cr-tv-dropdown-list .cr-tv-dropdown-item");
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (tvSelectOptionIndex < items.length - 1) tvSelectOptionIndex++;
      updateTvDropdownFocus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (tvSelectOptionIndex > 0) tvSelectOptionIndex--;
      updateTvDropdownFocus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      items[tvSelectOptionIndex]?.click();
    } else if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      closeTvSelectDropdown();
    }
    return;
  }
  if (activeSubModalContext) {
    const items = document.querySelectorAll("#sub-modal-list .source-item-card");
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (subModalIndex < items.length - 1) subModalIndex++;
      updateSubModalFocus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (subModalIndex > 0) subModalIndex--;
      updateSubModalFocus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (items.length > 0) items[subModalIndex]?.click();
      else closeSubtitleModal();
    } else if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      closeSubtitleModal();
    }
    return;
  }
  if (activeSourceModalContext) {
    const items = document.querySelectorAll("#source-modal-list .source-item-card");
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (sourceModalIndex < items.length - 1) sourceModalIndex++;
      updateSourceModalFocus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (sourceModalIndex > 0) sourceModalIndex--;
      updateSourceModalFocus();
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (items.length > 0) items[sourceModalIndex]?.click();
      else closeSourceSelectorModal();
    } else if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      closeSourceSelectorModal();
    }
    return;
  }


  const alertModal = document.getElementById("tv-alert-modal");
  if (alertModal && !alertModal.classList.contains("hidden")) {
    if (e.key === "Enter" || e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      hideTvAlert();
    }
    return;
  }

  if (isSearching) {
    if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      document.getElementById("load-cancel-btn")?.click();
    }
    return;
  }

  if (document.activeElement && document.activeElement.tagName === "INPUT") {
    return;
  }

  if (isPlayerOpen && !window.AndroidExo) {
    wakeOsd();
    const menu = document.getElementById("osd-settings-menu");
    if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      const epPanel = document.getElementById("osd-episodes-panel");
      if (epPanel && !epPanel.classList.contains("hidden")) {
        epPanel.classList.add("hidden");
      } else if (menu && !menu.classList.contains("hidden")) {
        menu.classList.add("hidden");
      } else if (e.key === "Escape") {
        // Escape solo sale de pantalla completa: ya no cierra el episodio por error
        if (!pcWindowed) await togglePcWindowMode();
      } else if (pcWindowed) {
        await togglePcWindowMode();
      } else {
        await closePlayerOverlay();
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      await applyPcVolume(pcVolume + 5, true);
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      await applyPcVolume(pcVolume - 5, true);
    } else if (e.key === "m" || e.key === "M") {
      e.preventDefault();
      await togglePcMute();
    } else if (e.key === "f" || e.key === "F") {
      e.preventDefault();
      await togglePcWindowMode();
    } else if (e.key === "e" || e.key === "E") {
      e.preventDefault();
      toggleOsdEpisodes();
    } else if (e.key === "n" || e.key === "N") {
      e.preventDefault();
      if (activeAnime) iniciarReproduccion(activeAnime, activeEpisodeNum + 1, totalSeasonEpisodes);
    } else if (e.key === "p" || e.key === "P") {
      e.preventDefault();
      playPrevEpisode();
    } else if (e.key === " " || e.key === "Enter" || e.key === "MediaPlayPause") {
      e.preventDefault();
      await invoke("mpv_toggle_pause");
      await syncMpvState(true);
    } else if (e.key === "ArrowRight" || e.key === "MediaFastForward") {
      e.preventDefault();
      await invoke("mpv_seek_relative", { offset: 10 });
      await syncMpvState(true);
    } else if (e.key === "ArrowLeft" || e.key === "MediaRewind") {
      e.preventDefault();
      await invoke("mpv_seek_relative", { offset: -10 });
      await syncMpvState(true);
    }
    return;
  }

  if (activeTab === "detail") {
    if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
      e.preventDefault();
      detailBack();
      return;
    }

    const ranges = document.querySelectorAll("#detail-range-pills .range-pill");
    const epCards = document.querySelectorAll("#detail-episodes-grid .detail-ep-card");
    const gridCols = getColumnsCountInContainer("#detail-episodes-grid", ".detail-ep-card");

    if (detailSection === "back") {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        detailExitFocus = false;
        detailSection = "actions";
        detailActionIndex = 0;
      } else if (e.key === "ArrowRight" && detailExitVisible()) {
        e.preventDefault();
        detailExitFocus = true;
      } else if (e.key === "ArrowLeft" && detailExitFocus) {
        e.preventDefault();
        detailExitFocus = false;
      } else if (e.key === "Enter") {
        e.preventDefault();
        if (detailExitFocus && detailExitVisible()) detailExit();
        else detailBack();
        return;
      }
    } else if (detailSection === "actions") {
      if (e.key === "ArrowUp") {
        e.preventDefault();
        detailSection = "back";
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        const maxActionIdx = detailActionBtns().length - 1;
        if (detailActionIndex < maxActionIdx) detailActionIndex++;
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        if (detailActionIndex > 0) detailActionIndex--;
        else detailSection = "back";
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        if (ranges.length > 0) {
          detailSection = "ranges";
        } else if (epCards.length > 0) {
          detailSection = "grid";
          detailGridIndex = 0;
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        detailActionBtns()[detailActionIndex]?.click();
        return;
      }

    } else if (detailSection === "ranges") {
      if (e.key === "ArrowUp") {
        e.preventDefault();
        detailSection = "actions";
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        if (detailRangeIndex < ranges.length - 1) detailRangeIndex++;
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        if (detailRangeIndex > 0) detailRangeIndex--;
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        if (epCards.length > 0) {
          detailSection = "grid";
          detailGridIndex = 0;
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        ranges.item(detailRangeIndex)?.click();
        return;
      }
    } else if (detailSection === "grid") {
      if (e.key === "ArrowRight") {
        e.preventDefault();
        if (detailGridIndex < epCards.length - 1) detailGridIndex++;
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        if (detailGridIndex > 0) detailGridIndex--;
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        if (detailGridIndex + gridCols < epCards.length) {
          detailGridIndex += gridCols;
        } else if (Math.floor(detailGridIndex / gridCols) < Math.floor((epCards.length - 1) / gridCols)) {
          detailGridIndex = epCards.length - 1;
        } else if (document.querySelectorAll("#detail-extra .rel-row").length > 0) {
          detailSection = "extra";
          detailExtraRow = 0;
          detailExtraIndex = 0;
        }
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        if (detailGridIndex - gridCols >= 0) {
          detailGridIndex -= gridCols;
        } else if (ranges.length > 0) {
          detailSection = "ranges";
        } else {
          detailSection = "actions";
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        epCards.item(detailGridIndex)?.click();
        return;
      }
    } else if (detailSection === "extra") {
      const extraRows = document.querySelectorAll("#detail-extra .rel-row");
      const rowCards = extraRows[detailExtraRow] ? extraRows[detailExtraRow].children : [];
      if (e.key === "ArrowRight") {
        e.preventDefault();
        if (detailExtraIndex < rowCards.length - 1) detailExtraIndex++;
      } else if (e.key === "ArrowLeft") {
        e.preventDefault();
        if (detailExtraIndex > 0) detailExtraIndex--;
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        if (detailExtraRow < extraRows.length - 1) {
          detailExtraRow++;
          detailExtraIndex = Math.min(detailExtraIndex, extraRows[detailExtraRow].children.length - 1);
        }
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        if (detailExtraRow > 0) {
          detailExtraRow--;
          detailExtraIndex = Math.min(detailExtraIndex, extraRows[detailExtraRow].children.length - 1);
        } else if (epCards.length > 0) {
          detailSection = "grid";
          detailGridIndex = Math.min(detailGridIndex, epCards.length - 1);
        } else if (ranges.length > 0) {
          detailSection = "ranges";
        } else {
          detailSection = "actions";
        }
      } else if (e.key === "Enter") {
        e.preventDefault();
        rowCards[detailExtraIndex]?.click();
        return;
      }
    }

    updateFocus();
    return;
  }

  if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
    e.preventDefault();
    if (currentArea === "episodes") {
      currentArea = "cards";
    } else if (activeTab !== "inicio") {
      switchTab("inicio");
      return;
    } else if (currentArea !== "sidebar") {
      currentArea = "sidebar";
    }
    updateFocus();
    return;
  }

  const navBtns = document.querySelectorAll(".nav-btn");

  if (currentArea === "cards") {
    const colsPerRow = activeTab === "inicio"
      ? 1
      : getColumnsCountInContainer("#view-" + activeTab + " .catalog-grid", ".anime-card");
    const isFirstCol = activeTab === "inicio" ? cardIndex === 0 : cardIndex % colsPerRow === 0;

    if (e.key === "ArrowRight") {
      e.preventDefault();
      if (cardIndex < ANIMES.length - 1) cardIndex++;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (isFirstCol) {
        currentArea = "sidebar";
      } else if (cardIndex > 0) {
        cardIndex--;
      }
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (activeTab === "inicio") {
        if (isEpisodeBarVisible()) currentArea = "episodes";
      } else if (cardIndex + colsPerRow < ANIMES.length) {
        cardIndex += colsPerRow;
      } else if (activeTab === "catalogo" && ANIMES.length === CATALOG_PAGE_SIZE && catalogPage < CATALOG_MAX_PAGES) {
        applyCatalogFilters(catalogPage + 1);
        return;
      } else if (isEpisodeBarVisible()) {
        currentArea = "episodes";
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (activeTab === "inicio") {
        if (continueVisible()) { continueIndex = 0; currentArea = "continue"; }
        else currentArea = "play";
      } else if (cardIndex - colsPerRow >= 0) {
        cardIndex -= colsPerRow;
      } else if (activeTab === "catalogo") {
        currentArea = "filters";
        const nSelUp = document.querySelectorAll("#view-catalogo .cr-select").length;
        filterIndex = nSelUp + Math.max(0, catalogPage - 1);
      } else if (activeTab === "historial") {
        currentArea = "filters";
        filterIndex = historyFilterIdx();
      } else if (activeTab === "buscar") {
        currentArea = "search_bar";
        searchBarIndex = 0;
      }
    } else if (e.key === "Enter" && ANIMES.at(cardIndex)) {
      e.preventDefault();
      openAnimeDetail(ANIMES.at(cardIndex));
      return;
    }
  } else if (currentArea === "filters") {
    const filterItems = getFilterItems();
    // En Catálogo hay 2 filas: los selectores y, debajo, las cápsulas de páginas (1-25, 26-50…)
    const nSel = activeTab === "catalogo" ? document.querySelectorAll("#view-catalogo .cr-select").length : 0;
    const inPills = activeTab === "catalogo" && filterIndex >= nSel;
    const rowStart = inPills ? nSel : 0;
    const rowEnd = activeTab === "catalogo" && !inPills ? nSel - 1 : filterItems.length - 1;
    if (e.key === "ArrowRight") {
      e.preventDefault();
      if (filterIndex < rowEnd) filterIndex++;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (filterIndex > rowStart) filterIndex--;
      else currentArea = "sidebar";
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (activeTab === "catalogo" && !inPills && filterItems.length > nSel) {
        filterIndex = Math.min(filterItems.length - 1, nSel + Math.max(0, catalogPage - 1));
      } else if (ANIMES.length > 0) {
        currentArea = "cards";
      }
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (inPills) filterIndex = 0;
    } else if (e.key === "Enter" && filterItems.at(filterIndex)) {
      e.preventDefault();
      const targetEl = filterItems.at(filterIndex);
      if (targetEl.tagName === "SELECT") {
        openTvSelectDropdown(targetEl);
      } else {
        targetEl.click();
      }
      return;
    }
  } else if (currentArea === "search_bar") {
    if (e.key === "ArrowRight") {
      e.preventDefault();
      if (searchBarIndex === 0) searchBarIndex = 1;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (searchBarIndex === 1) searchBarIndex = 0;
      else currentArea = "sidebar";
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (ANIMES.length > 0) currentArea = "cards";
    } else if (e.key === "Enter") {
      e.preventDefault();
      if (searchBarIndex === 0) {
        document.getElementById("anime-search-input")?.focus();
      } else {
        document.getElementById("anime-search-btn")?.click();
      }
      return;
    }
  } else if (currentArea === "continue") {
    if (e.key === "ArrowRight") {
      e.preventDefault();
      if (continueIndex < continueList.length - 1) continueIndex++;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (continueIndex > 0) continueIndex--;
      else currentArea = "sidebar";
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      currentArea = "play";
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      currentArea = "cards";
    } else if (e.key === "Enter" && continueList[continueIndex]) {
      e.preventDefault();
      openAnimeDetail(continueList[continueIndex]);
      return;
    }
  } else if (currentArea === "play") {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      heroActionIndex = 0;
      if (continueVisible()) { continueIndex = 0; currentArea = "continue"; }
      else currentArea = "cards";
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      if (document.getElementById("hero-save")) heroActionIndex = 1;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (heroActionIndex > 0) heroActionIndex = 0;
      else currentArea = "sidebar";
    } else if (e.key === "Enter" && ANIMES.at(cardIndex)) {
      e.preventDefault();
      if (heroActionIndex === 1) {
        savedToggle(ANIMES.at(cardIndex));
        refreshSaveButtons();
      } else {
        openAnimeDetail(ANIMES.at(cardIndex));
      }
      return;
    }
  } else if (currentArea === "episodes") {
    const pills = document.querySelectorAll("#episode-list .ep-pill");
    if (e.key === "ArrowRight") {
      e.preventDefault();
      if (episodeIndex < pills.length - 1) episodeIndex++;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      if (episodeIndex > 0) episodeIndex--;
      else currentArea = "sidebar";
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      currentArea = "cards";
    } else if (e.key === "Enter" && pills.item(episodeIndex)) {
      e.preventDefault();
      pills.item(episodeIndex).click();
      return;
    }
  } else if (currentArea === "settings_view") {
    const opts = document.querySelectorAll("#settings-options .settings-opt");
    if (document.querySelector("#settings-options .set-wrap")) {
      if (settingsKeyPC(e, opts)) return;
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      if (settingsIndex < opts.length - 1) settingsIndex++;
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (settingsIndex > 0) settingsIndex--;
    } else if (e.key === "ArrowLeft") {
      e.preventDefault();
      currentArea = "sidebar";
    } else if (e.key === "Enter" && opts.item(settingsIndex)) {
      e.preventDefault();
      opts.item(settingsIndex).click();
      return;
    }
  } else if (currentArea === "sidebar") {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (sideIndex < navBtns.length - 1) sideIndex++;
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (sideIndex > 0) sideIndex--;
    } else if (e.key === "ArrowRight") {
      e.preventDefault();
      if (activeTab === "ajustes") {
        currentArea = "settings_view";
      } else if (activeTab === "buscar" && ANIMES.length === 0) {
        currentArea = "search_bar";
        searchBarIndex = 0;
      } else if (ANIMES.length > 0) {
        currentArea = "cards";
      } else if (activeTab === "catalogo" || activeTab === "historial") {
        currentArea = "filters";
      }
    } else if (e.key === "Enter" && navBtns.item(sideIndex)) {
      e.preventDefault();
      navBtns.item(sideIndex).click();
      return;
    }
  }
  updateFocus();
});
/* =====================================================================
   BIENVENIDA (primera vez): 3 pantallas cortas, siempre se pueden omitir
===================================================================== */
const BIENVENIDA_KEY = "cr_bienvenida";
let bienvenidaPaso = 0;

function bienvenidaVista() {
  try {
    if (window.AndroidExo && typeof window.AndroidExo.readKv === "function") {
      if (String(window.AndroidExo.readKv("bienvenida") || "").trim()) return true;
    }
  } catch (_) { }
  try { return localStorage.getItem(BIENVENIDA_KEY) === "1"; } catch (_) { return false; }
}

function bienvenidaMarcarVista() {
  try { localStorage.setItem(BIENVENIDA_KEY, "1"); } catch (_) { }
  try {
    if (window.AndroidExo && typeof window.AndroidExo.writeKv === "function") window.AndroidExo.writeKv("bienvenida", "1");
  } catch (_) { }
}

function bienvenidaAbierta() {
  const el = document.getElementById("bienvenida");
  return !!el && !el.classList.contains("hidden");
}

function bienvenidaPasos() {
  const movil = !!window.AndroidExo;
  const paso2 = movil
    ? {
      titulo: "Para ver aquí necesitas TorBox",
      texto: "Es el servicio que prepara el video para que arranque al tiro. Te llevamos a ponerlo en un momento.",
      cartas: []
    }
    : {
      titulo: "¿Cómo quieres recibir el video?",
      texto: "",
      cartas: [
        { t: "Con TorBox", d: "Arranca en segundos y no gasta tu internet. Necesita una cuenta." },
        { t: "Sin cuenta (beta)", d: "Baja directo por torrent. Puede tardar si pocos lo comparten." }
      ]
    };
  return [
    {
      titulo: "Tu anime, listo para dar play",
      texto: "Busca un título, elige el episodio y listo. Nosotros buscamos la mejor versión y, si no hay subtítulos en español, intentamos traducirlos con IA.",
      cartas: []
    },
    paso2,
    {
      titulo: "Último paso: tus claves",
      texto: "TorBox para el video. Gemini para traducir subtítulos cuando no los hay en español. Se guardan solo en este equipo, nadie más las ve." +
        (movil ? " Si estás en la TV, en Ajustes hay un QR para abrir la página desde tu celular." : ""),
      cartas: [],
      final: true
    }
  ];
}

function bienvenidaCerrar(irAClaves) {
  bienvenidaMarcarVista();
  document.getElementById("bienvenida")?.classList.add("hidden");
  if (irAClaves) {
    try {
      switchTab("ajustes");
      setTimeout(function () {
        try {
          if (!window.AndroidExo || AJUSTES_NUEVO_ANDROID) { crSetSeccion = "descargas"; renderSettingsTab(); }
          const opts = Array.from(document.querySelectorAll("#settings-options .settings-opt"));
          let i = opts.findIndex(function (o) { return (o.textContent || "").indexOf("Conectar con TorBox") >= 0; });
          if (i < 0) i = opts.findIndex(function (o) { return o.dataset && o.dataset.clave === "torbox"; });
          if (i < 0) i = opts.findIndex(function (o) { return (o.textContent || "").indexOf(CLAVES_OPCIONES[0].titulo + " ·") >= 0; });
          if (i >= 0) settingsIndex = i;
          updateFocus();
        } catch (_) { }
      }, 50);
      return;
    } catch (_) { }
  }
  updateFocus();
}

function bienvenidaRender() {
  let el = document.getElementById("bienvenida");
  if (!el) {
    el = document.createElement("div");
    el.id = "bienvenida";
    el.className = "bienvenida hidden";
    document.body.appendChild(el);
  }
  const pasos = bienvenidaPasos();
  bienvenidaPaso = Math.max(0, Math.min(bienvenidaPaso, pasos.length - 1));
  const p = pasos[bienvenidaPaso];
  const puntos = pasos.map(function (_, i) { return '<span class="bv-dot' + (i === bienvenidaPaso ? " on" : "") + '"></span>'; }).join("");
  const cartas = p.cartas.length
    ? '<div class="bv-cards">' + p.cartas.map(function (c) { return '<div class="bv-card"><div class="bv-card-t">' + c.t + '</div><div class="bv-card-d">' + c.d + "</div></div>"; }).join("") + "</div>"
    : "";
  const botones = p.final
    ? '<button class="play-btn bv-btn" data-bv="claves">Poner mis claves</button><button class="bv-skip bv-btn" data-bv="despues">Lo hago después</button>'
    : '<button class="play-btn bv-btn" data-bv="sig">Siguiente</button><button class="bv-skip bv-btn" data-bv="omitir">Omitir</button>';
  el.innerHTML = '<div class="bv-box"><div class="bv-logo"><span class="logo-a">NX</span><span class="logo-b">TV</span></div>' +
    '<h2 class="bv-title">' + p.titulo + "</h2>" +
    (p.texto ? '<p class="bv-text">' + p.texto + "</p>" : "") + cartas +
    '<div class="bv-actions">' + botones + '</div><div class="bv-dots">' + puntos + "</div></div>";
  el.querySelectorAll(".bv-btn").forEach(function (b) {
    b.addEventListener("click", function () {
      const a = b.dataset.bv;
      if (a === "sig") { bienvenidaPaso++; bienvenidaRender(); }
      else if (a === "claves") bienvenidaCerrar(true);
      else bienvenidaCerrar(false);
    });
  });
  el.classList.remove("hidden");
  setTimeout(function () { el.querySelector(".play-btn")?.focus(); }, 30);
}

function bienvenidaAbrir() {
  bienvenidaPaso = 0;
  bienvenidaRender();
}

/* Teclado / control remoto mientras la bienvenida está abierta. Devuelve true si consumió la tecla. */
function bienvenidaTecla(e) {
  if (!bienvenidaAbierta()) return false;
  const btns = Array.from(document.querySelectorAll("#bienvenida .bv-btn"));
  const i = btns.indexOf(document.activeElement);
  if (e.key === "Escape" || e.key === "Backspace" || e.key === "GoBack") {
    e.preventDefault();
    bienvenidaCerrar(false);
  } else if (e.key === "ArrowDown" || e.key === "ArrowRight") {
    e.preventDefault();
    btns[(i + 1 + btns.length) % btns.length]?.focus();
  } else if (e.key === "ArrowUp" || e.key === "ArrowLeft") {
    e.preventDefault();
    btns[(i - 1 + btns.length) % btns.length]?.focus();
  } else if (e.key === "Enter") {
    e.preventDefault();
    (i >= 0 ? btns[i] : btns[0])?.click();
  } else {
    e.preventDefault();
  }
  return true;
}

/* =====================================================================
INICIALIZACIÓN DEL DOM Y LISTENERS DE TAURI
===================================================================== */
window.addEventListener("DOMContentLoaded", async function () {
  applyAccent();
  applyRedProfile();
  applyFuente();
  refreshClavesStatus();
  {
    const nav = document.querySelector(".sidebar nav");
    if (nav && !nav.querySelector('[data-tab="ajustes"]')) {
      const b = document.createElement("button");
      b.className = "nav-btn";
      b.dataset.tab = "ajustes";
      b.innerHTML =
        '<span class="nav-icon"><svg class="nav-svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" ' +
        'stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">' +
        '<path d="M21 4h-7M10 4H3M21 12h-9M8 12H3M21 20h-5M12 20H3M14 2v4M8 10v4M16 18v4" />' +
        '</svg></span><span class="nav-label">Ajustes</span>';
      nav.appendChild(b);
    }
  }
  if (window.AndroidExo) applyLowEndClass();
  applyUiScale();
  if (!bienvenidaVista()) bienvenidaAbrir();
  document.getElementById("tv-alert-ok-btn")?.addEventListener("click", hideTvAlert);
  const heroSave = document.getElementById("hero-save");
  if (heroSave) {
    heroSave.addEventListener("click", function () {
      if (ANIMES.at(cardIndex)) { savedToggle(ANIMES.at(cardIndex)); refreshSaveButtons(); }
    });
  }
  const detailSave = document.getElementById("detail-save-btn");
  if (detailSave) {
    detailSave.addEventListener("click", function () {
      if (currentDetailAnime) { savedToggle(currentDetailAnime); refreshSaveButtons(); }
    });
  }
  const heroPlay = document.getElementById("hero-play");
  if (heroPlay) {
    heroPlay.addEventListener("click", function () {
      if (ANIMES.at(cardIndex)) openAnimeDetail(ANIMES.at(cardIndex));
    });
  }
  const backBtn = document.getElementById("osd-back-btn");
  if (backBtn) backBtn.addEventListener("click", closePlayerOverlay);
  const playBtn = document.getElementById("osd-play-btn");
  if (playBtn) {
    playBtn.addEventListener("click", async function () {
      if (window.AndroidExo) window.AndroidExo.pauseToggle();
      else await invoke("mpv_toggle_pause");
      await syncMpvState(true);
    });
  }
  const nextBtn = document.getElementById("osd-next-btn");
  if (nextBtn) {
    nextBtn.addEventListener("click", function () {
      if (activeAnime) {
        iniciarReproduccion(activeAnime, activeEpisodeNum + 1, totalSeasonEpisodes);
      }
    });
  }
  const gearBtn = document.getElementById("osd-gear-btn");
  if (gearBtn) {
    gearBtn.addEventListener("click", function () {
      const menu = document.getElementById("osd-settings-menu");
      menu.classList.toggle("hidden");
      document.getElementById("osd-episodes-panel")?.classList.add("hidden");
      document.getElementById("settings-main-view").classList.remove("hidden");
      document.getElementById("settings-tracks-view").classList.add("hidden");
    });
  }
  document.getElementById("osd-rew-btn")?.addEventListener("click", async function () {
    await invoke("mpv_seek_relative", { offset: -10 });
    await syncMpvState(true);
  });
  document.getElementById("osd-ffwd-btn")?.addEventListener("click", async function () {
    await invoke("mpv_seek_relative", { offset: 10 });
    await syncMpvState(true);
  });
  document.getElementById("osd-prev-btn")?.addEventListener("click", playPrevEpisode);
  document.getElementById("osd-mute-btn")?.addEventListener("click", togglePcMute);
  document.getElementById("osd-volume-slider")?.addEventListener("input", function (e) {
    applyPcVolume(parseInt(e.target.value, 10), true);
  });
  refreshVolumeUi();
  document.getElementById("osd-eps-btn")?.addEventListener("click", function () { toggleOsdEpisodes(); });
  document.getElementById("osd-ep-close")?.addEventListener("click", function () { toggleOsdEpisodes(true); });
  document.getElementById("osd-fs-btn")?.addEventListener("click", togglePcWindowMode);
  document.getElementById("osd-min-btn")?.addEventListener("click", async function () {
    try { await invoke("pc_player_window", { mode: "minimize" }); } catch (_) { }
  });
  document.getElementById("osd-drag-zone")?.addEventListener("mousedown", function (e) {
    if (pcWindowed && e.button === 0) invoke("pc_player_window", { mode: "drag" }).catch(function () { });
  });
  document.getElementById("osd-drag-zone")?.addEventListener("dblclick", togglePcWindowMode);
  // Doble clic sobre el video: alterna pantalla completa / ventana
  document.getElementById("player-osd")?.addEventListener("dblclick", function (e) {
    if (window.AndroidExo || !isPlayerOpen) return;
    if (e.target.closest && e.target.closest("button, input, .osd-settings-menu, .osd-episodes-panel, .osd-bottom, .osd-top")) return;
    togglePcWindowMode();
  });
  document.getElementById("menu-change-source")?.addEventListener("click", function () {
    document.getElementById("osd-settings-menu")?.classList.add("hidden");
    if (typeof window.openSourcesForCurrentEpisode === "function") window.openSourcesForCurrentEpisode();
  });
  document.getElementById("menu-change-subs")?.addEventListener("click", function () {
    document.getElementById("osd-settings-menu")?.classList.add("hidden");
    const ms = lastKnownTimePos > 0 ? Math.round(lastKnownTimePos * 1000) : 0;
    if (typeof window.openSubtitlePickerForCurrentEpisode === "function") window.openSubtitlePickerForCurrentEpisode(ms);
  });
  document.getElementById("menu-speed")?.addEventListener("click", async function () {
    pcSpeedIdx = (pcSpeedIdx + 1) % PC_SPEEDS.length;
    const sp = PC_SPEEDS[pcSpeedIdx];
    try { await invoke("mpv_set_speed", { speed: sp }); } catch (_) { }
    const lbl = document.getElementById("current-speed-label");
    if (lbl) lbl.textContent = sp + "x ›";
  });
  document.getElementById("menu-open-audio")?.addEventListener("click", () => openTracksSubmenu("audio"));
  document.getElementById("menu-open-subs")?.addEventListener("click", () => openTracksSubmenu("sub"));
  document.getElementById("menu-back-btn")?.addEventListener("click", function () {
    document.getElementById("settings-tracks-view").classList.add("hidden");
    document.getElementById("settings-main-view").classList.remove("hidden");
  });
  const progressBar = document.getElementById("osd-progress-bar");
  if (progressBar) {
    // Globito con el tiempo al que apunta el mouse
    const preview = document.getElementById("osd-seek-preview");
    progressBar.addEventListener("mousemove", function (e) {
      if (!currentDuration || !preview) return;
      const rect = e.currentTarget.getBoundingClientRect();
      const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
      preview.textContent = formatTime(ratio * currentDuration);
      preview.style.left = (ratio * 100) + "%";
      preview.classList.add("show");
    });
    progressBar.addEventListener("mouseleave", function () {
      if (preview) preview.classList.remove("show");
    });
    progressBar.addEventListener("click", async function (e) {
      if (!currentDuration) return;
      const rect = e.currentTarget.getBoundingClientRect();
      const ratio = Math.min(1, Math.max(0, (e.clientX - rect.left) / rect.width));
      if (window.AndroidExo) window.AndroidExo.seekTo(ratio * currentDuration);
      else await invoke("mpv_seek", { seconds: ratio * currentDuration });
      await syncMpvState(true);
    });
  }

  // Restaurar ficha del anime de inmediato si volvemos del reproductor en TV
  let restoredDetailOnBoot = false;
  try {
    const savedRaw = localStorage.getItem("cr_last_detail_anime");
    if (savedRaw) {
      const savedObj = JSON.parse(savedRaw);
      const isFresh = savedObj && savedObj.savedAt && (Date.now() - savedObj.savedAt < 2 * 60 * 60 * 1000);
      if (isFresh && savedObj.anime) {
        previousTabBeforeDetail = savedObj.previousTab || "inicio";
        savedCardIndexBeforeDetail = savedObj.savedCardIndex || 0;
        openAnimeDetail(savedObj.anime);
        restoredDetailOnBoot = true;
        if (savedObj.lastEp > 1) {
          detailSection = "grid";
          const epCards = Array.from(document.querySelectorAll("#detail-episodes-grid .detail-ep-card"));
          const foundIdx = epCards.findIndex((c) => parseInt(c.dataset.ep, 10) === savedObj.lastEp);
          if (foundIdx >= 0) detailGridIndex = foundIdx;
          updateFocus();
        }
      } else {
        localStorage.removeItem("cr_last_detail_anime");
      }
    }
  } catch (_) { }

  document.getElementById("hero-title").textContent = "Cargando cartelera...";
  TODAY_ANIMES = [];
  try {
    const [todayRes, allRes] = await Promise.all([
      invoke("get_today_anime").catch(() => []),
      invoke("get_airing_anime"),
    ]);
    AIRING_CATALOG = allRes || [];
    TODAY_ANIMES = todayRes && todayRes.length > 0 ? todayRes : AIRING_CATALOG.slice(0, 15);
    ANIMES = TODAY_ANIMES.slice();
    renderCards();
    if (!restoredDetailOnBoot) {
      updateFocus();
    }
  } catch (err) {
    document.getElementById("hero-title").textContent = "Error cargando datos";
    document.getElementById("hero-desc").textContent = String(err);
  }

  document.querySelectorAll(".nav-btn").forEach(function (btn, idx) {
    btn.addEventListener("click", function () {
      sideIndex = idx;
      switchTab(btn.dataset.tab);
    });
  });
  document.getElementById("filter-genre")?.addEventListener("change", () => applyCatalogFilters(1));
  document.getElementById("filter-sort")?.addEventListener("change", () => applyCatalogFilters(1));
  document.getElementById("filter-year")?.addEventListener("change", () => applyCatalogFilters(1));
  document.getElementById("filter-format")?.addEventListener("change", () => applyCatalogFilters(1));


  const runSearch = async function () {
    const input = document.getElementById("anime-search-input");
    const grid = document.getElementById("search-grid");
    const q = input ? input.value.trim() : "";
    if (!q || !grid) return;
    grid.innerHTML = skeletonCardsHtml(10);
    try {
      const results = await invoke("search_anime", { query: q });
      ANIMES = results || [];
      cardIndex = 0;
      grid.innerHTML = ANIMES.length > 0
        ? buildCardsHtml(ANIMES, true)
        : emptyStateHtml('Sin resultados para "' + escHtml(q) + '"', "Revisa la ortografía o prueba con el título en inglés o en romaji.");
      bindCardClicks(grid, ANIMES);
      if (ANIMES.length > 0) {
        currentArea = "cards";
        updateFocus();
      }
    } catch (err) {
      grid.innerHTML = emptyStateHtml("No se pudo buscar", escHtml(String(err)));
    }
  };
  document.getElementById("anime-search-btn")?.addEventListener("click", runSearch);
  document.getElementById("anime-search-input")?.addEventListener("keydown", async function (e) {
    if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      this.blur();
      await runSearch();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      e.stopPropagation();
      this.blur();
      if (ANIMES.length > 0) {
        cardIndex = 0;
        currentArea = "cards";
      } else {
        searchBarIndex = 1;
        currentArea = "search_bar";
      }
      updateFocus();
    } else if (e.key === "Escape" || e.key === "GoBack") {
      e.preventDefault();
      e.stopPropagation();
      this.blur();
      currentArea = ANIMES.length > 0 ? "cards" : "search_bar";
      updateFocus();
    } else {
      e.stopPropagation();
    }
  });
  document.getElementById("close-episode-bar-btn")?.addEventListener("click", function () {
    document.getElementById("episode-bar")?.classList.add("hidden");
    currentArea = "cards";
    updateFocus();
  });
  document.getElementById("detail-back-btn")?.addEventListener("click", function () {
    detailBack();
  });
  document.getElementById("detail-exit-btn")?.addEventListener("click", function () {
    detailExit();
  });

  const tauriEvent = window.__TAURI__ && window.__TAURI__.event;
  if (tauriEvent) {
    tauriEvent.listen("android-exo-play", function (event) {
      const data = event.payload || {};
      if (window.AndroidExo && data.url) {
        const titleEl = document.getElementById("osd-episode-title");
        const domTitle = titleEl && titleEl.textContent ? titleEl.textContent.trim() : "";
        const epTitle = currentPlayingFullTitle || domTitle;
        const npNow = readNowPlaying();
        const animeIdNow = npNow && npNow.anime ? npNow.anime.id || 0 : 0;
        const epNow = parseInt(data.episode, 10) || (npNow ? npNow.ep : 0) || 0;
        const startAt = data.startMs > 0 ? Math.floor(data.startMs) : animeIdNow ? getResumeMs(animeIdNow, epNow) : 0;
        // Duración estimada por si el reproductor no la informa (0 = sin estimación)
        try {
          if (typeof window.AndroidExo.setEstimatedDuration === "function") {
            window.AndroidExo.setEstimatedDuration(Math.round((animeIdNow ? estimatedDurationSec(animeIdNow) : 0) * 1000));
          }
        } catch (_) { }
        if (window.AndroidExo.playEpisode && epNow > 0) {
          window.AndroidExo.playEpisode(
            data.url, data.subtitlePath || "", epTitle, startAt,
            epNow, npNow ? npNow.max || 0 : 0, animeIdNow ? String(animeIdNow) : ""
          );
        } else if (startAt > 0 && window.AndroidExo.playWithTitleAt) {
          window.AndroidExo.playWithTitleAt(data.url, data.subtitlePath || "", epTitle, startAt);
        } else if (window.AndroidExo.playWithTitle) {
          window.AndroidExo.playWithTitle(data.url, data.subtitlePath || "", epTitle);
        } else {
          window.AndroidExo.play(data.url, data.subtitlePath || "");
        }
      }
    });

    tauriEvent.listen("ai-sub-progress", function (event) {
      const p = event.payload || {};
      const el = document.getElementById("load-status");
      if (!el) return;
      el.textContent = (p.phase || "Traduciendo con IA...") + (p.total ? " (" + (p.done || 0) + "/" + p.total + " partes)" : "");
    });

    tauriEvent.listen("ai-sub-status", function (event) {
      const state = event.payload;
      let subLoader = document.getElementById("sub-zone-loader");
      if (!subLoader) {
        subLoader = document.createElement("div");
        subLoader.id = "sub-zone-loader";
        subLoader.style.cssText =
          "position: fixed; bottom: 115px; left: 50%; transform: translateX(-50%);" +
          "background: rgba(11, 11, 13, 0.88); border: 1px solid rgba(var(--accent-rgb), 0.7);" +
          "color: #ffffff; padding: 10px 24px; border-radius: 6px; display: none;" +
          "align-items: center; gap: 12px; font-family: sans-serif; font-size: 16px;" +
          "font-weight: 600; z-index: 1400; box-shadow: 0 4px 18px rgba(0, 0, 0, 0.85);" +
          "pointer-events: none; transition: opacity 0.25s ease;";
        document.body.appendChild(subLoader);
      }
      if (state === "loading") {
        if (!isSearching) return;
        const ov = document.getElementById("loading-overlay");
        if (ov) ov.style.display = "flex";
        const loadStatus = document.getElementById("load-status");
        if (loadStatus) {
          loadStatus.dataset.aiMode = "1";
          loadStatus.textContent = "Creando subtítulo en Español Latino...";
        }
        const wrap = document.getElementById("load-progress-wrap");
        const bar = document.getElementById("load-progress-bar");
        const pctEl = document.getElementById("load-progress-pct");
        const stepEl = document.getElementById("load-progress-step");
        if (wrap) wrap.style.display = "block";
        if (bar && parseInt(bar.style.width || "0", 10) < 65) bar.style.width = "65%";
        if (pctEl && parseInt(pctEl.textContent || "0", 10) < 65) pctEl.textContent = "65%";
        if (stepEl) stepEl.textContent = "Traduciendo subtítulos con IA...";
        subLoader.innerHTML = "Creando subtítulo en Español Latino...";
        subLoader.style.display = "flex";
        subLoader.style.opacity = "1";
      } else if (state === "done") {
        subLoader.innerHTML = "✓ Subtítulos en esp latino listos";
        setTimeout(function () {
          subLoader.style.opacity = "0";
          setTimeout(function () {
            subLoader.style.display = "none";
          }, 300);
        }, 2500);
      } else if (state === "nokey" || state === "error") {
        // Avisos: sin clave de Gemini, o la traducción falló. Se queda el subtítulo original.
        subLoader.textContent = state === "nokey"
          ? "Solo hay subtítulos en inglés. Pon la clave de Gemini en Ajustes para traducirlos."
          : "No se pudo traducir con IA. Se reproduce con los subtítulos originales.";
        subLoader.style.display = "flex";
        subLoader.style.opacity = "1";
        clearTimeout(window.aiSubNoticeTimer);
        window.aiSubNoticeTimer = setTimeout(function () {
          subLoader.style.opacity = "0";
          setTimeout(function () {
            subLoader.style.display = "none";
          }, 300);
        }, 8000);
      } else {
        subLoader.style.display = "none";
      }
    });

    tauriEvent.listen("load-progress", function (event) {
      if (!isSearching) return;
      const data = event.payload || {};
      const ov = document.getElementById("loading-overlay");
      const wrap = document.getElementById("load-progress-wrap");
      const bar = document.getElementById("load-progress-bar");
      const pctEl = document.getElementById("load-progress-pct");
      const stepEl = document.getElementById("load-progress-step");
      const statusEl = document.getElementById("load-status");
      if (ov) ov.style.display = "flex";
      if (wrap) wrap.style.display = "block";
      if (bar && typeof data.percent === "number") bar.style.width = data.percent + "%";
      if (pctEl && typeof data.percent === "number") pctEl.textContent = data.percent + "%";
      if (stepEl && data.label) stepEl.textContent = data.label;
      if (statusEl && data.label) {
        statusEl.dataset.aiMode = "1";
        statusEl.textContent = data.label;


      }
    });
  }
  if (typeof window.crHandleReturnFromPlayer === "function") window.crHandleReturnFromPlayer();
  if (window.AndroidExo && typeof window.AndroidExo.consumeOpenSubsFlag === "function") {
    const subsMs = window.AndroidExo.consumeOpenSubsFlag();
    if (subsMs >= 0) {
      setTimeout(() => {
        if (typeof window.openSubtitlePickerForCurrentEpisode === "function") {
          window.openSubtitlePickerForCurrentEpisode(subsMs);
        }
      }, 300);
    }
  }
  if (window.AndroidExo && typeof window.AndroidExo.consumeOpenSourcesFlag === "function") {
    if (window.AndroidExo.consumeOpenSourcesFlag()) {
      setTimeout(() => {
        if (typeof window.openSourcesForCurrentEpisode === "function") {
          window.openSourcesForCurrentEpisode();
        }
      }, 300);
    }
  }
});