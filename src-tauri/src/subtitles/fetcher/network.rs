//! Red y proveedores de subtítulos (OpenSubtitles, Animetosho, Gestdown, SubDL).

use super::*;

// ───────────────────────────── Red y utilidades ─────────────────────────────

#[derive(Default)]
pub(crate) struct ResolvedIds {
    pub(crate) imdb: Option<String>,
    pub(crate) tvdb: Option<i64>,
}

/// Convierte un AniList ID a IMDb / TVDB mediante la API abierta ARM
pub(crate) async fn resolve_ids(client: &Client, anilist_id: i32) -> ResolvedIds {
    let mut out = ResolvedIds::default();
    if anilist_id <= 0 {
        return out;
    }
    let url = format!(
        "{}?source=anilist&id={}&include=imdb,thetvdb",
        ARM_URL, anilist_id
    );
    let Some(body) = get_json(client, &url).await else {
        return out;
    };
    out.imdb = body["imdb"]
        .as_str()
        .filter(|s| s.starts_with("tt"))
        .map(|s| s.to_string());
    out.tvdb = body["thetvdb"].as_i64();
    out
}

/// GET que devuelve JSON solo si la respuesta fue 2xx y es JSON válido
pub(crate) async fn get_json(client: &Client, url: &str) -> Option<Value> {
    let res = client.get(url).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    res.json::<Value>().await.ok()
}

/// Pide varias URLs en paralelo. Devuelve (índice original, JSON) ordenado por índice.
pub(crate) async fn fetch_json_many(client: &Client, urls: Vec<String>) -> Vec<(usize, Option<Value>)> {
    let mut set = JoinSet::new();
    for (i, u) in urls.into_iter().enumerate() {
        let c = client.clone();
        set.spawn(async move { (i, get_json(&c, &u).await) });
    }
    let mut out = Vec::new();
    while let Some(r) = set.join_next().await {
        if let Ok(pair) = r {
            out.push(pair);
        }
    }
    out.sort_by_key(|p| p.0);
    out
}

/// Candidato crudo (todavía sin descargar)
#[derive(Debug, Clone)]
pub(crate) struct RawCand {
    pub(crate) provider: &'static str,
    pub(crate) prio: u8,
    pub(crate) url: String,
    /// Hecho para el archivo exacto del usuario (coincidencia por hash)
    pub(crate) exact: bool,
}

/// Mejor subtítulo español dentro de una respuesta de Stremio
pub(crate) fn spanish_in_stremio(body: &Value) -> Vec<(u8, String)> {
    let mut out = Vec::new();
    if let Some(subs) = body["subtitles"].as_array() {
        for s in subs {
            let lang = s["lang"].as_str().unwrap_or("");
            let id_label = s["id"].as_str().unwrap_or("");
            let prio = spanish_sub_priority(lang, id_label);
            if prio > 0 {
                if let Some(u) = s["url"].as_str() {
                    out.push((prio, u.to_string()));
                }
            }
        }
    }
    out
}

pub(crate) fn filename_from_url(u: &str) -> Option<String> {
    let path = u.split('?').next()?;
    let last = path.rsplit('/').next()?;
    let decoded = urlencoding::decode(last).ok()?.to_string();
    let low = decoded.to_lowercase();
    if low.ends_with(".mkv") || low.ends_with(".mp4") || low.ends_with(".avi") {
        Some(decoded)
    } else {
        None
    }
}

