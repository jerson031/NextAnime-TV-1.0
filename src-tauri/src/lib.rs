// Mensajes de depuración: solo se imprimen en desarrollo (`tauri dev`) o si se define la variable
// de entorno NEXTANIME_DEBUG. En la app instalada no cuestan nada y no muestran rutas ni datos.
macro_rules! dlog {
    ($($arg:tt)*) => {
        if $crate::debug_log_enabled() {
            println!($($arg)*);
        }
    };
}

#[path = "providers/beatz.rs"]
mod beatz;
mod debrid;
mod metadata;
mod keys;
mod movie_rank;
mod p2p;
mod player;
mod providers;
mod season_map;
mod subtitles;

use debrid::torbox::{
    find_first_cached_hash, last_pack_episode_files, resolve_direct_link, resolve_direct_link_movie,
};
use metadata::anilist::{
    AnimeItem, fetch_airing_anime, fetch_catalog_page, fetch_today_airing_anime,
    search_anime_anilist,
};

use player::mpv::{
    PlayerStatus, get_player_status, launch_mpv_player, send_mpv_ipc, stop_mpv_player,
};

use serde_json::json;
use std::collections::HashSet;
use tauri::{Manager, Window, WindowEvent};

use std::sync::atomic::{AtomicBool, Ordering};
/// true mientras hay un reproductor MPV de escritorio abierto
static PC_PLAYER_ACTIVE: AtomicBool = AtomicBool::new(false);
/// true si el usuario pasó del modo pantalla completa al modo ventana
static PC_WINDOWED: AtomicBool = AtomicBool::new(false);
/// true cuando la ventana transparente ya es "hija" (owned) de la ventana de MPV
static PC_LINKED: AtomicBool = AtomicBool::new(false);

#[cfg(all(windows, target_pointer_width = "64"))]
#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowLongPtrW(hwnd: isize, index: i32, new_long: isize) -> isize;
}

