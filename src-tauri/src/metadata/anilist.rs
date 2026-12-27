use serde::{Deserialize, Serialize};
use serde_json::json;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const SUBDOMAIN: &str = "graphql";
//xd
#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AnimeItem {
    pub id: i32,
    pub title: String,
    pub title_romaji: String,
    pub synonyms: Vec<String>,
    pub cover: String,
    /// Carátula más liviana (para equipos de gama baja); vacía si AniList no la trae
    #[serde(default)]
    pub cover_small: String,
    pub banner: Option<String>,
    pub desc: String,
    pub ep: String,
    pub total_episodes: i32,
    /// Episodios ya emitidos (si sigue al aire) o el total (si ya terminó). 0 = desconocido
    #[serde(default)]
    pub aired_episodes: i32,
    pub genres: Vec<String>,
    pub season_year: Option<i32>,
    /// Formato en AniList: TV, MOVIE, OVA, SPECIAL, ONA... (vacío = desconocido)
    #[serde(default)]
    pub format: String,
    /// Estado en AniList: RELEASING, FINISHED... (vacío = desconocido)
    #[serde(default)]
    pub status: String,
    /// Temporada de emisión para mostrar en las tarjetas ("Otoño 2026"). Solo visual: NO viaja a la búsqueda
    #[serde(default)]
    pub season_text: String,
    /// Nota media de AniList (0-100) para la insignia de la carátula; None si no hay
    #[serde(default)]
    pub score: Option<i32>,
}

#[derive(Deserialize)]
struct GraphQLResponse {
    data: Option<PageData>,
}

#[derive(Deserialize)]
struct PageData {
    #[serde(rename = "Page")]
    page: MediaList,
}

#[derive(Deserialize)]
struct MediaList {
    media: Vec<MediaNode>,
}
#[derive(Deserialize)]
struct AiringGraphQLResponse {
    data: Option<AiringPageData>,
}

#[derive(Deserialize)]
struct AiringPageData {
    #[serde(rename = "Page")]
    page: AiringScheduleList,
}

#[derive(Deserialize)]
struct AiringScheduleList {
    #[serde(rename = "airingSchedules")]
    airing_schedules: Vec<AiringScheduleNode>,
}

#[derive(Deserialize)]
struct AiringScheduleNode {
    media: MediaNode,
}

#[derive(Deserialize)]
struct StartDate {
    year: Option<i32>,
}

#[derive(Deserialize)]
struct MediaNode {
    id: i32,
    title: MediaTitle,
    synonyms: Option<Vec<String>>,
    episodes: Option<i32>,
    format: Option<String>,
    status: Option<String>,
    #[serde(rename = "averageScore")]
    average_score: Option<i32>,
    #[serde(rename = "isAdult")]
    is_adult: Option<bool>,
    genres: Option<Vec<String>>,
    season: Option<String>,
    #[serde(rename = "seasonYear")]
    season_year: Option<i32>,
    #[serde(rename = "startDate")]
    start_date: Option<StartDate>,
    #[serde(rename = "coverImage")]
    cover_image: CoverImage,
    #[serde(rename = "bannerImage")]
    banner_image: Option<String>,
    description: Option<String>,
    #[serde(rename = "nextAiringEpisode")]
    next_airing_episode: Option<NextAiring>,
}

#[derive(Deserialize)]
struct MediaTitle {
    romaji: String,
    english: Option<String>,
}

#[derive(Deserialize)]
struct CoverImage {
    #[serde(rename = "extraLarge")]
    extra_large: Option<String>,
    large: Option<String>,
}

#[derive(Deserialize)]
struct NextAiring {
    episode: i32,
}

/// Campos de cada anime, iguales en todas las consultas. `__FIELDS__` se reemplaza con `with_fields`.
const MEDIA_FIELDS: &str = r#"
                    id
                    title {
                        romaji
                        english
                    }
                    synonyms
                    episodes
                    format
                    status
                    averageScore
                    isAdult
                    genres
                    season
                    seasonYear
                    startDate {
                        year
                    }
                    coverImage {
                        extraLarge
                        large
                    }
                    bannerImage
                    description(asHtml: false)
                    nextAiringEpisode {
                        episode
                    }
"#;

fn with_fields<S: AsRef<str>>(query: S) -> String {
    query.as_ref().replace("__FIELDS__", MEDIA_FIELDS)
}

/// "FALL" + 2026 -> "Otoño 2026". Sin temporada conocida devuelve solo el año; sin nada, vacío.
fn season_label(season: Option<&str>, year: Option<i32>) -> String {
    let name = match season {
        Some("WINTER") => "Invierno",
        Some("SPRING") => "Primavera",
        Some("SUMMER") => "Verano",
        Some("FALL") => "Otoño",
        _ => "",
    };
    match (name.is_empty(), year) {
        (false, Some(y)) => format!("{} {}", name, y),
        (true, Some(y)) => y.to_string(),
        _ => String::new(),
    }
}

// ── Caché en disco de las consultas de AniList ──────────────────────────────
// Un archivo por consulta en `anilist_cache/`. Solo se guardan en emisión, hoy y páginas de catálogo
// (las búsquedas por texto casi nunca se repiten). Si la red falla se sirve la copia vencida.

const TTL_AIRING: u64 = 15 * 60;
const TTL_TODAY: u64 = 5 * 60;
const TTL_CATALOG: u64 = 30 * 60;
/// Una copia vencida se sigue usando si la red falla, hasta este tope
const STALE_MAX: u64 = 7 * 24 * 3600;
const MAX_CACHE_FILES: usize = 40;

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