/// Calcula el hash de OpenSubtitles de un archivo remoto con 2 peticiones Range (128 KiB)
pub(crate) async fn compute_os_hash(stream_url: &str) -> Option<(String, u64)> {
    let client = crate::build_http_client(8).ok()?;
    let resp = client
        .get(stream_url)
        .header("Range", "bytes=0-65535")
        .send()
        .await
        .ok()?;
    if resp.status().as_u16() != 206 {
        return None;
    }
    let size: u64 = resp
        .headers()
        .get("content-range")?
        .to_str()
        .ok()?
        .rsplit('/')
        .next()?
        .trim()
        .parse()
        .ok()?;
    if size < 131_072 {
        return None;
    }
    let head = resp.bytes().await.ok()?;
    let resp2 = client
        .get(stream_url)
        .header("Range", format!("bytes={}-{}", size - 65536, size - 1))
        .send()
        .await
        .ok()?;
    if resp2.status().as_u16() != 206 {
        return None;
    }
    let tail = resp2.bytes().await.ok()?;
    let h = os_hash_from_parts(size, &head, &tail)?;
    Some((h, size))
}

// ───────────────────────────── Proveedores ─────────────────────────────

/// Proveedor 1: OpenSubtitles v3 (Stremio). Devuelve TODOS los subtítulos en español.
/// Con hash del archivo, los hechos para esa copia exacta se marcan como `exact`.
pub(crate) async fn collect_opensubtitles(
    client: &Client,
    imdb_id: &str,
    episode: i32,
    hash: Option<&(String, u64)>,
    filename: Option<&str>,
) -> Vec<RawCand> {
    let mut urls: Vec<String> = Vec::new();
    for season in 1..=6 {
        urls.push(format!(
            "{}/subtitles/series/{}:{}:{}.json",
            OS_BASE, imdb_id, season, episode
        ));
    }
    let plain_n = urls.len();
    if let Some((h, size)) = hash {
        let mut extra = format!("videoHash={}&videoSize={}", h, size);
        if let Some(f) = filename {
            extra.push_str(&format!("&filename={}", urlencoding::encode(f)));
        }
        for season in 1..=6 {
            urls.push(format!(
                "{}/subtitles/series/{}:{}:{}/{}.json",
                OS_BASE, imdb_id, season, episode, extra
            ));
        }
    }

    let results = fetch_json_many(client, urls).await;

    let mut plain: Vec<(u8, String)> = Vec::new();
    let mut hashed: Vec<(u8, String)> = Vec::new();
    for (i, body) in results {
        if let Some(b) = body {
            if i < plain_n {
                plain.extend(spanish_in_stremio(&b));
            } else {
                hashed.extend(spanish_in_stremio(&b));
            }
        }
    }

    // Película / OVA único (episodio 1): probamos también el endpoint /movie/
    if plain.is_empty() && hashed.is_empty() && episode == 1 {
        let movie_url = format!("{}/subtitles/movie/{}.json", OS_BASE, imdb_id);
        if let Some(b) = get_json(client, &movie_url).await {
            plain.extend(spanish_in_stremio(&b));
        }
    }

    let plain_set: HashSet<String> = plain.iter().map(|p| p.1.clone()).collect();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for (prio, url) in hashed {
        // Solo aparece con hash y no en la lista normal => hecho para tu archivo
        let exact = !plain_set.contains(&url);
        if seen.insert(url.clone()) {
            out.push(RawCand {
                provider: "OpenSubtitles",
                prio,
                url,
                exact,
            });
        }
    }
    for (prio, url) in plain {
        if seen.insert(url.clone()) {
            out.push(RawCand {
                provider: "OpenSubtitles",
                prio,
                url,
                exact: false,
            });
        }
    }
    out
}