/// Convierte la ventana transparente en ventana "propiedad" de MPV (Windows):
/// siempre queda encima de MPV, se minimiza, se restaura y se oculta junto con él.
async fn link_overlay_to_mpv(window: &Window) -> bool {
    #[cfg(all(windows, target_pointer_width = "64"))]
    {
        for _ in 0..40 {
            if let Ok(v) = send_mpv_ipc(json!({ "command": ["get_property", "window-id"] })).await {
                if let Some(id) = v["data"].as_i64() {
                    if id > 0 {
                        if let Ok(h) = window.hwnd() {
                            let overlay = h.0 as isize;
                            unsafe {
                                SetWindowLongPtrW(overlay, -8, id as isize); // GWLP_HWNDPARENT
                            }
                            let _ = window.set_always_on_top(false);
                            PC_LINKED.store(true, Ordering::SeqCst);
                            return true;
                        }
                    }
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        }
        false
    }
    #[cfg(not(all(windows, target_pointer_width = "64")))]
    {
        let _ = window;
        false
    }
}

/// Hace que la ventana de MPV ocupe exactamente el mismo rectángulo que la ventana transparente de Tauri
async fn sync_mpv_to_window(window: &Window) {
    #[cfg(not(target_os = "android"))]
    {
        if window.is_minimized().unwrap_or(false) {
            return;
        }
        if let (Ok(pos), Ok(size)) = (window.inner_position(), window.inner_size()) {
            if size.width > 0 && size.height > 0 {
                let geo = format!("{}x{}+{}+{}", size.width, size.height, pos.x, pos.y);
                let _ = send_mpv_ipc(json!({ "command": ["set_property", "geometry", geo] })).await;
            }
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = window;
    }
}

/// Configura la ventana de Tauri para flotar transparente encima de MPV en escritorio
fn set_osd_window_mode(window: &Window, active: bool) {
    #[cfg(not(target_os = "android"))]
    {
        PC_PLAYER_ACTIVE.store(active, Ordering::SeqCst);
        PC_WINDOWED.store(false, Ordering::SeqCst);
        PC_LINKED.store(false, Ordering::SeqCst);
        if active {
            let _ = window.set_decorations(false);
            let _ = window.set_fullscreen(true);
            let _ = window.set_always_on_top(true);
            // Un solo botón en la barra de tareas mientras se reproduce (queda el de MPV)
            let _ = window.set_skip_taskbar(true);
            let _ = window.set_focus();
        } else {
            let _ = window.set_skip_taskbar(false);
            let _ = window.set_always_on_top(false);
            let _ = window.set_fullscreen(false);
            let _ = window.set_decorations(true);
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = (window, active);
    }
}

#[tauri::command]
async fn get_airing_anime() -> Result<Vec<AnimeItem>, String> {
    fetch_airing_anime().await
}
#[tauri::command]
async fn search_anime(query: String) -> Result<Vec<AnimeItem>, String> {
    search_anime_anilist(&query).await
}
#[tauri::command]
async fn get_today_anime() -> Result<Vec<AnimeItem>, String> {
    fetch_today_airing_anime().await
}

#[tauri::command]
async fn get_catalog_page(
    page: i32,
    genre: String,
    sort: String,
    year: Option<String>,
    format: Option<String>,
) -> Result<Vec<AnimeItem>, String> {
    fetch_catalog_page(page, 25, genre, sort, year, format).await
}

// --- NUEVO CÓDIGO FASE 2 ---
mod mappings;
use mappings::{
    SavedSourceMapping, SavedSubtitleChoice, clear_subtitle_choice, get_saved_mapping,
    load_last_play, save_mapping_hint, save_subtitle_choice,
};
use providers::multi_aggregator::search_multi_provider_scored;
use serde::Serialize;
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize)]
pub struct SourceOptionDto {
    pub title: String,
    pub magnet: String,
    pub info_hash: String,
    pub source: String,
    pub total_pct: u8,
    pub size_mb: u64,
    pub seeders: u32,
    pub resolution_score: u8,
    pub spanish_score: u8,
    pub is_cached: bool,
    /// El título parece ser de otro episodio que el pedido (el selector lo marca)
    pub other_episode: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlayEpisodeResponse {
    pub status: String, // "playing" | "select_source"
    pub played_title: Option<String>,
    pub reason: Option<String>,
    pub candidates: Vec<SourceOptionDto>,
}

/// Opción de BeatZ-Anime (enlace directo, sin TorBox) para el selector de fuentes.
fn beatz_option(hit: &beatz::BeatzHit) -> SourceOptionDto {
    // Identificador estable derivado de la URL (FNV-1a), para que no choque con hashes reales
    let mut h: u64 = 0xcbf29ce484222325;
    for b in hit.url.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    SourceOptionDto {
        title: hit.file_name.clone(),
        magnet: format!("{}{}", beatz::DIRECT_PREFIX, hit.url),
        info_hash: format!("beatz-{:016x}", h),
        source: beatz::SOURCE_NAME.to_string(),
        total_pct: 100,
        size_mb: hit.size_bytes / (1024 * 1024),
        seeders: 0,
        resolution_score: 3,
        // El MKV trae su pista en español; el reproductor verifica las pistas reales
        spanish_score: 95,
        is_cached: false,
        other_episode: false,
    }
}

/// Si `magnet` es un enlace directo de BeatZ-Anime generado por nosotros, devuelve la URL.
fn beatz_direct_url(magnet: &str) -> Option<&str> {
    let url = magnet.strip_prefix(beatz::DIRECT_PREFIX)?;
    beatz::is_trusted_direct(url).then_some(url)
}

/// Busca el episodio en BeatZ-Anime. Nunca falla: ante cualquier problema devuelve None.
async fn beatz_lookup(search_titles: &[String], episode: i32) -> Option<beatz::BeatzHit> {
    tokio::time::timeout(
        std::time::Duration::from_secs(20),
        beatz::find_episode(search_titles, episode),
    )
    .await
    .ok()
    .flatten()
}

fn build_search_titles(title: &str, title_romaji: &str, synonyms: Vec<String>) -> Vec<String> {
    let mut seen_titles = HashSet::new();
    let mut search_titles = Vec::new();
    for raw in std::iter::once(title.to_string())
        .chain(std::iter::once(title_romaji.to_string()))
        .chain(synonyms.into_iter())
    {
        let clean = raw.trim().to_string();
        if !clean.is_empty() && seen_titles.insert(clean.to_lowercase()) {
            search_titles.push(clean);
        }
    }
    search_titles
}

/// Lista de fuentes del selector: las de torrents (TorBox) más, si existe, el enlace directo de
/// BeatZ-Anime justo debajo de la mejor opción (la selección por defecto no cambia).
#[tauri::command]
async fn search_episode_sources(
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    episode: i32,
    year: Option<i32>,
    media_format: Option<String>,
) -> Result<Vec<SourceOptionDto>, String> {
    let search_titles = build_search_titles(&title, &title_romaji, synonyms.clone());
    let torbox = if movie_titles_for(&media_format, &search_titles).is_some() {
        search_movie_sources_torbox(title, title_romaji, synonyms, year, media_format.as_deref()).await
    } else {
        search_episode_sources_torbox(title, title_romaji, synonyms, episode, year).await
    };
    let beatz_opt = beatz_lookup(&search_titles, episode)
        .await
        .map(|h| beatz_option(&h));
    match (torbox, beatz_opt) {
        (Ok(mut list), Some(b)) => {
            let at = list.len().min(1);
            list.insert(at, b);
            Ok(list)
        }
        (Ok(list), None) => Ok(list),
        (Err(_), Some(b)) => Ok(vec![b]),
        (Err(e), None) => Err(e),
    }
}

/// Ajustes: dice si hay claves guardadas (solo los últimos 4 caracteres, nunca la clave completa).
#[tauri::command]
fn get_api_keys_status() -> serde_json::Value {
    keys::status()
}

/// Ajustes: guarda las claves del usuario. `None` = sin cambios, texto vacío = borrar.
#[tauri::command]
fn set_api_keys(
    app: tauri::AppHandle,
    torbox: Option<String>,
    gemini: Option<String>,
) -> Result<serde_json::Value, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("No se encontró la carpeta de datos: {}", e))?;
    keys::set(&dir, torbox.as_deref(), gemini.as_deref())?;
    Ok(keys::status())
}

/// Ajuste de PC: modo "sin TorBox" (P2P, beta). true = reproducir por torrent directo.
#[tauri::command]
fn set_p2p_mode(on: bool) {
    p2p::set_forced(on);
}

/// ¿Se reproduce sin TorBox? Si el usuario lo eligió, o si el programa se compiló sin clave.
fn p2p_active() -> bool {
    p2p::forced() || keys::torbox().trim().is_empty()
}

/// Igual que `find_first_cached_hash`, pero en modo sin TorBox no hay caché que consultar.
async fn cached_hit(hashes: &[String]) -> Result<Option<String>, String> {
    if p2p_active() {
        return Ok(None);
    }
    find_first_cached_hash(&keys::torbox(), hashes).await
}

/// Ajuste de PC: nivel de uso de red/buffer del reproductor ("ahorro" | "normal" | "maximo").
#[tauri::command]
fn set_net_profile(level: String) {
    player::mpv::set_net_profile(&level);
}

/// MODO AUDIO LATINO: fuentes de Nyaa que traen doblaje latino (módulo `latino_audio`).
/// Aparte de la búsqueda normal: solo se llama cuando el usuario pulsa el botón del selector.
/// Devuelve una lista vacía si no hay ninguna.
#[tauri::command]
async fn search_latino_audio_sources(
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    episode: i32,
) -> Result<Vec<SourceOptionDto>, String> {
    let search_titles = build_search_titles(&title, &title_romaji, synonyms);
    let ep = if episode > 0 {
        episode + torrent_episode_offset(&search_titles)
    } else {
        episode
    };
    // 1) nekoBT con audio latino verificado (campo audio_lang = es-419)
    let verified: Vec<providers::nyaa::TorrentCandidate> = match build_http_client(12) {
        Ok(client) => providers::nekobt::search_nekobt_audio_latino(&client, &search_titles, ep).await,
        Err(_) => Vec::new(),
    };
    let verified_hashes: HashSet<String> = verified.iter().map(|c| c.info_hash.clone()).collect();
    // 2) Nyaa: releases cuyo título dice latino (si falla pero hay verificados, se siguen usando)
    let mut found = match providers::latino_audio::search_latino_audio(&search_titles, ep).await {
        Ok(v) => v,
        Err(e) => {
            if verified.is_empty() {
                return Err(e);
            }
            Vec::new()
        }
    };
    found.retain(|(c, _)| !verified_hashes.contains(&c.info_hash));
    if found.is_empty() && verified.is_empty() {
        return Ok(Vec::new());
    }

    let mut cached_hashes = HashSet::new();
    let mut rem: Vec<String> = verified
        .iter()
        .map(|c| c.info_hash.clone())
        .chain(found.iter().map(|(c, _)| c.info_hash.clone()))
        .collect();
    for _ in 0..3 {
        if let Ok(Some(hit)) = cached_hit(&rem).await {
            cached_hashes.insert(hit.clone());
            rem.retain(|h| h != &hit);
        } else {
            break;
        }
    }

    let mut options: Vec<SourceOptionDto> = verified
        .into_iter()
        .map(|c| {
            let is_cached = cached_hashes.contains(&c.info_hash);
            SourceOptionDto {
                title: c.title,
                magnet: c.magnet,
                info_hash: c.info_hash,
                source: "nekoBT · Latino".to_string(),
                total_pct: 95,
                size_mb: c.size_mb,
                seeders: c.seeders,
                resolution_score: c.resolution_score,
                spanish_score: 100,
                is_cached,
                other_episode: false,
            }
        })
        .collect();
    options.extend(found
        .into_iter()
        .map(|(c, score)| {
            let is_cached = cached_hashes.contains(&c.info_hash);
            SourceOptionDto {
                title: c.title,
                magnet: c.magnet,
                info_hash: c.info_hash,
                source: "Nyaa · Latino".to_string(),
                total_pct: score,
                size_mb: c.size_mb,
                seeders: c.seeders,
                resolution_score: c.resolution_score,
                spanish_score: 100,
                is_cached,
                other_episode: false,
            }
        }));
    // Verificados (nekoBT) primero; dentro de cada grupo: en caché, luego puntaje
    options.sort_by(|a, b| {
        let va = a.source == "nekoBT · Latino";
        let vb = b.source == "nekoBT · Latino";
        vb.cmp(&va)
            .then(b.is_cached.cmp(&a.is_cached))
            .then(b.total_pct.cmp(&a.total_pct))
    });
    Ok(options)
}

/// MODO PELÍCULA / OVA / ESPECIAL: fuentes sin número de episodio y con puntaje propio
/// (`movie_rank::movie_pct`). La búsqueda de series (`search_episode_sources_torbox`) no se toca.
async fn search_movie_sources_torbox(
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    year: Option<i32>,
    media_format: Option<&str>,
) -> Result<Vec<SourceOptionDto>, String> {
    let search_titles = build_search_titles(&title, &title_romaji, synonyms);
    // episode = 0: consultas y filtros sin número de episodio (la misma ruta que los packs)
    let scored = search_multi_provider_scored(&search_titles, 0, year).await?;

    let mut cached_hashes = HashSet::new();
    let mut rem: Vec<String> = scored
        .iter()
        .map(|s| s.candidate.info_hash.clone())
        .collect();
    for _ in 0..3 {
        if let Ok(Some(found)) = cached_hit(&rem).await {
            cached_hashes.insert(found.clone());
            rem.retain(|h| h != &found);
        } else {
            break;
        }
    }

    let mut options: Vec<SourceOptionDto> = scored
        .into_iter()
        .map(|s| {
            let is_cached = cached_hashes.contains(&s.candidate.info_hash);
            let pct = movie_rank::movie_pct(&s.candidate, &search_titles, media_format);
            SourceOptionDto {
                title: s.candidate.title,
                magnet: s.candidate.magnet,
                info_hash: s.candidate.info_hash,
                source: s.source,
                total_pct: pct,
                size_mb: s.candidate.size_mb,
                seeders: s.candidate.seeders,
                resolution_score: s.candidate.resolution_score,
                spanish_score: s.candidate.spanish_score,
                is_cached,
                other_episode: false,
            }
        })
        .collect();

    // Orden: disponibilidad (en caché > con semillas > sin semillas), luego porcentaje.
    // El español ya está dentro del porcentaje.
    let key = |o: &SourceOptionDto| -> (u8, u8) {
        let avail = if o.is_cached {
            2
        } else if o.seeders > 0 {
            1
        } else {
            0
        };
        (avail, o.total_pct)
    };
    options.sort_by(|a, b| key(b).cmp(&key(a)));
    Ok(options)
}

/// Fuentes de torrents puntuadas y marcadas con la caché de TorBox (sin BeatZ).
async fn search_episode_sources_torbox(
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    episode: i32,
    year: Option<i32>,
) -> Result<Vec<SourceOptionDto>, String> {
    let search_titles = build_search_titles(&title, &title_romaji, synonyms);
    // Entradas de AniList que continúan una temporada (p. ej. "2nd & 3rd STAGE") numeran
    // desde 1, pero los torrents siguen la numeración original (S06E02...).
    let episode = episode + torrent_episode_offset(&search_titles);
    let mut scored = search_multi_provider_scored(&search_titles, episode, year).await?;

    if scored.iter().all(|s| s.total_pct < 60) {
        if let Ok(packs) = search_multi_provider_scored(&search_titles, 0, year).await {
            let mut existing: HashSet<String> = scored
                .iter()
                .map(|s| s.candidate.info_hash.clone())
                .collect();

            for p in packs {
                if existing.insert(p.candidate.info_hash.clone()) {
                    scored.push(p);
                }
            }
            scored.sort_by(|a, b| {
                b.total_pct
                    .cmp(&a.total_pct)
                    .then_with(|| a.candidate.size_mb.cmp(&b.candidate.size_mb))
            });
        }
    }

    let mut cached_hashes = HashSet::new();
    let mut rem: Vec<String> = scored
        .iter()
        .map(|s| s.candidate.info_hash.clone())
        .collect();
    for _ in 0..3 {
        if let Ok(Some(found)) = cached_hit(&rem).await {
            cached_hashes.insert(found.clone());
            rem.retain(|h| h != &found);
        } else {
            break;
        }
    }

    let mut options: Vec<SourceOptionDto> = scored
        .into_iter()
        .map(|s| {
            let is_cached = cached_hashes.contains(&s.candidate.info_hash);
            let other_episode = episode > 0
                && providers::multi_aggregator::title_is_other_episode(&s.candidate.title, episode);
            SourceOptionDto {
                title: s.candidate.title,
                magnet: s.candidate.magnet,
                info_hash: s.candidate.info_hash,
                source: s.source,
                total_pct: s.total_pct,
                size_mb: s.candidate.size_mb,
                seeders: s.candidate.seeders,
                resolution_score: s.candidate.resolution_score,
                spanish_score: s.candidate.spanish_score,
                is_cached,
                other_episode,
            }
        })
        .collect();

    // Orden final del selector, por criterios (cada uno solo desempata al anterior):
    //   1. que no sea de otro episodio, 2. español (confirmado > probable > ninguno),
    //   3. disponibilidad (en caché > con semillas > sin semillas), 4. el porcentaje de siempre.
    // El porcentaje mostrado no cambia. `sort_by` es estable.
    let key = |o: &SourceOptionDto| -> (bool, u8, u8, u8) {
        let es_tier = if o.spanish_score >= 90 {
            3
        } else if o.spanish_score >= 70 {
            2
        } else {
            1
        };
        let avail = if o.is_cached {
            2
        } else if o.seeders > 0 {
            1
        } else {
            0
        };
        (!o.other_episode, es_tier, avail, o.total_pct)
    };
    options.sort_by(|a, b| key(b).cmp(&key(a)));
    Ok(options)
}

// --- SELECTOR DE SUBTÍTULOS (otro proveedor / mejor coincidencia) ---
fn subtitle_cache_dir(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    app.path()
        .app_cache_dir()
        .map(|d| d.join("subtitles"))
        .map_err(|e| format!("No se pudo obtener la carpeta de caché: {}", e))
}

/// Busca TODOS los subtítulos en español disponibles para el episodio, ya descargados,
/// analizados y puntuados (mejor primero).
#[tauri::command]
async fn search_subtitle_options(
    app: AppHandle,
    anilist_id: i32,
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    episode: i32,
) -> Result<Vec<subtitles::fetcher::SubOption>, String> {
    let titles = build_search_titles(&title, &title_romaji, synonyms);
    let dir = subtitle_cache_dir(&app)?;
    // URL del video que se estaba viendo (para el hash del archivo y su duración)
    let stream_url = load_last_play(&app, anilist_id, episode).map(|p| p.stream_url);
    subtitles::fetcher::search_subtitle_options(
        anilist_id,
        &titles,
        episode,
        &dir,
        stream_url.as_deref(),
        true,
    )
    .await
}

/// Guarda la elección del usuario para ese episodio y reinicia la reproducción con ese subtítulo.
#[tauri::command]
async fn apply_subtitle_choice(
    app: AppHandle,
    window: Window,
    anilist_id: i32,
    episode: i32,
    option: subtitles::fetcher::SubOption,
    start_ms: Option<i64>,
) -> Result<(), String> {
    let dir = subtitle_cache_dir(&app)?;
    let src = std::path::PathBuf::from(&option.path);
    if !src.starts_with(&dir) || !src.exists() {
        return Err("El archivo de subtítulo ya no está disponible. Vuelve a buscar.".to_string());
    }
    let kept = subtitles::fetcher::persist_choice(&src, &dir, anilist_id, episode)?;

    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    save_subtitle_choice(
        &app,
        anilist_id,
        episode,
        SavedSubtitleChoice {
            provider: option.provider.clone(),
            label: option.label.clone(),
            url: option.url.clone(),
            path: kept.clone(),
            format: option.format.clone(),
            score: option.score,
            saved_at: now_secs,
        },
    )?;

    #[cfg(target_os = "android")]
    {
        let last = load_last_play(&app, anilist_id, episode).ok_or_else(|| {
            "No encuentro el video que estabas viendo. Abre el episodio de nuevo: el subtítulo ya quedó guardado."
                .to_string()
        })?;
        use tauri::Emitter;
        let _ = window.emit(
            "android-exo-play",
            json!({
                "url": last.stream_url,
                "title": last.title,
                "episode": episode,
                "subtitlePath": kept,
                "preferSpanish": true,
                "startMs": start_ms.unwrap_or(0)
            }),
        );
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (&window, start_ms);
        let _ = send_mpv_ipc(json!({
            "command": ["sub-add", kept.replace('\\', "/"), "select", option.label]
        }))
        .await;
    }
    Ok(())
}

/// Traduce con IA (inglés -> español) el subtítulo de este episodio y devuelve una opción lista
/// para aplicar con `apply_subtitle_choice`. Emite "ai-sub-progress" {phase, done, total}.
#[tauri::command]
async fn ai_translate_subtitle(
    app: AppHandle,
    window: Window,
    anilist_id: i32,
    title: String,
    episode: i32,
) -> Result<subtitles::fetcher::SubOption, String> {
    use tauri::Emitter;
    let cache = subtitle_cache_dir(&app)?;
    let perm = app
        .path()
        .app_data_dir()
        .map(|d| d.join("ai_subs"))
        .map_err(|e| format!("No se pudo obtener la carpeta de datos: {}", e))?;
    let stream_url = load_last_play(&app, anilist_id, episode).map(|p| p.stream_url);
    let w = window.clone();
    let progress = move |phase: &str, done: usize, total: usize| {
        let _ = w.emit(
            "ai-sub-progress",
            json!({ "phase": phase, "done": done, "total": total }),
        );
    };
    subtitles::fetcher::ai_translate_subtitle(
        anilist_id,
        &title,
        episode,
        &cache,
        &perm,
        stream_url.as_deref(),
        &progress,
    )
    .await
}

/// Olvida la elección manual: el episodio vuelve a usar la selección automática.
#[tauri::command]
async fn clear_subtitle_choice_cmd(
    app: AppHandle,
    anilist_id: i32,
    episode: i32,
) -> Result<(), String> {
    clear_subtitle_choice(&app, anilist_id, episode)
}

#[tauri::command]
async fn play_and_save_source(
    app: AppHandle,
    window: Window,
    anilist_id: i32,
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    episode: i32,
    magnet: String,
    info_hash: String,
    release_title: String,
    spanish_score: u8,
    media_format: Option<String>,
    audio_mode: Option<String>,
) -> Result<String, String> {
    let search_titles = build_search_titles(&title, &title_romaji, synonyms);
    let movie_titles = movie_titles_for(&media_format, &search_titles);
    let (target_season, _) = resolve_target_season(anilist_id, &search_titles);
    let ep_off = torrent_episode_offset(&search_titles);
    // BeatZ-Anime es un enlace directo: no pasa por TorBox
    let direct = beatz_direct_url(&magnet).map(|u| u.to_string());
    let stream_url = match &direct {
        Some(u) => u.clone(),
        None => resolve_link_for(&magnet, episode + ep_off, target_season, movie_titles.as_deref()).await?,
    };
    // TorBox confirma si el torrent trae varios episodios (pack), aunque el título no lo diga
    let is_pack = direct.is_none() && last_pack_episode_files() >= 3;
    let full_title = format!("{} - Episodio {}", title, episode);

    // Modo "Audio latino": se arma para este arranque y no se guarda como fuente del episodio
    let is_latino = audio_mode.as_deref() == Some("latino");
    player::mpv::set_latino_audio(is_latino);

    set_osd_window_mode(&window, true);
    if let Err(e) = launch_mpv_player(
        window.clone(),
        &stream_url,
        &full_title,
        search_titles,
        episode,
        anilist_id,
        spanish_score,
    )
    .await
    {
        set_osd_window_mode(&window, false);
        return Err(e);
    }

    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    if !is_latino {
        let _ = save_mapping_hint(
            &app,
            anilist_id,
            episode,
            SavedSourceMapping {
                info_hash,
                magnet,
                title: release_title,
                spanish_score,
                saved_at: now_secs,
            },
            is_pack,
        );
    }

    Ok(full_title)
}

/// Reproduce el episodio desde BeatZ-Anime (enlace directo) y lo recuerda para ese capítulo.
async fn play_beatz_hit(
    app: &AppHandle,
    window: &Window,
    hit: &beatz::BeatzHit,
    title: &str,
    search_titles: Vec<String>,
    episode: i32,
    anilist_id: i32,
) -> Result<PlayEpisodeResponse, String> {
    let opt = beatz_option(hit);
    let full_title = format!("{} - Episodio {}", title, episode);
    set_osd_window_mode(window, true);
    if let Err(e) = launch_mpv_player(
        window.clone(),
        &hit.url,
        &full_title,
        search_titles,
        episode,
        anilist_id,
        opt.spanish_score,
    )
    .await
    {
        set_osd_window_mode(window, false);
        return Err(e);
    }
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let _ = save_mapping_hint(
        app,
        anilist_id,
        episode,
        SavedSourceMapping {
            info_hash: opt.info_hash,
            magnet: opt.magnet,
            title: opt.title,
            spanish_score: opt.spanish_score,
            saved_at: now_secs,
        },
        false,
    );
    Ok(PlayEpisodeResponse {
        status: "playing".to_string(),
        played_title: Some(full_title),
        reason: None,
        candidates: Vec::new(),
    })
}

#[tauri::command]
async fn play_anime_episode(
    app: AppHandle,
    window: Window,
    anilist_id: i32,
    title: String,
    title_romaji: String,
    synonyms: Vec<String>,
    episode: i32,
    year: Option<i32>,
    media_format: Option<String>,
) -> Result<PlayEpisodeResponse, String> {
    let search_titles = build_search_titles(&title, &title_romaji, synonyms.clone());
    let movie_titles = movie_titles_for(&media_format, &search_titles);
    // El modo "Audio latino" solo lo arma la elección manual en el selector
    player::mpv::set_latino_audio(false);
    let (target_season, season_known) = resolve_target_season(anilist_id, &search_titles);
    let ep_off = torrent_episode_offset(&search_titles);

    // 1. Revisar caché local mappings.json (100% garantizado si ya se eligió)
    // Con desfase de numeración, un mapeo guardado antes de corregirlo puede apuntar a otro
    // capítulo: se ignora si su título es de un episodio distinto al pedido.
    let saved_mapping = get_saved_mapping(&app, anilist_id, episode).filter(|m| {
        ep_off == 0
            || !providers::multi_aggregator::title_is_other_episode(&m.title, episode + ep_off)
    });
    if let Some(saved) = saved_mapping {
        let saved_url = match beatz_direct_url(&saved.magnet) {
            Some(u) => Ok(u.to_string()),
            None => {
                resolve_link_for(&saved.magnet, episode + ep_off, target_season, movie_titles.as_deref()).await
            }
        };
        if let Ok(stream_url) = saved_url {
            let full_title = format!("{} - Episodio {}", title, episode);
            set_osd_window_mode(&window, true);
            if launch_mpv_player(
                window.clone(),
                &stream_url,
                &full_title,
                search_titles.clone(),
                episode,
                anilist_id,
                saved.spanish_score,
            )
            .await
            .is_ok()
            {
                return Ok(PlayEpisodeResponse {
                    status: "playing".to_string(),
                    played_title: Some(full_title),
                    reason: None,
                    candidates: Vec::new(),
                });
            }
            set_osd_window_mode(&window, false);
        }
    }

    // 2. Buscar fuentes ordenadas por %
    let sources_res = if movie_titles.is_some() {
        search_movie_sources_torbox(title.clone(), title_romaji, synonyms, year, media_format.as_deref()).await
    } else {
        search_episode_sources_torbox(title.clone(), title_romaji, synonyms, episode, year).await
    };
    let candidates =
        match sources_res
        {
            Ok(c) => c,
            Err(e) => {
                // Ningún buscador de torrents halló el episodio: respaldo con BeatZ-Anime
                dlog!(
                    "[Play] Sin fuentes de torrents ({}). Probando BeatZ-Anime...",
                    e
                );
                if let Some(hit) = beatz_lookup(&search_titles, episode).await {
                    return play_beatz_hit(
                        &app,
                        &window,
                        &hit,
                        &title,
                        search_titles,
                        episode,
                        anilist_id,
                    )
                    .await;
                }
                return Err(e);
            }
        };
    // Si no se conoce la temporada (ni por la lista de TVDB ni por el título), un pack de varias
    // temporadas ("S01-S05") puede abrir el episodio de otra: no se reproduce solo, pero sigue
    // en el selector para elegirlo a mano.
    let skip_multi_season = !season_known;
    // Sin TorBox no hay caché: se considera "disponible" una fuente con semillas suficientes.
    let p2p_mode = p2p_active();
    let best_cached = candidates.iter().find(|c| {
        (c.is_cached || (p2p_mode && c.seeders >= 10))
            && !(skip_multi_season && providers::nyaa::is_multi_season_pack_title(&c.title))
    });

    // 3. Disparo automático del selector si no hay caché en TorBox o el puntaje es < 75%
    // Si la fuente en caché no trae español (ni probable) pero existen otras que sí, no se
    // reproduce sola: se deja elegir al usuario en vez de caer en inglés sin avisar.
    let es_elsewhere = candidates.iter().any(|c| c.spanish_score >= 90);
    let cached_lacks_es = best_cached
        .map(|c| c.spanish_score < 70 && es_elsewhere)
        .unwrap_or(false);
    let chosen = match best_cached {
        Some(c) if c.total_pct >= 75 && !cached_lacks_es => c,
        _ => {
            let reason_txt = if cached_lacks_es {
                "La fuente en caché no trae español, pero hay otras que sí. Elige una:"
            } else {
                "Ninguna fuente coincide del todo. Elige cuál quieres ver:"
            };
            let mut candidates = candidates;
            if let Some(hit) = beatz_lookup(&search_titles, episode).await {
                candidates.insert(0, beatz_option(&hit));
            }
            return Ok(PlayEpisodeResponse {
                status: "select_source".to_string(),
                played_title: None,
                reason: Some(reason_txt.to_string()),
                candidates,
            });
        }
    };

    // 4. Reproducción directa (>= 75% y en caché)
    let stream_url =
        match resolve_link_for(&chosen.magnet, episode + ep_off, target_season, movie_titles.as_deref()).await {
            Ok(u) => u,
            // El torrent elegido no trae este episodio: en vez de quedarse en un error, se deja elegir
            Err(e) if e.starts_with("Ningún archivo del torrent") => {
                dlog!(
                    "[Play] La fuente elegida no trae el episodio ({}). Probando BeatZ-Anime...",
                    e
                );
                if let Some(hit) = beatz_lookup(&search_titles, episode).await {
                    return play_beatz_hit(
                        &app,
                        &window,
                        &hit,
                        &title,
                        search_titles,
                        episode,
                        anilist_id,
                    )
                    .await;
                }
                return Ok(PlayEpisodeResponse {
                    status: "select_source".to_string(),
                    played_title: None,
                    reason: Some(
                        if movie_titles.is_some() {
                            "La fuente automática no contenía la película. Elige otra:".to_string()
                        } else {
                            "La fuente automática no contenía este episodio. Elige otra:".to_string()
                        },
                    ),
                    candidates,
                });
            }
            Err(e) => return Err(e),
        };
    let is_pack = last_pack_episode_files() >= 3;
    let full_title = format!("{} - Episodio {}", title, episode);
    set_osd_window_mode(&window, true);
    if let Err(e) = launch_mpv_player(
        window.clone(),
        &stream_url,
        &full_title,
        search_titles,
        episode,
        anilist_id,
        chosen.spanish_score,
    )
    .await
    {
        set_osd_window_mode(&window, false);
        return Err(e);
    }

    // Si la fuente automática era un pack, se recuerda para los capítulos siguientes
    if is_pack {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = save_mapping_hint(
            &app,
            anilist_id,
            episode,
            SavedSourceMapping {
                info_hash: chosen.info_hash.clone(),
                magnet: chosen.magnet.clone(),
                title: chosen.title.clone(),
                spanish_score: chosen.spanish_score,
                saved_at: now_secs,
            },
            true,
        );
    }

    Ok(PlayEpisodeResponse {
        status: "playing".to_string(),
        played_title: Some(full_title),
        reason: None,
        candidates: Vec::new(),
    })
}

#[tauri::command]
async fn play_direct_magnet(
    window: Window,
    magnet: String,
    custom_title: String,
) -> Result<String, String> {
    let stream_url = resolve_direct_link(&keys::torbox(), &magnet, 1, 1).await?;

    launch_mpv_player(
        window.clone(),
        &stream_url,
        &custom_title,
        vec![custom_title.clone()],
        1,
        0,
        0,
    )
    .await?;

    set_osd_window_mode(&window, true);
    Ok(custom_title)
}

#[tauri::command]
async fn mpv_status() -> Result<PlayerStatus, String> {
    get_player_status().await
}

#[tauri::command]
async fn mpv_toggle_pause() -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["cycle", "pause"] })).await?;
    Ok(())
}

