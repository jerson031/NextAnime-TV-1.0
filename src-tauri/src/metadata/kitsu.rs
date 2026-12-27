//! Respaldo de fotos y títulos de episodios (Kitsu).
//!
//! AniList solo trae las fotos de los episodios cuando algún servicio de streaming las
//! publicó, así que los animes antiguos (o los recién estrenados) quedan con botones lisos.
//! Cuando AniList no trae fotos, la ficha pide estas a Kitsu. Es solo un respaldo: si Kitsu
//! falla, no responde o no tiene el anime, se devuelve una lista vacía y la pantalla queda
//! exactamente como antes.
//!
//! El anime se encuentra por el ID de AniList (tabla de equivalencias de Kitsu), nunca por
//! nombre, para no mostrar los episodios de otro anime. Las respuestas se guardan en disco.

use super::anilist::EpisodeThumb;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const API: &str = "https://kitsu.io/api/edge";
/// Kitsu entrega como máximo 20 episodios por página
const PAGE: usize = 20;
/// Tope de episodios que se piden (10 páginas) para no abusar de la API en series larguísimas
const MAX_EPISODES: usize = 200;
/// Tiempo máximo de toda la descarga
const TOTAL_TIMEOUT_SECS: u64 = 40;
/// Si Kitsu tiene datos, se renuevan cada 3 días; si no tiene, se vuelve a mirar al día siguiente
const TTL_FOUND: u64 = 3 * 24 * 3600;
const TTL_EMPTY: u64 = 24 * 3600;
/// Una copia vencida solo se usa si no hay red, y hasta esta antigüedad
const STALE_MAX: u64 = 60 * 24 * 3600;

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

#[derive(Serialize, Deserialize)]
struct CacheFile {
    saved_at: u64,
    episodes: Vec<EpisodeThumb>,
}

/// Fija la carpeta de la caché (se llama una vez al arrancar la app).
pub fn init_cache(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Ok(dir) = app.path().app_data_dir() {
        let dir = dir.join("kitsu_cache");
        let _ = std::fs::create_dir_all(&dir);
        let _ = CACHE_DIR.set(dir);
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn cache_path(anilist_id: i32) -> Option<PathBuf> {
    CACHE_DIR.get().map(|d| d.join(format!("ep_{}.json", anilist_id)))
}

fn cache_read(anilist_id: i32) -> Option<CacheFile> {
    let text = std::fs::read_to_string(cache_path(anilist_id)?).ok()?;
    serde_json::from_str(&text).ok()
}

fn cache_write(anilist_id: i32, episodes: &[EpisodeThumb]) {
    let Some(path) = cache_path(anilist_id) else {
        return;
    };
    let file = CacheFile {
        saved_at: now_secs(),
        episodes: episodes.to_vec(),
    };
    if let Ok(json) = serde_json::to_vec(&file) {
        let _ = crate::mappings::write_atomic(&path, &json);
    }
}

/// "Episode 3" / "Episodio 3" sin nombre propio no aporta nada: se deja vacío.
fn clean_title(raw: &str) -> String {
    let t = raw.trim();
    let lower = t.to_lowercase();
    for prefix in ["episode ", "episodio ", "ep. ", "ep "] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                return String::new();
            }
        }
    }
    t.to_string()
}

/// Saca (número, título, foto) de una página de episodios de Kitsu. Todo es tolerante:
/// lo que no tenga número o foto se ignora.
fn parse_episodes(page: &Value) -> Vec<EpisodeThumb> {
    let mut out = Vec::new();
    let Some(list) = page["data"].as_array() else {
        return out;
    };
    for e in list {
        let attrs = &e["attributes"];
        let Some(number) = attrs["number"].as_i64() else {
            continue;
        };
        if number <= 0 || number > 10_000 {
            continue;
        }
        let thumb = attrs["thumbnail"]["original"].as_str().unwrap_or("").trim();
        if !thumb.starts_with("https://") {
            continue;
        }
        let title = attrs["canonicalTitle"]
            .as_str()
            .map(clean_title)
            .unwrap_or_default();
        out.push(EpisodeThumb {
            number: number as i32,
            title,
            thumbnail: thumb.to_string(),
        });
    }
    out
}

async fn get_json(client: &reqwest::Client, url: &str) -> Option<Value> {
    for attempt in 0..2u64 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(800)).await;
        }
        let resp = client
            .get(url)
            .header("Accept", "application/vnd.api+json")
            .send()
            .await;
        match resp {
            Ok(r) if r.status().is_success() => {
                if let Ok(text) = r.text().await {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        return Some(v);
                    }
                }
            }
            Ok(r) => {
                dlog!("[Kitsu] HTTP {} en {}", r.status(), url);
                // Errores del cliente (404...) no mejoran reintentando; el 429 y los 5xx sí
                if r.status().is_client_error() && r.status().as_u16() != 429 {
                    return None;
                }
            }
            Err(e) => dlog!("[Kitsu] sin respuesta: {}", e),
        }
    }
    None
}