#[derive(Serialize, Deserialize)]
struct CacheEntry {
    key: String,
    saved_at: u64,
    body: String,
}

/// Fija la carpeta de la caché (se llama una vez al arrancar la app).
pub fn init_cache(app: &tauri::AppHandle) {
    use tauri::Manager;
    if let Ok(dir) = app.path().app_data_dir() {
        let dir = dir.join("anilist_cache");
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

/// FNV-1a: nombre de archivo estable a partir de la clave
fn fnv1a(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn cache_path(key: &str) -> Option<PathBuf> {
    CACHE_DIR
        .get()
        .map(|d| d.join(format!("{:016x}.json", fnv1a(key))))
}

fn cache_read(key: &str) -> Option<CacheEntry> {
    let text = std::fs::read_to_string(cache_path(key)?).ok()?;
    let entry: CacheEntry = serde_json::from_str(&text).ok()?;
    if entry.key == key {
        Some(entry)
    } else {
        None
    }
}

fn cache_write(key: &str, body: &str) {
    let Some(path) = cache_path(key) else {
        return;
    };
    let entry = CacheEntry {
        key: key.to_string(),
        saved_at: now_secs(),
        body: body.to_string(),
    };
    if let Ok(json) = serde_json::to_vec(&entry) {
        let _ = crate::mappings::write_atomic(&path, &json);
    }
    cache_prune();
}

/// Si hay demasiados archivos, borra los más viejos
fn cache_prune() {
    let Some(dir) = CACHE_DIR.get() else {
        return;
    };
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= MAX_CACHE_FILES {
        return;
    }
    files.sort_by_key(|f| f.0);
    let extra = files.len() - MAX_CACHE_FILES;
    for (_, path) in files.into_iter().take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

/// AniList a veces responde 200 con `data: null`; eso no se guarda.
fn response_has_data(text: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .and_then(|v| v.get("data").map(|d| !d.is_null()))
        .unwrap_or(false)
}

/// Como `anilist_request`, pero con caché: copia fresca -> sin red; si no, red; si la red falla
/// y hay una copia vencida (hasta `STALE_MAX`), se usa esa.
async fn anilist_request_cached(
    key: &str,
    ttl_secs: u64,
    body: &serde_json::Value,
) -> Result<String, String> {
    let cached = cache_read(key);
    if let Some(ref e) = cached {
        if now_secs().saturating_sub(e.saved_at) < ttl_secs {
            dlog!("[AniList caché] copia fresca: {}", key);
            return Ok(e.body.clone());
        }
    }
    match anilist_request(body).await {
        Ok(text) => {
            if response_has_data(&text) {
                cache_write(key, &text);
            }
            Ok(text)
        }
        Err(err) => {
            if let Some(e) = cached {
                if now_secs().saturating_sub(e.saved_at) < STALE_MAX {
                    dlog!("[AniList caché] sin red, se usa la copia vencida: {}", key);
                    return Ok(e.body);
                }
            }
            Err(err)
        }
    }
}

/// Envía una consulta GraphQL a AniList con reintentos (hasta 3 intentos).
/// Reintenta ante fallos de red, límite de peticiones (429) y errores 5xx; en TVs con
/// conexión lenta la primera llamada suele fallar y la segunda sale bien.
async fn anilist_request(body: &serde_json::Value) -> Result<String, String> {
    let client = crate::build_http_client(25)?;
    let url = format!("https://{}.anilist.co", SUBDOMAIN);
    let mut last_err = String::new();

    for attempt in 0..3u64 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(800 * attempt)).await;
        }
        match client.post(&url).json(body).send().await {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match resp.text().await {
                        Ok(text) => return Ok(text),
                        Err(e) => {
                            last_err = format!("Error leyendo la respuesta de AniList: {}", e)
                        }
                    }
                } else if status.as_u16() == 429 || status.is_server_error() {
                    last_err = format!("AniList respondió con estado HTTP {}", status.as_u16());
                    if status.as_u16() == 429 {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                } else {
                    return Err(format!(
                        "AniList respondió con estado HTTP {}",
                        status.as_u16()
                    ));
                }
            }
            Err(e) => last_err = format!("Error de red con AniList: {}", e),
        }
        dlog!("[AniList] Intento {} fallido: {}", attempt + 1, last_err);
    }
    Err(last_err)
}

/// Limpia etiquetas HTML residuales de las sinopsis de AniList
fn clean_description(raw: Option<String>) -> String {
    match raw {
        Some(text) if !text.trim().is_empty() => text
            .replace("<br>", " ")
            .replace("<br/>", " ")
            .replace("<i>", "")
            .replace("</i>", "")
            .replace("<b>", "")
            .replace("</b>", "")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        _ => "Sin descripción disponible.".to_string(),
    }
}

pub async fn fetch_airing_anime() -> Result<Vec<AnimeItem>, String> {
    let query = r#"
        query {
            Page(page: 1, perPage: 35) {
                media(status: RELEASING, type: ANIME, sort: POPULARITY_DESC, isAdult: false) {
                    __FIELDS__
                }
            }
        }
    "#;

    let body_text =
        anilist_request_cached("airing", TTL_AIRING, &json!({ "query": with_fields(&query) })).await?;
    let parsed: GraphQLResponse = serde_json::from_str(&body_text)
        .map_err(|e| format!("Error leyendo JSON de AniList: {}", e))?;

    let nodes = parsed.data.map(|d| d.page.media).unwrap_or_default();
    Ok(map_nodes_to_items(nodes, true))
}