#[tauri::command]
async fn mpv_seek(seconds: f64) -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["seek", seconds, "absolute"] })).await?;
    Ok(())
}

#[tauri::command]
async fn mpv_seek_relative(offset: f64) -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["seek", offset, "relative"] })).await?;
    Ok(())
}

/// Vincula la ventana transparente con la de MPV (se llama al abrir el reproductor)
#[tauri::command]
async fn pc_player_link(window: Window) -> Result<bool, String> {
    let ok = link_overlay_to_mpv(&window).await;
    #[cfg(not(target_os = "android"))]
    {
        // Primera carga: Windows a veces deja la barra de tareas encima. Se reafirma pantalla completa y foco.
        if ok && !PC_WINDOWED.load(Ordering::SeqCst) {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let _ = send_mpv_ipc(json!({ "command": ["set_property", "fullscreen", true] })).await;
            let _ = window.set_fullscreen(false);
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
            let _ = window.set_fullscreen(true);
            let _ = window.set_focus();
        }
    }
    Ok(ok)
}

#[tauri::command]
async fn mpv_set_volume(volume: f64) -> Result<(), String> {
    let v = volume.clamp(0.0, 130.0);
    send_mpv_ipc(json!({ "command": ["set_property", "volume", v] })).await?;
    Ok(())
}

