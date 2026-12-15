//! Descarga, análisis y guardado de subtítulos, y la búsqueda principal que usa la app.

use super::*;

// ───────────────────────────── Descarga y guardado ─────────────────────────────

/// Opción de subtítulo ya descargada y analizada (se muestra en el selector)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubOption {
    pub id: String,
    pub provider: String,
    pub label: String,
    pub format: String,
    pub url: String,
    /// Archivo local ya descargado (UTF-8)
    pub path: String,
    pub score: u8,
    /// Hecho para la copia exacta de tu video (coincidencia por hash)
    pub exact_file: bool,
    pub cues: u32,
    pub preview: Vec<String>,
    pub notes: Vec<String>,
}

pub(crate) fn opt_prefix(anilist_id: i32, episode: i32) -> String {
    format!("crunchy_subopt_{}_ep{}_", anilist_id, episode)
}

pub(crate) fn clear_option_files(dir: &Path, anilist_id: i32, episode: i32) {
    let prefix = opt_prefix(anilist_id, episode);
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = fs::remove_file(e.path());
            }
        }
    }
}

/// Caché de la selección AUTOMÁTICA (prefijo v2: ignora cachés viejos, posiblemente malos)
pub(crate) fn auto_cache_path(dir: &Path, anilist_id: i32, episode: i32, ext: &str) -> PathBuf {
    dir.join(format!(
        "crunchy_sub_v2_{}_ep{}.{}",
        anilist_id, episode, ext
    ))
}

pub(crate) fn find_auto_cache(dir: &Path, anilist_id: i32, episode: i32) -> Option<String> {
    for ext in ["srt", "ass", "vtt"] {
        let p = auto_cache_path(dir, anilist_id, episode, ext);
        if let Ok(meta) = fs::metadata(&p) {
            if meta.is_file() && meta.len() >= 40 {
                return Some(p.to_string_lossy().to_string());
            }
        }
    }
    None
}

/// Descarga el archivo y devuelve su contenido crudo + extensión probable.
/// Resuelve ZIP; rechaza HTML y .xz.
pub(crate) async fn fetch_subtitle_content(
    client: &Client,
    url: &str,
    episode: i32,
) -> Result<(Vec<u8>, &'static str), String> {
    let resp = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("Error descargando subtítulo: {}", e))?;

    if !resp.status().is_success() {
        return Err(format!("El servidor respondió {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Error leyendo bytes: {}", e))?;

    if bytes.len() < 40 {
        return Err("Archivo de subtítulo vacío o inválido.".to_string());
    }
    if bytes.starts_with(&XZ_MAGIC) {
        return Err("Adjunto comprimido en .xz (no soportado todavía).".to_string());
    }
    if looks_like_html(&bytes) {
        return Err("La respuesta es una página HTML, no un subtítulo.".to_string());
    }

    let low = url.to_lowercase();
    let url_hint: &'static str = if low.contains(".ass") {
        "ass"
    } else if low.contains(".vtt") {
        "vtt"
    } else {
        "srt"
    };

    if bytes.len() > 4 && &bytes[0..2] == b"PK" {
        let cursor = Cursor::new(bytes);
        let mut archive =
            zip::ZipArchive::new(cursor).map_err(|e| format!("Error abriendo ZIP: {}", e))?;

        // Nombres de los subtítulos del ZIP; si hay varios (pack), se elige el del episodio
        let mut names: Vec<String> = Vec::new();
        let mut idxs: Vec<usize> = Vec::new();
        for i in 0..archive.len() {
            if let Ok(f) = archive.by_index(i) {
                let n = f.name().unwrap_or_default().to_lowercase();
                if n.ends_with(".srt") || n.ends_with(".ass") || n.ends_with(".vtt") {
                    names.push(n);
                    idxs.push(i);
                }
            }
        }
        if let Some(pos) = pick_zip_entry(&names, episode) {
            let name = names[pos].clone();
            let mut file = archive
                .by_index(idxs[pos])
                .map_err(|e| format!("Error leyendo entrada ZIP: {}", e))?;
            let mut content = Vec::new();
            file.read_to_end(&mut content)
                .map_err(|e| format!("Error extrayendo archivo: {}", e))?;
            let hint: &'static str = if name.ends_with(".ass") {
                "ass"
            } else if name.ends_with(".vtt") {
                "vtt"
            } else {
                "srt"
            };
            return Ok((content, hint));
        }
        return Err("ZIP sin archivos de subtítulos válidos.".to_string());
    }

    Ok((bytes.to_vec(), url_hint))
}