/// `keep_year`: si el año de emisión se entrega en `season_year`. Ese campo viaja a la búsqueda de
/// fuentes (año <= 2015 activa el modo clásico), así que catálogo y "hoy" lo dejan vacío como siempre.
fn map_nodes_to_items(nodes: Vec<MediaNode>, keep_year: bool) -> Vec<AnimeItem> {
    nodes
        .into_iter()
        .map(|node| {
            let display_title = node
                .title
                .english
                .clone()
                .unwrap_or_else(|| node.title.romaji.clone());

            let latest_available = match node.next_airing_episode.as_ref() {
                Some(next) if next.episode > 1 => next.episode - 1,
                _ => node.episodes.unwrap_or(1),
            };

            let total_episodes = node
                .episodes
                .unwrap_or(latest_available)
                .max(latest_available);

            // Episodios realmente emitidos: en emisión es (próximo - 1); terminado, el total
            let aired_episodes = match node.next_airing_episode.as_ref() {
                Some(next) => (next.episode - 1).max(0),
                None => node.episodes.unwrap_or(0),
            };

            let ep_text = match node.next_airing_episode {
                Some(next) if next.episode > 1 => {
                    format!("Episodio {}", next.episode - 1)
                }
                _ => format!("{} Episodios", total_episodes),
            };

            let clean_synonyms: Vec<String> = node
                .synonyms
                .unwrap_or_default()
                .into_iter()
                .map(|s| s.trim().to_string())
                .filter(|s| {
                    s.len() >= 3
                        && s.len() <= 65
                        && s.chars()
                            .all(|c| c.is_ascii_graphic() || c.is_ascii_whitespace())
                })
                .collect();

            let label_year = node
                .season_year
                .or_else(|| node.start_date.as_ref().and_then(|d| d.year));
            let season_text = season_label(node.season.as_deref(), label_year);
            let resolved_year = if keep_year { label_year } else { None };

            let cover_small = node.cover_image.large.clone().unwrap_or_default();

            AnimeItem {
                id: node.id,
                title: display_title,
                title_romaji: node.title.romaji,
                synonyms: clean_synonyms,
                cover_small,
                cover: node
                    .cover_image
                    .extra_large
                    .or(node.cover_image.large)
                    .unwrap_or_default(),
                banner: node.banner_image,
                desc: clean_description(node.description),
                ep: ep_text,
                total_episodes,
                aired_episodes,
                genres: node.genres.unwrap_or_default(),
                season_year: resolved_year,
                format: node.format.unwrap_or_default(),
                status: node.status.unwrap_or_default(),
                season_text,
                score: node.average_score.filter(|s| *s > 0),
            }
        })
        .collect()
}

pub async fn search_anime_anilist(search_query: &str) -> Result<Vec<AnimeItem>, String> {
    let trimmed = search_query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let query = r#"
        query ($search: String) {
            Page(page: 1, perPage: 24) {
        media(search: $search, type: ANIME, status_not: NOT_YET_RELEASED, sort: POPULARITY_DESC, isAdult: false) 
 {
                    __FIELDS__
                }
            }
        }
    "#;

    let body_text = anilist_request(&json!({
        "query": with_fields(&query),
        "variables": { "search": trimmed }
    }))
    .await?;
    let parsed: GraphQLResponse = serde_json::from_str(&body_text)
        .map_err(|e| format!("Error leyendo búsqueda de AniList: {}", e))?;

    let nodes = parsed.data.map(|d| d.page.media).unwrap_or_default();
    Ok(map_nodes_to_items(nodes, true))
}
pub async fn fetch_today_airing_anime() -> Result<Vec<AnimeItem>, String> {
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    // Ventana de últimas 24 horas hasta las próximas 6 horas
    let start_window = now_secs - (24 * 3600);
    let end_window = now_secs + (6 * 3600);

    let query = r#"
        query ($start: Int, $end: Int) {
            Page(page: 1, perPage: 30) {
                airingSchedules(airingAt_greater: $start, airingAt_lesser: $end, sort: TIME_DESC) {
                    media {
                        __FIELDS__
                    }
                }
            }
        }
    "#;

    let body_text = anilist_request_cached("today", TTL_TODAY, &json!({
        "query": with_fields(&query),
        "variables": { "start": start_window, "end": end_window }
    }))
    .await?;
    let parsed: AiringGraphQLResponse = serde_json::from_str(&body_text)
        .map_err(|e| format!("Error leyendo JSON de hoy: {}", e))?;

    let schedules = parsed
        .data
        .map(|d| d.page.airing_schedules)
        .unwrap_or_default();

    let mut seen_ids = std::collections::HashSet::new();
    let mut today_nodes = Vec::new();
    for s in schedules {
        if seen_ids.insert(s.media.id) {
            today_nodes.push(s.media);
        }
    }

    Ok(map_nodes_to_items(today_nodes, false))
}
pub async fn fetch_catalog_page(
    page: i32,
    per_page: i32,
    genre: String,
    sort: String,
    year: Option<String>,
    format: Option<String>,
) -> Result<Vec<AnimeItem>, String> {
    let sort_enum = match sort.as_str() {
        "TITLE" => "TITLE_ROMAJI",
        "SCORE" => "SCORE_DESC",
        "TRENDING" => "TRENDING_DESC",
        "NEWEST" => "START_DATE_DESC",
        _ => "POPULARITY_DESC",
    };

    let is_gore = genre.eq_ignore_ascii_case("Gore");
    let has_genre = !genre.is_empty() && genre != "ALL" && !is_gore;

    let mut var_defs = vec!["$page: Int", "$perPage: Int"];
    let mut media_args = vec![
        "type: ANIME".to_string(),
        "status_not: NOT_YET_RELEASED".to_string(),
        "isAdult: false".to_string(),
        format!("sort: [{}]", sort_enum),
    ];
    let mut vars_obj = json!({
        "page": page.max(1),
        "perPage": per_page.clamp(10, 50),
    });

    if has_genre {
        var_defs.push("$genre: String");
        media_args.push("genre: $genre".to_string());
        vars_obj["genre"] = json!(genre);
    } else if is_gore {
        var_defs.push("$tag: String");
        media_args.push("tag: $tag".to_string());
        vars_obj["tag"] = json!("Gore");
    }

    if let Some(ref y) = year {
        let y_clean = y.trim();
        if y_clean == "RELEASING" {
            media_args.push("status: RELEASING".to_string());
        } else if y_clean == "CLASSICS" {
            media_args.push("startDate_lesser: 20200000".to_string());
        } else if y_clean == "2020_2022" {
            media_args.push("startDate_greater: 20200000".to_string());
            media_args.push("startDate_lesser: 20230000".to_string());
        } else if let Ok(year_num) = y_clean.parse::<i32>() {
            var_defs.push("$seasonYear: Int");
            media_args.push("seasonYear: $seasonYear".to_string());
            vars_obj["seasonYear"] = json!(year_num);
        }
    }

    if let Some(ref fmt) = format {
        match fmt.trim() {
            "TV" => media_args.push("format: TV".to_string()),
            "MOVIE" => media_args.push("format: MOVIE".to_string()),
            "OVA" => media_args.push("format_in: [OVA, SPECIAL, ONA]".to_string()),
            _ => {}
        }
    }

    let query = format!(
        r#"
        query ({vars}) {{
            Page(page: $page, perPage: $perPage) {{
                media({args}) {{
                    __FIELDS__
                }}
            }}
        }}
        "#,
        vars = var_defs.join(", "),
        args = media_args.join(", "),
    );

    let cache_key = format!(
        "catalog:{}:{}:{}:{}:{}:{}",
        page,
        per_page,
        genre,
        sort,
        year.as_deref().unwrap_or(""),
        format.as_deref().unwrap_or("")
    );
    let body_text = anilist_request_cached(&cache_key, TTL_CATALOG, &json!({
        "query": with_fields(&query),
        "variables": vars_obj
    }))
    .await?;
    let parsed: GraphQLResponse = serde_json::from_str(&body_text)
        .map_err(|e| format!("Error leyendo JSON del catálogo: {}", e))?;

    let nodes = parsed.data.map(|d| d.page.media).unwrap_or_default();
    Ok(map_nodes_to_items(nodes, false))
}