pub(crate) fn clean_title(raw: &str) -> String {
    raw.chars()
        .map(|c| {
            if c.is_alphanumeric() || c.is_whitespace() {
                c
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Recorre un JSON de Animetosho buscando adjuntos de subtítulo (.srt/.ass/.ssa/.vtt)
/// con una URL de descarga. Es tolerante con la forma exacta del JSON.
pub(crate) fn collect_tosho_subs(v: &Value, depth: u8, found: &mut Vec<(u8, String)>) {
    if depth > 8 {
        return;
    }
    match v {
        Value::Object(map) => {
            let fname = map
                .get("filename")
                .or_else(|| map.get("name"))
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_lowercase();
            let url = map
                .get("url")
                .or_else(|| map.get("link"))
                .or_else(|| map.get("download_url"))
                .and_then(|x| x.as_str());

            if let Some(u) = url {
                let is_sub = fname.ends_with(".srt")
                    || fname.ends_with(".ass")
                    || fname.ends_with(".ssa")
                    || fname.ends_with(".vtt");
                // Los .xz no los podemos descomprimir (ver fetch_subtitle_content)
                if is_sub && !u.to_lowercase().ends_with(".xz") {
                    let lang = map
                        .get("lang")
                        .and_then(|x| x.as_str())
                        .or_else(|| {
                            map.get("info")
                                .and_then(|i| i.get("lang"))
                                .and_then(|x| x.as_str())
                        })
                        .unwrap_or("");
                    let extra = map
                        .get("info")
                        .and_then(|i| i.get("name").or_else(|| i.get("title")))
                        .and_then(|x| x.as_str())
                        .unwrap_or("");
                    let label = format!("{} {}", fname, extra);
                    let prio = spanish_sub_priority(lang, &label);
                    if prio > 0 {
                        found.push((prio, u.to_string()));
                    }
                }
            }
            for child in map.values() {
                collect_tosho_subs(child, depth + 1, found);
            }
        }
        Value::Array(arr) => {
            for child in arr {
                collect_tosho_subs(child, depth + 1, found);
            }
        }
        _ => {}
    }
}

/// Pide JSON al feed de Animetosho. Si se da `host_hint` solo usa ese host.
pub(crate) async fn tosho_json(
    client: &Client,
    query: &str,
    host_hint: Option<&'static str>,
) -> Option<(&'static str, Value)> {
    let hosts: Vec<&'static str> = match host_hint {
        Some(h) => vec![h],
        None => TOSHO_FEEDS.to_vec(),
    };
    for host in hosts {
        let url = format!("{}?{}", host, query);
        if let Some(v) = get_json(client, &url).await {
            return Some((host, v));
        }
    }
    None
}

/// Proveedor 2: Animetosho JSON (pistas extraídas de torrents Multi-Sub reales)
pub(crate) async fn collect_animetosho(client: &Client, raw_titles: &[String], episode: i32) -> Vec<RawCand> {
    let ep_str = if episode >= 100 {
        format!("{}", episode)
    } else {
        format!("{:02}", episode)
    };

    let mut found: Vec<(u8, String)> = Vec::new();
    for raw in raw_titles.iter().take(2) {
        let clean = clean_title(raw);
        if clean.len() < 3 {
            continue;
        }
        let query = format!("{} {}", clean, ep_str);
        let q = format!("q={}", urlencoding::encode(&query));

        let Some((host, body)) = tosho_json(client, &q, None).await else {
            continue;
        };
        let Some(entries) = body.as_array() else {
            continue;
        };

        // 1) Por si la búsqueda ya trae adjuntos
        for e in entries.iter().take(8) {
            collect_tosho_subs(&e["attachments"], 0, &mut found);
        }

        // 2) Paso extra: el detalle del torrent es donde viven los adjuntos (en paralelo)
        if found.is_empty() {
            let urls: Vec<String> = entries
                .iter()
                .take(5)
                .filter_map(|e| e["id"].as_i64())
                .map(|id| format!("{}?show=torrent&id={}", host, id))
                .collect();
            for (_, v) in fetch_json_many(client, urls).await {
                if let Some(v) = v {
                    collect_tosho_subs(&v, 0, &mut found);
                }
            }
        }
        if !found.is_empty() {
            break;
        }
    }

    let mut seen = HashSet::new();
    found
        .into_iter()
        .filter(|(_, u)| seen.insert(u.clone()))
        .map(|(prio, url)| RawCand {
            provider: "Animetosho",
            prio,
            url,
            exact: false,
        })
        .collect()
}

/// Proveedor 3: Gestdown API (Espejo abierto JSON de Addic7ed sin CAPTCHA).
/// Gestdown busca por TVDB ID (no por IMDb).
pub(crate) async fn collect_gestdown(client: &Client, tvdb_id: i64, episode: i32) -> Vec<RawCand> {
    let show_url = format!("{}/shows/external/tvdb/{}", GESTDOWN_BASE, tvdb_id);
    let Some(body) = get_json(client, &show_url).await else {
        return Vec::new();
    };
    let Some(show_id) = body["shows"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|s| s["id"].as_str())
    else {
        return Vec::new();
    };

    let urls: Vec<String> = (1..=4)
        .map(|season| {
            format!(
                "{}/subtitles/get/{}/{}/{}/es",
                GESTDOWN_BASE, show_id, season, episode
            )
        })
        .collect();

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (_, v) in fetch_json_many(client, urls).await {
        let Some(b) = v else { continue };
        let Some(arr) = b["matchingSubtitles"].as_array() else {
            continue;
        };
        for sub in arr.iter().take(3) {
            if let Some(dl) = sub["downloadUri"].as_str() {
                let full = if dl.starts_with("http") {
                    dl.to_string()
                } else {
                    format!("{}{}", GESTDOWN_BASE, dl)
                };
                if seen.insert(full.clone()) {
                    out.push(RawCand {
                        provider: "Gestdown",
                        prio: 75,
                        url: full,
                        exact: false,
                    });
                }
            }
        }
    }
    out
}

pub(crate) static SUBDL_KEY: OnceLock<String> = OnceLock::new();

/// Activa SubDL con tu API key (gratis en subdl.com). Se llama una vez al iniciar la app.
pub fn set_subdl_key(key: &str) {
    let k = key.trim();
    if !k.is_empty() {
        let _ = SUBDL_KEY.set(k.to_string());
    }
}

/// SubDL: busca por IMDb + temporada + episodio, idioma español.
pub(crate) async fn collect_subdl(client: &Client, imdb: &str, episode: i32) -> Vec<RawCand> {
    let Some(key) = SUBDL_KEY.get() else {
        return Vec::new();
    };
    let urls: Vec<String> = (1..=3)
        .map(|season| {
            format!(
                "{}?api_key={}&imdb_id={}&type=tv&season_number={}&episode_number={}&languages=ES",
                SUBDL_API, key, imdb, season, episode
            )
        })
        .collect();

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for (_, v) in fetch_json_many(client, urls).await {
        let Some(b) = v else { continue };
        let Some(arr) = b["subtitles"].as_array() else {
            continue;
        };
        for sub in arr.iter().take(4) {
            let Some(path) = sub["url"].as_str() else {
                continue;
            };
            let full = if path.starts_with("http") {
                path.to_string()
            } else {
                format!("{}{}", SUBDL_DL, path)
            };
            let label = format!(
                "{} {}",
                sub["release_name"].as_str().unwrap_or(""),
                sub["name"].as_str().unwrap_or("")
            );
            let prio = spanish_sub_priority("es", &label).max(60);
            if seen.insert(full.clone()) {
                out.push(RawCand {
                    provider: "SubDL",
                    prio,
                    url: full,
                    exact: false,
                });
            }
        }
    }
    out
}

/// Ejecuta la búsqueda de un proveedor con tope de tiempo y deja rastro en el log
pub(crate) async fn with_timeout_vec<F>(name: &str, dur: Duration, fut: F) -> Vec<RawCand>
where
    F: Future<Output = Vec<RawCand>>,
{
    match timeout(dur, fut).await {
        Ok(v) => {
            dlog!("[Subtítulos] {}: {} candidato(s)", name, v.len());
            v
        }
        Err(_) => {
            dlog!("[Subtítulos] {}: tiempo agotado ({}s)", name, dur.as_secs());
            Vec::new()
        }
    }
}