/// Descarga, analiza y guarda un candidato. `None` si no sirve (HTML, vacío, sin diálogos…)
pub(crate) async fn build_option(
    client: Client,
    rc: RawCand,
    idx: usize,
    dir: PathBuf,
    anilist_id: i32,
    episode: i32,
    video_secs: Option<f64>,
) -> Option<SubOption> {
    let work = async {
        let (content, hint) = fetch_subtitle_content(&client, &rc.url, episode).await?;
        let text = decode_subtitle(content);
        let ext = sniff_ext(text.as_bytes(), hint);
        let cues = parse_cues(&text, ext);
        if cues.len() < 5 {
            return Err("sin diálogos reconocibles".to_string());
        }
        let stats = text_stats(&cues, &text);
        let judged = judge(&stats, &cues, video_secs, rc.exact, rc.prio);

        let path = dir.join(format!(
            "{}{}.{}",
            opt_prefix(anilist_id, episode),
            idx,
            ext
        ));
        fs::write(&path, text.as_bytes()).map_err(|e| format!("Error guardando: {}", e))?;

        Ok::<SubOption, String>(SubOption {
            id: format!("opt{}", idx),
            provider: rc.provider.to_string(),
            label: judged.label,
            format: ext.to_string(),
            url: rc.url.clone(),
            path: path.to_string_lossy().to_string(),
            score: judged.score,
            exact_file: rc.exact,
            cues: cues.len() as u32,
            preview: preview_lines(&cues),
            notes: judged.notes,
        })
    };

    match timeout(Duration::from_secs(7), work).await {
        Ok(Ok(opt)) => Some(opt),
        Ok(Err(e)) => {
            dlog!(
                "[Subtítulos] Descartado {} ({}): {}",
                rc.provider, rc.url, e
            );
            None
        }
        Err(_) => {
            dlog!(
                "[Subtítulos] Descartado {} ({}): tiempo agotado",
                rc.provider, rc.url
            );
            None
        }
    }
}

// ───────────────────────────── API pública ─────────────────────────────

