//! BeatZ-Anime: fuente extra de video por enlace directo (servidor OpenList público).
//!
//! No usa TorBox: lista la carpeta del anime con la API del sitio y arma la URL `/d/...` del
//! episodio, que ExoPlayer / mpv reproducen tal cual (el servidor acepta `Range`).
//!
//! Cortesía con el servidor (piden bajar de uno en uno y pueden bloquear la IP):
//! - solo se consulta cuando hace falta (selector de fuentes o respaldo si TorBox no encuentra),
//! - las peticiones van de una en una (`GATE`) y sus resultados se guardan en memoria 3 horas,
//! - nunca se precarga ni se descarga nada aquí: solo se leen listados JSON pequeños.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const BASE: &str = "https://bz.beatz-anime.net";
const ROOT: &str = "/BeatZ-Anime/Anime";
/// Etiqueta de la fuente en el selector.
pub const SOURCE_NAME: &str = "BeatZ-Anime";
/// Prefijo que se guarda en `magnet` para distinguir un enlace directo de un magnet real.
pub const DIRECT_PREFIX: &str = "beatz:";

const CACHE_TTL: Duration = Duration::from_secs(3 * 60 * 60);
/// Similitud mínima entre el título buscado y el nombre de la carpeta.
const MIN_FOLDER_SCORE: f64 = 0.80;

// ---- PURE START (sin dependencias: se prueba por separado) -----------------------------

/// Minúsculas, solo letras y números; todo lo demás pasa a ser un espacio.
/// `꞉` (U+A789, el "dos puntos" que usa el sitio) y `:` se tratan igual. Los apóstrofes se
/// eliminan sin dejar espacio ("Assassin's" == "Assassins").
fn normalize(s: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for ch in s.chars() {
        if ch == '\'' || ch == '\u{2019}' || ch == '`' {
            continue;
        }
        if ch.is_alphanumeric() {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else {
            pending_space = true;
        }
    }
    out
}

fn roman_to_int(t: &str) -> Option<i32> {
    match t {
        "ii" => Some(2),
        "iii" => Some(3),
        "iv" => Some(4),
        "v" => Some(5),
        "vi" => Some(6),
        "vii" => Some(7),
        "viii" => Some(8),
        _ => None,
    }
}

/// "2nd", "3rd", "4th"... -> número de temporada.
fn ordinal_to_int(t: &str) -> Option<i32> {
    for suf in ["nd", "rd", "th", "st"] {
        if let Some(num) = t.strip_suffix(suf) {
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) {
                return num.parse().ok().filter(|n| (1..=30).contains(n));
            }
        }
    }
    None
}

/// Palabra anterior a un número final que indica que el número NO es una temporada
/// ("Movie 2", "Part 2", "Kaiju No. 8", "Vol 3"...).
const NO_SEASON_BEFORE_NUMBER: &[&str] = &[
    "movie", "ova", "oad", "special", "specials", "part", "cour", "no", "vol", "volume", "episode", "ep",
];

/// Separa un título normalizado en (palabras base, temporada). Sin marca de temporada = 1.
/// Reconoce "2nd Season", "Season 2" y un número romano final ("DanMachi III").
fn base_and_season(norm: &str) -> (Vec<String>, i32) {
    let tokens: Vec<&str> = norm.split_whitespace().collect();
    let mut season = 1;
    let mut keep: Vec<String> = Vec::new();
    let mut i = 0;
    while i < tokens.len() {
        let t = tokens[i];
        if let Some(n) = ordinal_to_int(t) {
            season = n;
            if tokens.get(i + 1) == Some(&"season") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if t == "season" {
            if let Some(n) = tokens.get(i + 1).and_then(|x| x.parse::<i32>().ok()) {
                if (1..=30).contains(&n) {
                    season = n;
                    i += 2;
                    continue;
                }
            }
            i += 1; // "season" suelto: no aporta
            continue;
        }
        if i == tokens.len() - 1 && tokens.len() >= 2 {
            if let Some(n) = roman_to_int(t) {
                season = n;
                i += 1;
                continue;
            }
            // Número suelto al final ("Boku no Hero Academia 4", como lo escribe AniList):
            // es la temporada 4, no una palabra más del título.
            if t.len() <= 2 {
                if let Ok(n) = t.parse::<i32>() {
                    let prev = tokens[i - 1];
                    if (2..=30).contains(&n) && !NO_SEASON_BEFORE_NUMBER.contains(&prev) {
                        season = n;
                        i += 1;
                        continue;
                    }
                }
            }
        }
        if matches!(t, "the" | "tv" | "anime") {
            i += 1;
            continue;
        }
        keep.push(t.to_string());
        i += 1;
    }
    (keep, season)
}

/// Palabras que cambian por completo de qué se trata: una película no es la serie.
fn kind_markers(base: &[String]) -> Vec<&'static str> {
    let mut out = Vec::new();
    for m in ["movie", "ova", "oad", "special", "specials"] {
        if base.iter().any(|t| t == m) {
            out.push(m);
        }
    }
    out
}