#[tauri::command]
async fn mpv_set_mute(mute: bool) -> Result<(), String> {
    send_mpv_ipc(json!({ "command": ["set_property", "mute", mute] })).await?;
    Ok(())
}

#[tauri::command]
async fn mpv_set_speed(speed: f64) -> Result<(), String> {
    let sp = speed.clamp(0.25, 4.0);
    send_mpv_ipc(json!({ "command": ["set_property", "speed", sp] })).await?;
    Ok(())
}

/// Controla la ventana del reproductor en PC: "fullscreen", "windowed", "minimize" o "drag"
#[tauri::command]
async fn pc_player_window(window: Window, mode: String) -> Result<(), String> {
    #[cfg(not(target_os = "android"))]
    {
        match mode.as_str() {
            "fullscreen" => {
                PC_WINDOWED.store(false, Ordering::SeqCst);
                let _ = window.set_fullscreen(true);
                let _ = window.set_always_on_top(true);
                let _ =
                    send_mpv_ipc(json!({ "command": ["set_property", "fullscreen", true] })).await;
            }
            "windowed" => {
                PC_WINDOWED.store(true, Ordering::SeqCst);
                let _ =
                    send_mpv_ipc(json!({ "command": ["set_property", "fullscreen", false] })).await;
                let _ = window.set_fullscreen(false);
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let _ = window.unmaximize();
                tokio::time::sleep(std::time::Duration::from_millis(200)).await;
                let _ = window.set_resizable(true);
                let _ = window.set_size(tauri::LogicalSize::new(1280.0, 720.0));
                let _ = window.center();
                if !PC_LINKED.load(Ordering::SeqCst) {
                    let _ = window.set_always_on_top(true);
                }
                let _ = window.set_focus();
                // Reintenta unos instantes: Windows tarda en aplicar el nuevo tamaño
                for _ in 0..3 {
                    tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                    sync_mpv_to_window(&window).await;
                }
            }
            "minimize" => {
                let _ =
                    send_mpv_ipc(json!({ "command": ["set_property", "window-minimized", true] }))
                        .await;
                if !PC_LINKED.load(Ordering::SeqCst) {
                    // Sin vínculo con MPV hay que minimizar las dos ventanas por separado
                    let _ = window.set_always_on_top(false);
                    let _ = window.minimize();
                }
            }
            "drag" => {
                if PC_WINDOWED.load(Ordering::SeqCst) {
                    let _ = window.start_dragging();
                }
            }
            _ => {}
        }
    }
    #[cfg(target_os = "android")]
    {
        let _ = (window, mode);
    }
    Ok(())
}