/// Busca en los 3 proveedores, descarga los candidatos y los puntúa (mejor primero).
/// - `stream_url`: si se da, se usa para el hash del archivo y la duración del video.
/// - `thorough`: espera más a Animetosho (selector manual); en automático no se le espera.
pub async fn search_subtitle_options(
    anilist_id: i32,
    raw_titles: &[String],
    episode: i32,
    out_dir: &Path,
    stream_url: Option<&str>,
    thorough: bool,
) -> Result<Vec<SubOption>, String> {
    let client = crate::build_http_client(12)?;
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de subtítulos: {}", e))?;
    clear_option_files(out_dir, anilist_id, episode);
    // Los proveedores externos usan la numeración "oficial" (IMDb/TVDB/fansub): en entradas de
    // AniList que continúan una temporada hay un desfase. La caché local sigue con `episode`.
    let ext_ep = episode + crate::torrent_episode_offset(raw_titles);

    // IDs externos, duración del video y hash del archivo, todo en paralelo
    let (ids, probe, hash) = tokio::join!(
        async {
            timeout(ARM_TIMEOUT, resolve_ids(&client, anilist_id))
                .await
                .unwrap_or_default()
        },
        async {
            match stream_url {
                Some(u) => timeout(Duration::from_secs(7), probe_mkv(u))
                    .await
                    .ok()
                    .flatten(),
                None => None,
            }
        },
        async {
            match stream_url {
                Some(u) => timeout(Duration::from_secs(7), compute_os_hash(u))
                    .await
                    .ok()
                    .flatten(),
                None => None,
            }
        },
    );

    let video_secs = video_duration_secs(&probe, stream_url).await;
    dlog!(
        "[Subtítulos] AniList {} -> IMDb {:?} | TVDB {:?} | duración video: {:?} s | hash: {:?}",
        anilist_id,
        ids.imdb,
        ids.tvdb,
        video_secs.map(|d| d.round()),
        hash.as_ref().map(|h| h.0.clone())
    );

    let filename = stream_url.and_then(filename_from_url);

    // Animetosho corre aparte: es el más lento y no siempre vale la espera
    let tosho_client = client.clone();
    let tosho_titles: Vec<String> = raw_titles.to_vec();
    let mut tosho_task =
        tokio::spawn(
            async move { collect_animetosho(&tosho_client, &tosho_titles, ext_ep).await },
        );

    let (os_list, gest_list, subdl_list) = tokio::join!(
        async {
            match ids.imdb.as_deref() {
                Some(id) => {
                    with_timeout_vec(
                        "OpenSubtitles-v3",
                        Duration::from_secs(6),
                        collect_opensubtitles(
                            &client,
                            id,
                            ext_ep,
                            hash.as_ref(),
                            filename.as_deref(),
                        ),
                    )
                    .await
                }
                None => Vec::new(),
            }
        },
        async {
            match ids.tvdb {
                Some(t) => {
                    with_timeout_vec(
                        "Gestdown/Addic7ed",
                        Duration::from_secs(5),
                        collect_gestdown(&client, t, ext_ep),
                    )
                    .await
                }
                None => Vec::new(),
            }
        },
        async {
            match ids.imdb.as_deref() {
                Some(id) if SUBDL_KEY.get().is_some() => {
                    with_timeout_vec(
                        "SubDL",
                        Duration::from_secs(6),
                        collect_subdl(&client, id, ext_ep),
                    )
                    .await
                }
                _ => Vec::new(),
            }
        },
    );

    let have = os_list.len() + gest_list.len() + subdl_list.len();
    let wait = if thorough {
        Duration::from_secs(6)
    } else if have > 0 {
        Duration::from_millis(1500)
    } else {
        Duration::from_secs(5)
    };
    let tosho_list = match timeout(wait, &mut tosho_task).await {
        Ok(Ok(v)) => {
            dlog!("[Subtítulos] Animetosho: {} candidato(s)", v.len());
            v
        }
        _ => {
            dlog!(
                "[Subtítulos] Animetosho: sin respuesta a tiempo ({}ms)",
                wait.as_millis()
            );
            tosho_task.abort();
            Vec::new()
        }
    };

    // Unimos, quitamos duplicados y priorizamos: hechos para tu archivo > Latino > resto
    let mut all: Vec<RawCand> = Vec::new();
    all.extend(os_list);
    all.extend(gest_list);
    all.extend(subdl_list);
    all.extend(tosho_list);
    let mut seen = HashSet::new();
    all.retain(|c| seen.insert(c.url.clone()));
    all.sort_by(|a, b| b.exact.cmp(&a.exact).then(b.prio.cmp(&a.prio)));
    all.truncate(MAX_OPTIONS);

    if all.is_empty() {
        return Ok(Vec::new());
    }

    let mut set = JoinSet::new();
    for (idx, rc) in all.into_iter().enumerate() {
        set.spawn(build_option(
            client.clone(),
            rc,
            idx,
            out_dir.to_path_buf(),
            anilist_id,
            episode,
            video_secs,
        ));
    }
    let mut options: Vec<SubOption> = Vec::new();
    while let Some(r) = set.join_next().await {
        if let Ok(Some(o)) = r {
            options.push(o);
        }
    }
    options.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then(b.exact_file.cmp(&a.exact_file))
            .then(a.id.cmp(&b.id))
    });

    for o in &options {
        dlog!(
            "[Subtítulos] Opción {} | {} | {} | {} pts | exacto={} | {} líneas | avisos={:?}",
            o.id, o.provider, o.label, o.score, o.exact_file, o.cues, o.notes
        );
    }
    Ok(options)
}