// ── Ficha del anime ─────────────────────────────────────────────────────────

const TTL_DETAIL: u64 = 60 * 60;

/// Datos extra para la ficha. Todo es opcional: AniList puede no traer alguno.
#[derive(Debug, Serialize, Deserialize, Clone, Default)]
pub struct AnimeDetail {
    /// Nota de 0 a 100 (`averageScore` de AniList)
    pub score: Option<i32>,
    pub studio: String,
    /// Minutos por episodio
    pub duration: Option<i32>,
    /// Próxima emisión según AniList (segundos Unix). AniList puede ir atrasado.
    pub airing_at: Option<i64>,
    pub next_episode: Option<i32>,
    pub popularity_rank: Option<i32>,
    /// Temporada del ranking de popularidad, p. ej. "Otoño 2026"
    pub popularity_season: String,
    /// Miniatura y título por episodio (solo los que AniList trae con número reconocible)
    #[serde(default)]
    pub episodes: Vec<EpisodeThumb>,
    /// Precuelas, secuelas, spin-offs... (solo anime, sin adultos), listos para abrir su ficha
    #[serde(default)]
    pub related: Vec<RelatedItem>,
    /// Recomendaciones de AniList, de más a menos votada
    #[serde(default)]
    pub recommended: Vec<AnimeItem>,
    /// Personajes principales y secundarios (con foto), para mostrar en la ficha
    #[serde(default)]
    pub characters: Vec<CharacterInfo>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq)]
pub struct CharacterInfo {
    pub name: String,
    pub image: String,
    /// "Principal" o "Secundario"
    pub role: String,
}

#[derive(Deserialize)]
struct CharConn {
    edges: Option<Vec<CharEdge>>,
}

#[derive(Deserialize)]
struct CharEdge {
    role: Option<String>,
    node: Option<CharNode>,
}

#[derive(Deserialize)]
struct CharNode {
    name: Option<CharName>,
    image: Option<CharImage>,
}

#[derive(Deserialize)]
struct CharName {
    #[serde(rename = "userPreferred")]
    user_preferred: Option<String>,
}

#[derive(Deserialize)]
struct CharImage {
    medium: Option<String>,
}

const MAX_CHARACTERS: usize = 10;

fn build_characters(conn: Option<CharConn>) -> Vec<CharacterInfo> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for e in conn.and_then(|c| c.edges).unwrap_or_default() {
        if out.len() >= MAX_CHARACTERS {
            break;
        }
        let role = match e.role.as_deref() {
            Some("MAIN") => "Principal",
            Some("SUPPORTING") => "Secundario",
            _ => continue,
        };
        let Some(node) = e.node else { continue };
        let name = node.name.and_then(|n| n.user_preferred).unwrap_or_default().trim().to_string();
        let image = node.image.and_then(|i| i.medium).unwrap_or_default();
        if name.is_empty() || image.trim().is_empty() || !seen.insert(name.clone()) {
            continue;
        }
        out.push(CharacterInfo { name, image, role: role.to_string() });
    }
    out
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct RelatedItem {
    /// Etiqueta en español: "Precuela", "Secuela"...
    pub label: String,
    pub anime: AnimeItem,
}