#[tauri::command]
async fn mpv_set_track(track_type: String, id: i64) -> Result<(), String> {
    let prop = if track_type == "audio" { "aid" } else { "sid" };
    send_mpv_ipc(json!({ "command": ["set_property", prop, id] })).await?;
    Ok(())
}

#[tauri::command]
async fn mpv_close_player(window: Window) -> Result<(), String> {
    stop_mpv_player();
    set_osd_window_mode(&window, false);
    Ok(())
}

#[tauri::command]
async fn cancel_episode_load(window: Window) -> Result<(), String> {
    crate::player::proxy::cancel_active_proxy();
    crate::subtitles::ai_translator::cancel_active_translations();
    stop_mpv_player();
    set_osd_window_mode(&window, false);
    Ok(())
}

/// ¿Se imprimen los mensajes de depuración? (ver `dlog!`)
pub fn debug_log_enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| cfg!(debug_assertions) || std::env::var_os("NEXTANIME_DEBUG").is_some())
}

/// Clientes HTTP ya creados, uno por tiempo de espera. Un `Client` se puede clonar barato y
/// comparte sus conexiones abiertas, así que no hace falta cargar los certificados cada vez.
static HTTP_CLIENTS: std::sync::Mutex<Vec<(u64, reqwest::Client)>> = std::sync::Mutex::new(Vec::new());