/// Selección AUTOMÁTICA: usa la mejor opción puntuada (o la caché de este episodio).
pub async fn download_best_subtitle(
    anilist_id: i32,
    raw_titles: &[String],
    episode: i32,
    out_dir: &Path,
    stream_url: Option<&str>,
) -> Result<String, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("No se pudo crear la carpeta de subtítulos: {}", e))?;
    if let Some(cached) = find_auto_cache(out_dir, anilist_id, episode) {
        dlog!("[Subtítulos] Reutilizando subtítulo en caché: {}", cached);
        return Ok(cached);
    }

    let options =
        search_subtitle_options(anilist_id, raw_titles, episode, out_dir, stream_url, false)
            .await?;

    match options.iter().find(|o| o.score >= MIN_AUTO_SCORE) {
        Some(best) => {
            let ext = Path::new(&best.path)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("srt");
            let dest = auto_cache_path(out_dir, anilist_id, episode, ext);
            fs::copy(&best.path, &dest).map_err(|e| format!("Error guardando subtítulo: {}", e))?;
            dlog!(
                "[Subtítulos OK] Elegido {} de {} ({} pts): {}",
                best.label,
                best.provider,
                best.score,
                dest.display()
            );
            Ok(dest.to_string_lossy().to_string())
        }
        None => Err(format!(
            "No se encontró un subtítulo en español confiable ({} candidato(s) descartados por calidad).",
            options.len()
        )),
    }
}

/// Versión de escritorio (sin video conocido ni carpeta propia): guarda en la carpeta temporal
pub async fn download_spanish_subtitle(
    anilist_id: i32,
    raw_titles: &[String],
    episode: i32,
) -> Result<String, String> {
    let dir = env::temp_dir();
    download_best_subtitle(anilist_id, raw_titles, episode, &dir, None).await
}

/// Copia la opción elegida a un nombre estable (las opciones se borran en la próxima búsqueda)
pub fn persist_choice(
    src: &Path,
    dir: &Path,
    anilist_id: i32,
    episode: i32,
) -> Result<String, String> {
    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("srt");
    let dest = dir.join(format!(
        "crunchy_subchoice_{}_ep{}.{}",
        anilist_id, episode, ext
    ));
    // Si había otra elección con otra extensión, la quitamos
    for e in ["srt", "ass", "vtt"] {
        let old = dir.join(format!(
            "crunchy_subchoice_{}_ep{}.{}",
            anilist_id, episode, e
        ));
        if old != dest {
            let _ = fs::remove_file(old);
        }
    }
    fs::copy(src, &dest).map_err(|e| format!("Error guardando la elección: {}", e))?;
    Ok(dest.to_string_lossy().to_string())
}

/// Vuelve a bajar una elección guardada cuyo archivo local ya no existe (caché limpiada)
pub async fn restore_subtitle(
    url: &str,
    dir: &Path,
    anilist_id: i32,
    episode: i32,
) -> Result<String, String> {
    if url.starts_with("ai://") {
        return Err(
            "Traducción de IA no disponible en caché: vuelve a generarla desde el selector."
                .to_string(),
        );
    }
    let client = crate::build_http_client(12)?;
    fs::create_dir_all(dir).map_err(|e| format!("No se pudo crear la carpeta: {}", e))?;
    let (content, hint) = fetch_subtitle_content(&client, url, episode).await?;
    let text = decode_subtitle(content);
    let ext = sniff_ext(text.as_bytes(), hint);
    let dest = dir.join(format!(
        "crunchy_subchoice_{}_ep{}.{}",
        anilist_id, episode, ext
    ));
    fs::write(&dest, text.as_bytes()).map_err(|e| format!("Error guardando: {}", e))?;
    Ok(dest.to_string_lossy().to_string())
}