/// Similitud 0.0..=1.0 entre dos títulos. Si la temporada o el tipo (película/OVA) difiere, es 0.
fn title_similarity(a: &str, b: &str) -> f64 {
    let (ba, sa) = base_and_season(&normalize(a));
    let (bb, sb) = base_and_season(&normalize(b));
    if ba.is_empty() || bb.is_empty() || sa != sb {
        return 0.0;
    }
    if kind_markers(&ba) != kind_markers(&bb) {
        return 0.0;
    }
    let mut sorted_a = ba.clone();
    let mut sorted_b = bb.clone();
    sorted_a.sort();
    sorted_b.sort();
    if sorted_a == sorted_b {
        return 1.0;
    }
    let inter = sorted_a.iter().filter(|t| sorted_b.contains(t)).count();
    let mut union = sorted_a.clone();
    for t in &sorted_b {
        if !union.contains(t) {
            union.push(t.clone());
        }
    }
    inter as f64 / union.len() as f64
}

/// Quita los grupos entre [] y () (fansub, calidad, CRC) y la extensión.
fn strip_groups(name: &str) -> String {
    let mut out = String::new();
    let mut depth = 0i32;
    for ch in name.chars() {
        match ch {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = (depth - 1).max(0),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    let trimmed = out.trim().to_string();
    match trimmed.rfind('.') {
        Some(p) if trimmed.len() - p <= 5 => trimmed[..p].trim().to_string(),
        _ => trimmed,
    }
}

fn is_video_file(name: &str) -> bool {
    let l = name.to_lowercase();
    l.ends_with(".mkv") || l.ends_with(".mp4") || l.ends_with(".webm")
}

/// Número de episodio de un archivo. Entiende "S01E05", "E05"/"EP05" y "Titulo - 05".
/// Devuelve None si no hay uno claro (por ejemplo "S00E.." o un rango "01-12").
fn episode_of(file_name: &str) -> Option<i32> {
    let clean = strip_groups(file_name).to_lowercase();

    // 1) SxxExx / Exx / EPxx dentro de una palabra
    for tok in clean.split(|c: char| c == ' ' || c == '_' || c == '.') {
        let t = tok.trim_matches(|c: char| c == '-' || c == ',');
        if let Some(rest) = t.strip_prefix('s') {
            if let Some(epos) = rest.find('e') {
                let (sn, en) = rest.split_at(epos);
                let en = &en[1..];
                if !sn.is_empty()
                    && sn.chars().all(|c| c.is_ascii_digit())
                    && !en.is_empty()
                    && en.chars().all(|c| c.is_ascii_digit())
                {
                    if sn.parse::<i32>().ok() == Some(0) {
                        return None; // especiales
                    }
                    return en.parse().ok();
                }
            }
        }
        let epnum = t.strip_prefix("ep").or_else(|| t.strip_prefix('e'));
        if let Some(n) = epnum {
            if !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()) {
                return n.parse().ok();
            }
        }
    }

    // 2) "Titulo - 05" (también "05v2"): el último segmento tras " - " debe ser solo el número
    let last = clean.rsplit(" - ").next()?.trim();
    if clean.contains(" - ") {
        let digits: String = last.chars().take_while(|c| c.is_ascii_digit()).collect();
        let rest = &last[digits.len()..];
        let rest_ok = rest.is_empty()
            || (rest.starts_with('v') && rest[1..].chars().all(|c| c.is_ascii_digit()));
        if !digits.is_empty() && rest_ok {
            return digits.parse().ok();
        }
    }
    None
}

/// Igualdad exacta de texto (sin distinguir mayúsculas; `꞉` == `:`). Solo sirve para desempatar
/// carpetas que quedan idénticas tras normalizar ("Titulo" / "Titulo ♭" / "Titulo!+!").
fn same_text(a: &str, b: &str) -> bool {
    let f = |s: &str| s.trim().replace('\u{a789}', ":").to_lowercase();
    f(a) == f(b)
}

// ---- PURE END --------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Entry {
    name: String,
    size: u64,
    is_dir: bool,
}