/// None = fallo de red (no se guarda nada); Some(vacío) = Kitsu no tiene ese anime/episodios.
async fn download(anilist_id: i32) -> Option<Vec<EpisodeThumb>> {
    let client = crate::build_http_client(15).ok()?;

    // 1) ID de Kitsu a partir del ID de AniList (equivalencias oficiales de Kitsu)
    let url = format!(
        "{}/mappings?filter%5BexternalSite%5D=anilist%2Fanime&filter%5BexternalId%5D={}&include=item&page%5Blimit%5D=1",
        API, anilist_id
    );
    let map = get_json(&client, &url).await?;
    let item = &map["data"][0]["relationships"]["item"]["data"];
    let kitsu_id = match (item["type"].as_str(), item["id"].as_str()) {
        (Some("anime"), Some(id)) if !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()) => {
            id.to_string()
        }
        _ => {
            dlog!("[Kitsu] sin equivalencia para AniList {}", anilist_id);
            return Some(Vec::new());
        }
    };

    // 2) Episodios, de 20 en 20
    let mut seen = std::collections::HashSet::new();
    let mut all: Vec<EpisodeThumb> = Vec::new();
    let mut offset = 0usize;
    loop {
        let url = format!(
            "{}/anime/{}/episodes?sort=number&page%5Blimit%5D={}&page%5Boffset%5D={}",
            API, kitsu_id, PAGE, offset
        );
        let page = get_json(&client, &url).await;
        let Some(page) = page else {
            // Fallo a mitad: si ya hay algo se usa; si no, se considera fallo de red
            if all.is_empty() {
                return None;
            }
            break;
        };
        let got = page["data"].as_array().map(|a| a.len()).unwrap_or(0);
        for ep in parse_episodes(&page) {
            if seen.insert(ep.number) {
                all.push(ep);
            }
        }
        let total = page["meta"]["count"].as_u64().unwrap_or(0) as usize;
        offset += PAGE;
        if got < PAGE || offset >= MAX_EPISODES || (total > 0 && offset >= total) {
            break;
        }
    }
    all.sort_by_key(|e| e.number);
    dlog!("[Kitsu] AniList {} -> Kitsu {}: {} episodios con foto", anilist_id, kitsu_id, all.len());
    Some(all)
}

/// Fotos y títulos de episodios de Kitsu para una entrada de AniList. Lista vacía si no hay.
pub async fn fetch_episode_thumbs(anilist_id: i32) -> Vec<EpisodeThumb> {
    if anilist_id <= 0 {
        return Vec::new();
    }
    let cached = cache_read(anilist_id);
    if let Some(ref c) = cached {
        let ttl = if c.episodes.is_empty() { TTL_EMPTY } else { TTL_FOUND };
        if now_secs().saturating_sub(c.saved_at) < ttl {
            return c.episodes.clone();
        }
    }
    let result = tokio::time::timeout(Duration::from_secs(TOTAL_TIMEOUT_SECS), download(anilist_id)).await;
    match result {
        Ok(Some(eps)) => {
            cache_write(anilist_id, &eps);
            eps
        }
        _ => match cached {
            Some(c) if now_secs().saturating_sub(c.saved_at) < STALE_MAX => c.episodes,
            _ => Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn generic_titles_are_dropped() {
        assert_eq!(clean_title("Episode 12"), "");
        assert_eq!(clean_title("episodio 3"), "");
        assert_eq!(clean_title("  Ep 7 "), "");
        assert_eq!(clean_title("Episode 1: Un comienzo"), "Episode 1: Un comienzo");
        assert_eq!(clean_title("Nana y Nana"), "Nana y Nana");
    }

    #[test]
    fn parses_only_episodes_with_number_and_photo() {
        let page = json!({"data": [
            {"attributes": {"number": 1, "canonicalTitle": "Episode 1", "thumbnail": {"original": "https://x/1.jpg"}}},
            {"attributes": {"number": 2, "canonicalTitle": "El tren", "thumbnail": {"original": "https://x/2.jpg"}}},
            {"attributes": {"number": 3, "canonicalTitle": "Sin foto", "thumbnail": null}},
            {"attributes": {"number": null, "canonicalTitle": "Sin número", "thumbnail": {"original": "https://x/4.jpg"}}},
            {"attributes": {"number": 5, "canonicalTitle": null, "thumbnail": {"original": "http://inseguro/5.jpg"}}}
        ]});
        let out = parse_episodes(&page);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], EpisodeThumb { number: 1, title: String::new(), thumbnail: "https://x/1.jpg".into() });
        assert_eq!(out[1].title, "El tren");
    }

    #[test]
    fn garbage_page_gives_nothing() {
        assert!(parse_episodes(&json!({"oops": 1})).is_empty());
        assert!(parse_episodes(&Value::Null).is_empty());
    }
}