#[derive(Deserialize)]
struct RelationConn {
    edges: Option<Vec<RelationEdge>>,
}

#[derive(Deserialize)]
struct RelationEdge {
    #[serde(rename = "relationType")]
    relation_type: Option<String>,
    // Se lee suelto (Value) para que un nodo raro no tire abajo toda la ficha
    node: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RecConn {
    nodes: Option<Vec<RecNode>>,
}

#[derive(Deserialize)]
struct RecNode {
    rating: Option<i32>,
    #[serde(rename = "mediaRecommendation")]
    media: Option<serde_json::Value>,
}

const MAX_EXTRA: usize = 12;

/// None = no se muestra (adaptaciones de manga, personajes compartidos, etc.)
fn relation_label(kind: &str) -> Option<&'static str> {
    match kind {
        "PREQUEL" => Some("Precuela"),
        "SEQUEL" => Some("Secuela"),
        "SIDE_STORY" => Some("Historia paralela"),
        "SPIN_OFF" => Some("Spin-off"),
        "PARENT" => Some("Historia original"),
        "ALTERNATIVE" => Some("Versión alternativa"),
        "SUMMARY" => Some("Resumen"),
        "COMPILATION" => Some("Recopilación"),
        "OTHER" => Some("Relacionado"),
        _ => None,
    }
}

fn relation_rank(kind: &str) -> u8 {
    match kind {
        "PREQUEL" => 0,
        "SEQUEL" => 1,
        _ => 2,
    }
}

fn usable_node(v: serde_json::Value, self_id: i32) -> Option<MediaNode> {
    let n: MediaNode = serde_json::from_value(v).ok()?;
    let not_anime = matches!(n.format.as_deref(), Some("MANGA") | Some("NOVEL") | Some("ONE_SHOT"));
    if n.id == self_id || not_anime || n.is_adult == Some(true) {
        return None;
    }
    Some(n)
}

fn node_to_item(n: MediaNode) -> Option<AnimeItem> {
    // false: igual que el Catálogo, el año de la temporada NO viaja a la búsqueda
    map_nodes_to_items(vec![n], false).pop()
}

fn build_related(conn: Option<RelationConn>, self_id: i32) -> Vec<RelatedItem> {
    let mut found: Vec<(u8, String, MediaNode)> = Vec::new();
    for edge in conn.and_then(|c| c.edges).unwrap_or_default() {
        let kind = edge.relation_type.unwrap_or_default();
        if relation_label(&kind).is_none() {
            continue;
        }
        if let Some(n) = edge.node.and_then(|v| usable_node(v, self_id)) {
            found.push((relation_rank(&kind), kind, n));
        }
    }
    found.sort_by_key(|f| f.0);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (_, kind, n) in found {
        if out.len() >= MAX_EXTRA {
            break;
        }
        if !seen.insert(n.id) {
            continue;
        }
        let label = relation_label(&kind).unwrap_or("Relacionado").to_string();
        if let Some(anime) = node_to_item(n) {
            out.push(RelatedItem { label, anime });
        }
    }
    out
}

fn build_recommended(conn: Option<RecConn>, self_id: i32) -> Vec<AnimeItem> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for r in conn.and_then(|c| c.nodes).unwrap_or_default() {
        if out.len() >= MAX_EXTRA {
            break;
        }
        if r.rating.unwrap_or(0) <= 0 {
            continue;
        }
        if let Some(n) = r.media.and_then(|v| usable_node(v, self_id)) {
            if seen.insert(n.id) {
                if let Some(a) = node_to_item(n) {
                    out.push(a);
                }
            }
        }
    }
    out
}

#[derive(Debug, Serialize, Deserialize, Clone, Default, PartialEq)]
pub struct EpisodeThumb {
    pub number: i32,
    pub title: String,
    pub thumbnail: String,
}

#[derive(Deserialize)]
struct StreamingEp {
    title: Option<String>,
    thumbnail: Option<String>,
}

/// "Episode 3 - Nombre" / "EP 5: Nombre" / "7. Nombre" -> (número, nombre). Sin número claro: None.
fn parse_episode_title(raw: &str) -> Option<(i32, String)> {
    let s = raw.trim();
    let mut rest = None;
    for prefix in ["episode ", "ep. ", "ep "] {
        if let Some(head) = s.get(..prefix.len()) {
            if head.eq_ignore_ascii_case(prefix) {
                rest = Some((&s[prefix.len()..], false));
                break;
            }
        }
    }
    let (rest, needs_sep) = rest.unwrap_or((s, true));
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() || digits.len() > 4 {
        return None;
    }
    let number: i32 = digits.parse().ok()?;
    if number == 0 {
        return None;
    }
    let after = &rest[digits.len()..];
    let mut chars = after.chars();
    match chars.next() {
        None => return if needs_sep { None } else { Some((number, String::new())) },
        Some(c) if c.is_alphanumeric() => return None,
        // "3.5" es otro episodio (recopilatorio), no el 3
        Some('.') if chars.next().map_or(false, |n| n.is_ascii_digit()) => return None,
        Some(_) => {}
    }
    if needs_sep && !after.trim_start().starts_with(|c: char| "-–—:.".contains(c)) {
        return None;
    }
    let name = after
        .trim_start_matches(|c: char| c.is_whitespace() || "-–—:.".contains(c))
        .trim()
        .to_string();
    if needs_sep && name.is_empty() {
        return None;
    }
    Some((number, name))
}