pub fn build_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    if let Ok(g) = HTTP_CLIENTS.lock() {
        if let Some((_, c)) = g.iter().find(|(t, _)| *t == timeout_secs) {
            return Ok(c.clone());
        }
    }
    let client = create_http_client(timeout_secs)?;
    if let Ok(mut g) = HTTP_CLIENTS.lock() {
        g.push((timeout_secs, client.clone()));
    }
    Ok(client)
}

fn create_http_client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());

    let tls_config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_no_client_auth();

    reqwest::Client::builder()
        .use_preconfigured_tls(tls_config)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36")
        .build()
        .map_err(|e| format!("Error creando cliente HTTP: {}", e))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let _ = rustls::crypto::ring::default_provider().install_default();
            // Temporada de TVDB por anime (para elegir bien el archivo dentro de los packs)
            season_map::init(app.handle());
            // SubDL (opcional): si existe subdl_api_key.txt en la carpeta de datos, se activa
            if let Ok(dir) = app.path().app_data_dir() {
                if let Ok(key) = std::fs::read_to_string(dir.join("subdl_api_key.txt")) {
                    subtitles::fetcher::set_subdl_key(&key);
                }
                // Claves del usuario (TorBox y Gemini), guardadas desde Ajustes
                keys::init(&dir);
            }
            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed = event {
                stop_mpv_player();
            }
            #[cfg(not(target_os = "android"))]
            {
                if !PC_PLAYER_ACTIVE.load(Ordering::SeqCst) {
                    return;
                }
                let windowed = PC_WINDOWED.load(Ordering::SeqCst);
                match event {
                    // Al mover o redimensionar la ventana, MPV la sigue
                    WindowEvent::Moved(_) | WindowEvent::Resized(_) if windowed => {
                        let w = window.clone();
                        tauri::async_runtime::spawn(async move {
                            sync_mpv_to_window(&w).await;
                        });
                    }
                    // Al volver de minimizar, MPV reaparece junto a la ventana
                    WindowEvent::Focused(true) => {
                        if windowed && !PC_LINKED.load(Ordering::SeqCst) {
                            let _ = window.set_always_on_top(true);
                        }
                        tauri::async_runtime::spawn(async move {
                            let _ = send_mpv_ipc(
                                json!({ "command": ["set_property", "window-minimized", false] }),
                            )
                            .await;
                        });
                    }
                    // En modo ventana, otras aplicaciones pueden taparla
                    WindowEvent::Focused(false)
                        if windowed && !PC_LINKED.load(Ordering::SeqCst) =>
                    {
                        let _ = window.set_always_on_top(false);
                    }
                    _ => {}
                }
            }
            let _ = window;
        })
        .invoke_handler(tauri::generate_handler![
            set_net_profile,
            set_p2p_mode,
            get_api_keys_status,
            set_api_keys,
            get_airing_anime,
            get_today_anime,
            play_anime_episode,
            search_latino_audio_sources,
            play_direct_magnet,
            mpv_status,
            mpv_toggle_pause,
            mpv_seek,
            mpv_seek_relative,
            mpv_set_track,
            mpv_set_speed,
            mpv_set_volume,
            mpv_set_mute,
            pc_player_link,
            pc_player_window,
            mpv_close_player,
            search_anime,
            cancel_episode_load,
            get_catalog_page,
            search_episode_sources,
            play_and_save_source,
            search_subtitle_options,
            apply_subtitle_choice,
            clear_subtitle_choice_cmd,
            ai_translate_subtitle,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            if let tauri::RunEvent::Exit = event {
                p2p::shutdown();
            }
        });
}
/// Desfase entre la numeración de AniList y la de los torrents para entradas que continúan
/// una temporada. Tabla corta y explícita: solo casos confirmados; el resto devuelve 0.
pub(crate) fn torrent_episode_offset(titles: &[String]) -> i32 {
    let has = |needle: &str| titles.iter().any(|t| t.to_lowercase().contains(needle));
    // JoJo Steel Ball Run "2nd & 3rd STAGE": 11 eps de AniList = S06E02..E12
    if has("steel ball run") && has("2nd") {
        return 1;
    }
    0
}

