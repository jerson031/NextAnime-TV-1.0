//! Selector de subtítulos: buscar opciones, aplicar la elegida, traducir con IA y olvidar la elección.

use crate::mappings::{clear_subtitle_choice, load_last_play, save_subtitle_choice, SavedSubtitleChoice};
use crate::subtitles;
use serde_json::json;
use tauri::{AppHandle, Manager, Window};

use crate::build_search_titles;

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
pub async fn search_subtitle_options(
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
pub async fn apply_subtitle_choice(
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
        let _ = crate::player::mpv::send_mpv_ipc(json!({
            "command": ["sub-add", kept.replace('\\', "/"), "select", option.label]
        }))
        .await;
    }
    Ok(())
}

/// Traduce con IA (inglés -> español) el subtítulo de este episodio y devuelve una opción lista
/// para aplicar con `apply_subtitle_choice`. Emite "ai-sub-progress" {phase, done, total}.
#[tauri::command]
pub async fn ai_translate_subtitle(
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
pub async fn clear_subtitle_choice_cmd(
    app: AppHandle,
    anilist_id: i32,
    episode: i32,
) -> Result<(), String> {
    clear_subtitle_choice(&app, anilist_id, episode)
}