fn build_episode_thumbs(list: Vec<StreamingEp>) -> Vec<EpisodeThumb> {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<EpisodeThumb> = Vec::new();
    // AniList a veces junta en una ficha los episodios de varias temporadas: el mismo número
    // aparece dos veces con fotos distintas. En ese caso la lista no es confiable.
    let mut mixed = false;
    for e in list {
        let thumb = e.thumbnail.unwrap_or_default();
        if thumb.trim().is_empty() {
            continue;
        }
        if let Some((number, title)) = e.title.as_deref().and_then(parse_episode_title) {
            if seen.insert(number) {
                out.push(EpisodeThumb { number, title, thumbnail: thumb });
            } else if out.iter().any(|x| x.number == number && x.thumbnail != thumb) {
                mixed = true;
            }
        }
    }
    if mixed {
        // Mejor sin fotos (la ficha pide el respaldo de Kitsu) que con las de otra temporada
        return Vec::new();
    }
    // Una misma foto en 3 o más episodios es una imagen de relleno, no del episodio
    let mut uses: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for e in &out {
        *uses.entry(e.thumbnail.clone()).or_insert(0) += 1;
    }
    out.retain(|e| uses.get(&e.thumbnail).copied().unwrap_or(0) < 3);
    out.sort_by_key(|e| e.number);
    out
}

#[derive(Deserialize)]
struct DetailResponse {
    data: Option<DetailData>,
}

#[derive(Deserialize)]
struct DetailData {
    #[serde(rename = "Media")]
    media: Option<DetailMedia>,
}

#[derive(Deserialize)]
struct DetailMedia {
    #[serde(rename = "averageScore")]
    average_score: Option<i32>,
    duration: Option<i32>,
    studios: Option<StudioConn>,
    #[serde(rename = "nextAiringEpisode")]
    next_airing_episode: Option<NextAiringFull>,
    rankings: Option<Vec<RankingNode>>,
    #[serde(rename = "streamingEpisodes")]
    streaming_episodes: Option<Vec<StreamingEp>>,
    relations: Option<RelationConn>,
    recommendations: Option<RecConn>,
    characters: Option<CharConn>,
}

#[derive(Deserialize)]
struct StudioConn {
    nodes: Option<Vec<StudioNode>>,
}

#[derive(Deserialize)]
struct StudioNode {
    name: Option<String>,
}

#[derive(Deserialize)]
struct NextAiringFull {
    #[serde(rename = "airingAt")]
    airing_at: Option<i64>,
    episode: Option<i32>,
}

#[derive(Deserialize)]
struct RankingNode {
    rank: Option<i32>,
    #[serde(rename = "type")]
    kind: Option<String>,
    season: Option<String>,
    year: Option<i32>,
}

fn build_detail(m: DetailMedia, self_id: i32) -> AnimeDetail {
    let studio = m
        .studios
        .and_then(|s| s.nodes)
        .and_then(|n| n.into_iter().find_map(|s| s.name))
        .unwrap_or_default();
    let (airing_at, next_episode) = match m.next_airing_episode {
        Some(n) => (n.airing_at, n.episode),
        None => (None, None),
    };
    let popular = m.rankings.unwrap_or_default().into_iter().find(|r| {
        r.kind.as_deref() == Some("POPULAR") && r.season.is_some() && r.year.is_some()
    });
    let (popularity_rank, popularity_season) = match popular {
        Some(r) => (r.rank, season_label(r.season.as_deref(), r.year)),
        None => (None, String::new()),
    };
    AnimeDetail {
        score: m.average_score,
        studio,
        duration: m.duration,
        airing_at,
        next_episode,
        popularity_rank,
        popularity_season,
        episodes: build_episode_thumbs(m.streaming_episodes.unwrap_or_default()),
        related: build_related(m.relations, self_id),
        recommended: build_recommended(m.recommendations, self_id),
        characters: build_characters(m.characters),
    }
}