/// Temporada con la que se busca el archivo dentro de un pack. Primero la de TVDB (solo valores
/// >= 1); si el anime no está en la lista, la que se deduce del título ("2nd Season", "II"...).
/// Devuelve también si la temporada es fiable (viene de la lista o del título).
/// Modo película: el frontend envía el formato solo si es película/OVA/especial de 1 episodio.
fn movie_titles_for(media_format: &Option<String>, titles: &[String]) -> Option<Vec<String>> {
    match media_format.as_deref() {
        Some("MOVIE") | Some("OVA") | Some("SPECIAL") => Some(titles.to_vec()),
        _ => None,
    }
}

/// Enlace directo: modo película si `movie_titles` existe; si no, el flujo normal por episodio.
async fn resolve_link_for(
    magnet: &str,
    episode: i32,
    target_season: i32,
    movie_titles: Option<&[String]>,
) -> Result<String, String> {
    if p2p_active() {
        return p2p::resolve(magnet, episode, target_season, movie_titles).await;
    }
    match movie_titles {
        Some(t) => resolve_direct_link_movie(&keys::torbox(), magnet, t).await,
        None => resolve_direct_link(&keys::torbox(), magnet, episode, target_season).await,
    }
}

fn resolve_target_season(anilist_id: i32, titles: &[String]) -> (i32, bool) {
    if let Some(s) = season_map::tvdb_season(anilist_id) {
        return (s, true);
    }
    let s = detect_ordinal_season(titles);
    (s, s != 1)
}

