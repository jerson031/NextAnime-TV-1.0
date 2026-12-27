//! Temporada de TVDB por entrada de AniList (datos de Fribb/anime-lists).
//!
//! Los torrents numeran las temporadas como TVDB (en Jojo: S02 = Stardust, S03 = Diamond),
//! no como AniList (cada arco es una entrada que empieza en 1). Esta lista da la temporada
//! correcta para elegir el archivo dentro de un pack. Solo se guardan valores >= 1: la
//! temporada 0 son especiales/películas y las series con numeración absoluta no traen dato.
//! Se baja en segundo plano y se guarda en la carpeta de datos; si falla, no pasa nada: la
//! app sigue con la temporada deducida del título.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{OnceLock, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

const FRIBB_URL: &str =
    "https://raw.githubusercontent.com/Fribb/anime-lists/master/anime-list-full.json";
const CACHE_FILE: &str = "tvdb_seasons.json";
const MAX_AGE_SECS: u64 = 7 * 24 * 3600;
/// Si la lista bajada trae menos entradas que esto se considera dañada y no se guarda
const MIN_ENTRIES: usize = 500;

static MAP: OnceLock<RwLock<HashMap<i32, i32>>> = OnceLock::new();

fn store() -> &'static RwLock<HashMap<i32, i32>> {
    MAP.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Solo los dos campos que se usan; el resto de cada entrada se ignora sin reservar memoria.
/// Se dejan como `Value` para mantener la tolerancia de siempre ante tipos inesperados.
#[derive(Deserialize)]
struct FribbEntry {
    #[serde(default)]
    anilist_id: Option<Value>,
    #[serde(default)]
    season: Option<Value>,
}

#[derive(Serialize, Deserialize)]
struct CacheFile {
    saved_at: u64,
    seasons: HashMap<i32, i32>,
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Temporada de TVDB (>= 1) de una entrada de AniList; None si no se conoce.
pub fn tvdb_season(anilist_id: i32) -> Option<i32> {
    let guard = store().read().ok()?;
    guard.get(&anilist_id).copied().filter(|s| *s >= 1)
}

/// Carga lo guardado y, si falta o tiene más de una semana, lo renueva en segundo plano.
pub fn init(app: &AppHandle) {
    let Ok(dir) = app.path().app_data_dir() else {
        return;
    };
    let path = dir.join(CACHE_FILE);
    let mut fresh = false;
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(cache) = serde_json::from_str::<CacheFile>(&text) {
            let age = now_secs().saturating_sub(cache.saved_at);
            dlog!(
                "[Temporadas] caché cargada: {} animes ({} h de antigüedad)",
                cache.seasons.len(),
                age / 3600
            );
            fresh = age < MAX_AGE_SECS;
            if let Ok(mut w) = store().write() {
                *w = cache.seasons;
            }
        }
    }
    if !fresh {
        tauri::async_runtime::spawn(refresh(path));
    }
}

async fn refresh(path: PathBuf) {
    let client = match crate::build_http_client(90) {
        Ok(c) => c,
        Err(e) => {
            dlog!("[Temporadas] sin cliente HTTP: {}", e);
            return;
        }
    };
    let resp = match client.get(FRIBB_URL).send().await {
        Ok(r) if r.status().is_success() => r,
        Ok(r) => {
            dlog!("[Temporadas] HTTP {} al bajar la lista", r.status());
            return;
        }
        Err(e) => {
            dlog!("[Temporadas] no se pudo bajar la lista: {}", e);
            return;
        }
    };
    let list: Vec<FribbEntry> = match resp.json().await {
        Ok(v) => v,
        Err(e) => {
            dlog!("[Temporadas] lista ilegible: {}", e);
            return;
        }
    };

    let mut seasons: HashMap<i32, i32> = HashMap::new();
    for entry in &list {
        let (Some(id), Some(season)) = (
            entry.anilist_id.as_ref().and_then(|v| v.as_i64()),
            entry.season.as_ref().and_then(|s| s["tvdb"].as_i64()),
        ) else {
            continue;
        };
        if id > 0 && season >= 1 {
            seasons.insert(id as i32, season as i32);
        }
    }
    if seasons.len() < MIN_ENTRIES {
        dlog!(
            "[Temporadas] lista sospechosa ({} entradas): se descarta",
            seasons.len()
        );
        return;
    }
    dlog!("[Temporadas] lista actualizada: {} animes", seasons.len());

    let cache = CacheFile {
        saved_at: now_secs(),
        seasons: seasons.clone(),
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    match serde_json::to_string(&cache) {
        Ok(json) => {
            if let Err(e) = std::fs::write(&path, json) {
                dlog!("[Temporadas] no se pudo guardar: {}", e);
            }
        }
        Err(e) => dlog!("[Temporadas] no se pudo serializar: {}", e),
    }
    if let Ok(mut w) = store().write() {
        *w = seasons;
    }
}