pub async fn fetch_anime_detail(id: i32) -> Result<AnimeDetail, String> {
    if id <= 0 {
        return Ok(AnimeDetail::default());
    }
    let query = r#"
        query ($id: Int) {
            Media(id: $id, type: ANIME) {
                averageScore
                duration
                studios(isMain: true) {
                    nodes {
                        name
                    }
                }
                nextAiringEpisode {
                    airingAt
                    episode
                }
                rankings {
                    rank
                    type
                    season
                    year
                }
                streamingEpisodes {
                    title
                    thumbnail
                }
                relations {
                    edges {
                        relationType(version: 2)
                        node {
                            __FIELDS__
                        }
                    }
                }
                characters(sort: [ROLE, RELEVANCE], perPage: 10) {
                    edges {
                        role
                        node {
                            name {
                                userPreferred
                            }
                            image {
                                medium
                            }
                        }
                    }
                }
                recommendations(sort: RATING_DESC, perPage: 12) {
                    nodes {
                        rating
                        mediaRecommendation {
                            __FIELDS__
                        }
                    }
                }
            }
        }
    "#;
    let key = format!("detail4:{}", id);
    let query = with_fields(query);
    let body_text = anilist_request_cached(
        &key,
        TTL_DETAIL,
        &json!({ "query": query, "variables": { "id": id } }),
    )
    .await?;
    let parsed: DetailResponse = serde_json::from_str(&body_text)
        .map_err(|e| format!("Error leyendo la ficha de AniList: {}", e))?;
    Ok(parsed
        .data
        .and_then(|d| d.media)
        .map(|m| build_detail(m, id))
        .unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(next: Option<i32>) -> MediaNode {
        serde_json::from_value(json!({
            "id": 1, "title": {"romaji": "X", "english": null}, "synonyms": null,
            "episodes": 12, "format": "TV", "status": "RELEASING", "genres": ["Action"],
            "season": "FALL", "seasonYear": 2026, "startDate": {"year": 2026},
            "coverImage": {"extraLarge": "u", "large": "u"}, "bannerImage": null,
            "description": null,
            "nextAiringEpisode": next.map(|e| json!({"episode": e}))
        }))
        .unwrap()
    }

    #[test]
    fn season_label_cases() {
        assert_eq!(season_label(Some("FALL"), Some(2026)), "Otoño 2026");
        assert_eq!(season_label(Some("WINTER"), Some(2023)), "Invierno 2023");
        assert_eq!(season_label(None, Some(2020)), "2020");
        assert_eq!(season_label(Some("FALL"), None), "");
    }

    #[test]
    fn only_responses_with_data_are_cached() {
        assert!(response_has_data(r#"{"data":{"Page":{"media":[]}}}"#));
        assert!(!response_has_data(r#"{"data":null,"errors":[{"message":"x"}]}"#));
        assert!(!response_has_data("no es json"));
    }

    #[test]
    fn episode_text_keeps_episode_prefix_and_no_sub_claim() {
        let items = map_nodes_to_items(vec![node(Some(8))], true);
        assert_eq!(items[0].ep, "Episodio 7");
        assert_eq!(items[0].aired_episodes, 7);
        let done = map_nodes_to_items(vec![node(None)], true);
        assert_eq!(done[0].ep, "12 Episodios");
    }

    #[test]
    fn season_year_only_travels_when_asked() {
        let with = map_nodes_to_items(vec![node(Some(8))], true);
        let without = map_nodes_to_items(vec![node(Some(8))], false);
        assert_eq!(with[0].season_year, Some(2026));
        assert_eq!(without[0].season_year, None);
        assert_eq!(without[0].season_text, "Otoño 2026");
    }

    #[test]
    fn cache_roundtrip_and_key_check() {
        let dir = std::env::temp_dir().join(format!("nextanime_anilist_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let _ = CACHE_DIR.set(dir.clone());
        // si otro test fijó otra carpeta, se usa esa
        cache_write("airing-test", "{\"data\":{}}");
        let e = cache_read("airing-test").expect("debe leerse lo guardado");
        assert_eq!(e.body, "{\"data\":{}}");
        assert!(cache_read("otra-clave").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn card_score_present_only_when_anilist_has_it() {
        let node = |score: serde_json::Value| -> MediaNode {
            serde_json::from_value(json!({
                "id": 1, "title": {"romaji": "A", "english": "A"}, "synonyms": [],
                "episodes": 12, "format": "TV", "status": "FINISHED", "genres": [],
                "averageScore": score,
                "coverImage": {"extraLarge": "x", "large": "y"}
            }))
            .unwrap()
        };
        let items = map_nodes_to_items(vec![node(json!(81)), node(json!(null)), node(json!(0))], false);
        assert_eq!(items[0].score, Some(81));
        assert_eq!(items[1].score, None);
        assert_eq!(items[2].score, None);
    }

    #[test]
    fn episode_titles_are_matched_by_number() {
        assert_eq!(parse_episode_title("Episode 3 - The Hero"), Some((3, "The Hero".to_string())));
        assert_eq!(parse_episode_title("Episode 12"), Some((12, String::new())));
        assert_eq!(parse_episode_title("EP 5: Foo"), Some((5, "Foo".to_string())));
        assert_eq!(parse_episode_title("7. Bar"), Some((7, "Bar".to_string())));
        assert_eq!(parse_episode_title("Episode 3.5 - Recap"), None);
        assert_eq!(parse_episode_title("Special Feature"), None);
        assert_eq!(parse_episode_title("Opening"), None);
        assert_eq!(parse_episode_title("86 Eighty Six"), None);
        assert_eq!(parse_episode_title("Episode 0 - Prologue"), None);
    }

    #[test]
    fn episode_thumbs_skip_missing_photo_and_duplicates() {
        let list = vec![
            StreamingEp { title: Some("Episode 2 - B".into()), thumbnail: Some("b".into()) },
            StreamingEp { title: Some("Episode 1 - A".into()), thumbnail: Some("a".into()) },
            StreamingEp { title: Some("Episode 2 - B otra vez".into()), thumbnail: Some("b".into()) },
            StreamingEp { title: Some("Episode 3 - C".into()), thumbnail: None },
            StreamingEp { title: Some("Trailer".into()), thumbnail: Some("t".into()) },
        ];
        let out = build_episode_thumbs(list);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0], EpisodeThumb { number: 1, title: "A".into(), thumbnail: "a".into() });
        assert_eq!(out[1].number, 2);
        assert_eq!(out[1].thumbnail, "b");
    }

    #[test]
    fn episode_thumbs_mixed_seasons_are_discarded() {
        // Mismo número con fotos distintas = dos temporadas mezcladas: no se usa nada
        let list = vec![
            StreamingEp { title: Some("Episode 1 - A".into()), thumbnail: Some("a1".into()) },
            StreamingEp { title: Some("Episode 2 - B".into()), thumbnail: Some("b1".into()) },
            StreamingEp { title: Some("Episode 1 - Otra".into()), thumbnail: Some("a2".into()) },
        ];
        assert!(build_episode_thumbs(list).is_empty());
    }

    #[test]
    fn episode_thumbs_repeated_photo_is_dropped() {
        let list = vec![
            StreamingEp { title: Some("Episode 1 - A".into()), thumbnail: Some("x".into()) },
            StreamingEp { title: Some("Episode 2 - B".into()), thumbnail: Some("x".into()) },
            StreamingEp { title: Some("Episode 3 - C".into()), thumbnail: Some("x".into()) },
            StreamingEp { title: Some("Episode 4 - D".into()), thumbnail: Some("d".into()) },
        ];
        let out = build_episode_thumbs(list);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].number, 4);
    }

    fn node_json(id: i32, format: &str, adult: bool) -> serde_json::Value {
        json!({"id": id, "title": {"romaji": format!("T{}", id), "english": null},
               "coverImage": {"extraLarge": "x", "large": "y"}, "format": format, "isAdult": adult})
    }

    #[test]
    fn related_filters_orders_and_labels() {
        let conn: RelationConn = serde_json::from_value(json!({"edges": [
            {"relationType": "SPIN_OFF", "node": node_json(5, "TV", false)},
            {"relationType": "SEQUEL", "node": node_json(3, "TV", false)},
            {"relationType": "ADAPTATION", "node": node_json(9, "MANGA", false)},
            {"relationType": "SIDE_STORY", "node": node_json(8, "NOVEL", false)},
            {"relationType": "PREQUEL", "node": node_json(2, "TV", false)},
            {"relationType": "SEQUEL", "node": node_json(6, "TV", true)},
            {"relationType": "OTHER", "node": node_json(1, "TV", false)},
            {"relationType": "SEQUEL", "node": node_json(3, "TV", false)},
            {"relationType": "SEQUEL", "node": {"id": "roto"}},
            {"relationType": "CHARACTER", "node": node_json(7, "TV", false)}
        ]})).unwrap();
        let out = build_related(Some(conn), 1);
        let got: Vec<(String, i32)> = out.iter().map(|r| (r.label.clone(), r.anime.id)).collect();
        assert_eq!(
            got,
            vec![
                ("Precuela".to_string(), 2),
                ("Secuela".to_string(), 3),
                ("Spin-off".to_string(), 5)
            ]
        );
    }

    #[test]
    fn recommended_skips_bad_ratings_adults_self_and_duplicates() {
        let conn: RecConn = serde_json::from_value(json!({"nodes": [
            {"rating": 50, "mediaRecommendation": node_json(2, "TV", false)},
            {"rating": -3, "mediaRecommendation": node_json(3, "TV", false)},
            {"rating": 40, "mediaRecommendation": node_json(2, "TV", false)},
            {"rating": 30, "mediaRecommendation": node_json(4, "TV", true)},
            {"rating": 20, "mediaRecommendation": node_json(1, "TV", false)},
            {"rating": 10, "mediaRecommendation": null},
            {"rating": 5, "mediaRecommendation": node_json(6, "MOVIE", false)}
        ]})).unwrap();
        let out = build_recommended(Some(conn), 1);
        let ids: Vec<i32> = out.iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![2, 6]);
    }

    #[test]
    fn characters_need_name_photo_and_known_role() {
        let conn: CharConn = serde_json::from_value(json!({"edges": [
            {"role": "MAIN", "node": {"name": {"userPreferred": "Rimuru"}, "image": {"medium": "r.png"}}},
            {"role": "SUPPORTING", "node": {"name": {"userPreferred": "Shuna"}, "image": {"medium": "s.png"}}},
            {"role": "BACKGROUND", "node": {"name": {"userPreferred": "Extra"}, "image": {"medium": "e.png"}}},
            {"role": "MAIN", "node": {"name": {"userPreferred": "SinFoto"}, "image": {"medium": null}}},
            {"role": "MAIN", "node": {"name": {"userPreferred": "  "}, "image": {"medium": "x.png"}}},
            {"role": "SUPPORTING", "node": {"name": {"userPreferred": "Rimuru"}, "image": {"medium": "r2.png"}}},
            {"role": "MAIN", "node": null}
        ]})).unwrap();
        let out = build_characters(Some(conn));
        assert_eq!(
            out,
            vec![
                CharacterInfo { name: "Rimuru".into(), image: "r.png".into(), role: "Principal".into() },
                CharacterInfo { name: "Shuna".into(), image: "s.png".into(), role: "Secundario".into() },
            ]
        );
    }

    #[test]
    fn detail_full_response() {
        let v: DetailResponse = serde_json::from_value(json!({"data": {"Media": {
            "averageScore": 77, "duration": 23,
            "studios": {"nodes": [{"name": "Studio X"}]},
            "nextAiringEpisode": {"airingAt": 1900000000, "episode": 12},
            "rankings": [
                {"rank": 5, "type": "RATED", "season": null, "year": null},
                {"rank": 3, "type": "POPULAR", "season": "FALL", "year": 2026}
            ]
        }}}))
        .unwrap();
        let d = build_detail(v.data.unwrap().media.unwrap(), 1);
        assert_eq!(d.score, Some(77));
        assert_eq!(d.studio, "Studio X");
        assert_eq!(d.duration, Some(23));
        assert_eq!(d.airing_at, Some(1900000000));
        assert_eq!(d.next_episode, Some(12));
        assert_eq!(d.popularity_rank, Some(3));
        assert_eq!(d.popularity_season, "Otoño 2026");
    }

    #[test]
    fn detail_empty_response_is_all_empty() {
        let v: DetailResponse = serde_json::from_value(json!({"data": {"Media": {
            "averageScore": null, "duration": null, "studios": {"nodes": []},
            "nextAiringEpisode": null, "rankings": []
        }}}))
        .unwrap();
        let d = build_detail(v.data.unwrap().media.unwrap(), 1);
        assert_eq!(d.score, None);
        assert_eq!(d.studio, "");
        assert_eq!(d.airing_at, None);
        assert_eq!(d.popularity_rank, None);
        assert_eq!(d.popularity_season, "");
    }
}