fn detect_ordinal_season(titles: &[String]) -> i32 {
    for t in titles.iter().take(2) {
        let low = t.to_lowercase();
        let tokens: Vec<&str> = low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect();

        for (i, &tok) in tokens.iter().enumerate() {
            match tok {
                "ii" => return 2,
                "iii" => return 3,
                "iv" => return 4,
                _ => {}
            }
            if let Some(num_str) = tok
                .strip_suffix("st")
                .or_else(|| tok.strip_suffix("nd"))
                .or_else(|| tok.strip_suffix("rd"))
                .or_else(|| tok.strip_suffix("th"))
            {
                if let Ok(n) = num_str.parse::<i32>() {
                    if (2..=99).contains(&n) {
                        return n;
                    }
                }
            }
            if (tok == "season" || tok == "s") && i + 1 < tokens.len() {
                if let Ok(n) = tokens[i + 1].parse::<i32>() {
                    if (2..=99).contains(&n) {
                        return n;
                    }
                }
            }
            if let Some(rest) = tok.strip_prefix('s') {
                if !rest.is_empty() && rest.len() <= 3 && rest.chars().all(|c| c.is_ascii_digit()) {
                    if let Ok(n) = rest.parse::<i32>() {
                        if (2..=99).contains(&n) {
                            return n;
                        }
                    }
                }
            }
        }
    }
    1
}