/// Resultado: el archivo del episodio y su URL directa.
#[derive(Clone, Debug)]
pub struct BeatzHit {
    pub folder: String,
    pub file_name: String,
    pub url: String,
    pub size_bytes: u64,
}

type CacheMap = HashMap<String, (Instant, Vec<Entry>)>;

fn cache() -> &'static Mutex<CacheMap> {
    static CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Una sola petición a la vez al servidor.
static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn cache_get(path: &str) -> Option<Vec<Entry>> {
    let guard = cache().lock().ok()?;
    let (at, list) = guard.get(path)?;
    if at.elapsed() < CACHE_TTL {
        Some(list.clone())
    } else {
        None
    }
}

fn cache_put(path: &str, list: &[Entry]) {
    if let Ok(mut guard) = cache().lock() {
        guard.insert(path.to_string(), (Instant::now(), list.to_vec()));
    }
}

fn parse_list(v: &serde_json::Value) -> Result<(Vec<Entry>, usize), String> {
    if v["code"].as_i64() != Some(200) {
        return Err(format!(
            "BeatZ respondió con error: {}",
            v["message"].as_str().unwrap_or("desconocido")
        ));
    }
    let content = v["data"]["content"]
        .as_array()
        .ok_or_else(|| "BeatZ: la respuesta no trae 'content'".to_string())?;
    let total = v["data"]["total"].as_u64().unwrap_or(content.len() as u64) as usize;
    let list = content
        .iter()
        .filter_map(|e| {
            Some(Entry {
                name: e["name"].as_str()?.to_string(),
                size: e["size"].as_u64().unwrap_or(0),
                is_dir: e["is_dir"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    Ok((list, total))
}

async fn post_list(
    client: &reqwest::Client,
    path: &str,
    per_page: usize,
) -> Result<(Vec<Entry>, usize), String> {
    let body = serde_json::json!({
        "path": path,
        "password": "",
        "page": 1,
        "per_page": per_page,
        "refresh": false
    });
    let resp = client
        .post(format!("{}/api/fs/list", BASE))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("BeatZ: error de red: {}", e))?;
    if !resp.status().is_success() {
        return Err(format!("BeatZ: HTTP {}", resp.status()));
    }
    let v: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("BeatZ: JSON inválido: {}", e))?;
    parse_list(&v)
}

/// Lista una carpeta (con caché y una sola petición a la vez).
async fn list_dir(client: &reqwest::Client, path: &str) -> Result<Vec<Entry>, String> {
    if let Some(hit) = cache_get(path) {
        return Ok(hit);
    }
    let _turn = GATE.lock().await;
    // Otra tarea pudo llenar la caché mientras esperábamos el turno
    if let Some(hit) = cache_get(path) {
        return Ok(hit);
    }
    let (mut list, total) = post_list(client, path, 0).await?;
    if list.len() < total {
        // El servidor paginó: se pide todo de una vez
        if let Ok((all, _)) = post_list(client, path, total).await {
            if all.len() > list.len() {
                list = all;
            }
        }
    }
    cache_put(path, &list);
    Ok(list)
}

fn direct_url(folder: &str, file: &str) -> String {
    format!(
        "{}/d{}/{}/{}",
        BASE,
        ROOT,
        urlencoding::encode(folder),
        urlencoding::encode(file)
    )
}

/// ¿Es un enlace directo que nosotros generamos? (se usa para no aceptar URLs ajenas)
pub fn is_trusted_direct(url: &str) -> bool {
    url.starts_with(&format!("{}/d/", BASE))
}

/// Busca el anime en BeatZ y devuelve el archivo del episodio, o None si no lo tienen.
/// Nunca falla de forma ruidosa: cualquier problema de red se registra y da None.
pub async fn find_episode(titles: &[String], episode: i32) -> Option<BeatzHit> {
    if episode <= 0 || titles.iter().all(|t| t.trim().is_empty()) {
        return None;
    }
    let client = match crate::build_http_client(10) {
        Ok(c) => c,
        Err(e) => {
            dlog!("[BeatZ] {}", e);
            return None;
        }
    };

    let root = match list_dir(&client, ROOT).await {
        Ok(r) => r,
        Err(e) => {
            dlog!("[BeatZ] no se pudo listar el catálogo: {}", e);
            return None;
        }
    };

    // Carpetas candidatas según todos los títulos conocidos del anime (mejor primero)
    let mut scored: Vec<(f64, &Entry)> = root
        .iter()
        .filter(|e| e.is_dir)
        .map(|dir| {
            let score = titles
                .iter()
                .map(|t| title_similarity(t, &dir.name))
                .fold(0.0_f64, f64::max);
            (score, dir)
        })
        .filter(|(score, _)| *score >= MIN_FOLDER_SCORE)
        .collect();
    // Mejor puntaje primero; a igual puntaje, la carpeta cuyo nombre es EXACTAMENTE uno de los
    // títulos (así "Titulo ♭" no pierde contra "Titulo" solo por el orden alfabético).
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let ea = titles.iter().any(|t| same_text(t, &a.1.name));
                let eb = titles.iter().any(|t| same_text(t, &b.1.name));
                eb.cmp(&ea)
            })
    });
    let best_score = match scored.first() {
        Some((s, _)) => *s,
        None => {
            dlog!("[BeatZ] ninguna carpeta coincide con {:?}", titles);
            return None;
        }
    };

    // Si dos carpetas puntúan casi igual (p. ej. "Titulo" y "Titulo!"), se prueba cada una
    // hasta encontrar el episodio. Máximo 3 listados.
    for (score, folder) in scored
        .iter()
        .filter(|(s, _)| *s >= best_score - 0.05)
        .take(3)
    {
        dlog!("[BeatZ] carpeta '{}' (similitud {:.2})", folder.name, score);
        let folder_path = format!("{}/{}", ROOT, folder.name);
        let files = match list_dir(&client, &folder_path).await {
            Ok(f) => f,
            Err(e) => {
                dlog!("[BeatZ] no se pudo listar '{}': {}", folder.name, e);
                continue;
            }
        };
        if let Some(file) = files
            .iter()
            .filter(|f| !f.is_dir && is_video_file(&f.name))
            .find(|f| episode_of(&f.name) == Some(episode))
        {
            dlog!("[BeatZ] episodio {} -> {}", episode, file.name);
            return Some(BeatzHit {
                folder: folder.name.clone(),
                file_name: file.name.clone(),
                url: direct_url(&folder.name, &file.name),
                size_bytes: file.size,
            });
        }
    }
    dlog!("[BeatZ] la carpeta no tiene el episodio {}", episode);
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normaliza_dos_puntos_especiales() {
        assert_eq!(normalize("86꞉ Eighty-Six"), "86 eighty six");
        assert_eq!(normalize("Assassin's Pride"), normalize("Assassins Pride"));
    }

    #[test]
    fn temporadas() {
        assert_eq!(base_and_season(&normalize("Boku no Hero Academia 2nd Season")).1, 2);
        assert_eq!(base_and_season(&normalize("My Hero Academia Season 3")).1, 3);
        assert_eq!(base_and_season(&normalize("DanMachi III")).1, 3);
        assert_eq!(base_and_season(&normalize("Boku no Hero Academia")).1, 1);
    }

    #[test]
    fn similitud_respeta_temporada() {
        assert_eq!(title_similarity("Boku no Hero Academia", "Boku no Hero Academia 2nd Season"), 0.0);
        assert_eq!(
            title_similarity("Boku no Hero Academia 2nd Season", "Boku no Hero Academia 2nd Season"),
            1.0
        );
        assert!(title_similarity("Parasyte The Maxim", "Parasyte: The Maxim") >= 0.99);
        assert!(title_similarity("Naruto", "Naruto Shippuuden") < MIN_FOLDER_SCORE);
        assert!(title_similarity("DanMachi", "DanMachi II") == 0.0);
    }

    #[test]
    fn pelicula_no_es_la_serie() {
        let serie = "Ano Hi Mita Hana no Namae wo Bokutachi wa Mada Shiranai";
        let peli = "Ano Hi Mita Hana no Namae wo Bokutachi wa Mada Shiranai. Movie";
        assert_eq!(title_similarity(serie, peli), 0.0);
        assert_eq!(title_similarity(serie, serie), 1.0);
        assert_eq!(
            title_similarity("Boku no Hero Academia", "Boku no Hero Academia the Movie 1꞉ Futari no Hero"),
            0.0
        );
    }

    #[test]
    fn numero_suelto_final_es_temporada() {
        // Estilo AniList: "Titulo 4" == "Titulo 4th Season", y no coincide con la temporada 1
        assert_eq!(base_and_season(&normalize("Boku no Hero Academia 4")).1, 4);
        assert_eq!(title_similarity("Boku no Hero Academia 4", "Boku no Hero Academia"), 0.0);
        assert_eq!(title_similarity("Boku no Hero Academia 2", "Boku no Hero Academia 2nd Season"), 1.0);
        assert_eq!(title_similarity("Log Horizon 2", "Log Horizon 2nd Season"), 1.0);
        assert_eq!(title_similarity("Log Horizon", "Log Horizon 2"), 0.0);
        // Números que NO son temporada
        assert_eq!(base_and_season(&normalize("Mob Psycho 100")).1, 1);
        assert_eq!(base_and_season(&normalize("Jujutsu Kaisen 0")).1, 1);
        assert_eq!(base_and_season(&normalize("Kaiju No. 8")).1, 1);
        assert_eq!(base_and_season(&normalize("Made in Abyss Movie 2")).1, 1);
        assert_eq!(base_and_season(&normalize("Naruto 1")).1, 1);
    }

    #[test]
    fn texto_exacto_para_desempatar() {
        assert!(same_text("Saenai Heroine no Sodatekata ♭", "saenai heroine no sodatekata ♭"));
        assert!(!same_text("Saenai Heroine no Sodatekata", "Saenai Heroine no Sodatekata ♭"));
        assert!(same_text("86: Eighty-Six", "86꞉ Eighty-Six"));
    }

    #[test]
    fn signos_de_exclamacion_igualan() {
        assert_eq!(
            title_similarity("Bokutachi wa Benkyou ga Dekinai", "Bokutachi wa Benkyou ga Dekinai!"),
            1.0
        );
    }

    #[test]
    fn episodios() {
        assert_eq!(
            episode_of("[BeatZ-Anime] Parasyte The Maxim - S01E01 [BDRip 1080p HEVC-10bits FLAC] [3CEF14DD].mkv"),
            Some(1)
        );
        assert_eq!(
            episode_of("[BeatZ-Anime] Parasyte The Maxim - S01E24 [BDRip 1080p HEVC-10bits FLAC] [2D0E56F6].mkv"),
            Some(24)
        );
        assert_eq!(
            episode_of("[BeatZ-Anime] Boku no Hero Academia 2nd Season - 04 [BDRip 1080p HEVC-10bits FLAC].mkv"),
            Some(4)
        );
        assert_eq!(episode_of("Titulo - 12v2 [x].mkv"), Some(12));
        assert_eq!(episode_of("Titulo - S00E01.mkv"), None);
        assert_eq!(episode_of("Boku no Hero Academia 2nd Season.ico"), None);
        assert_eq!(episode_of("Parasyte The Maxim.sfv"), None);
    }

    #[test]
    fn enlace_directo() {
        let u = direct_url("86꞉ Eighty-Six", "[BeatZ-Anime] 86 - 01.mkv");
        assert!(is_trusted_direct(&u));
        assert!(u.contains("%5BBeatZ-Anime%5D"));
        assert!(!is_trusted_direct("https://otro.sitio/d/x.mkv"));
    }
}
