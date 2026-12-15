//! Subtítulos con IA: inglés -> español con Gemini.

use super::*;

// ───────────────────────────── IA para la TV ─────────────────────────────
// Flujo: subtítulo en inglés (OpenSubtitles por hash) -> Gemini -> .srt en español con los
// mismos tiempos. El resultado se guarda para siempre (por anime y episodio).

pub(crate) static AI_GEN: AtomicU64 = AtomicU64::new(0);

pub(crate) fn english_in_stremio(body: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(subs) = body["subtitles"].as_array() {
        for s in subs {
            let lang = s["lang"].as_str().unwrap_or("").to_lowercase();
            if lang == "eng" || lang == "en" || lang.starts_with("en-") {
                if let Some(u) = s["url"].as_str() {
                    out.push(u.to_string());
                }
            }
        }
    }
    out
}

/// (exacto, url): primero los hechos para tu archivo (hash), luego el resto
pub(crate) async fn collect_english_opensubtitles(
    client: &Client,
    imdb_id: &str,
    episode: i32,
    hash: Option<&(String, u64)>,
    filename: Option<&str>,
) -> Vec<(bool, String)> {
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
    let mut plain: Vec<String> = Vec::new();
    let mut hashed: Vec<String> = Vec::new();
    for (i, body) in results {
        if let Some(b) = body {
            if i < plain_n {
                plain.extend(english_in_stremio(&b));
            } else {
                hashed.extend(english_in_stremio(&b));
            }
        }
    }
    let plain_set: HashSet<String> = plain.iter().cloned().collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for u in hashed {
        let exact = !plain_set.contains(&u);
        if seen.insert(u.clone()) {
            out.push((exact, u));
        }
    }
    for u in plain {
        if seen.insert(u.clone()) {
            out.push((false, u));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out.truncate(5);
    out
}

/// Pide a Gemini la traducción de un lote (reintenta con otros modelos si hay cuota/errores)
pub(crate) async fn gemini_translate_text(
    client: &Client,
    key: &str,
    prompt: &str,
    my_gen: u64,
) -> Result<String, String> {
    let url = format!(
        "https://{}.{}/v1beta/interactions",
        "generativelanguage", "googleapis.com"
    );
    let attempts: [(&str, u64); 5] = [
        ("gemini-3.5-flash-lite", 4),
        ("gemini-3.1-flash-lite", 6),
        ("gemini-3.6-flash", 10),
        ("gemini-3.8-flash", 12),
        ("gemma-4-31b-it", 15),
    ];
    let mut last_err = String::new();
    for (model, backoff) in attempts.iter() {
        if AI_GEN.load(Ordering::SeqCst) != my_gen {
            return Err("Traducción cancelada.".to_string());
        }
        let body = json!({
            "model": model,
            "input": prompt,
            "store": false,
            "generation_config": { "thinking_level": "low", "temperature": 0.2 }
        });
        let res = match client
            .post(&url)
            .header("x-goog-api-key", key)
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("Error de red: {}", e);
                tokio::time::sleep(Duration::from_secs(*backoff)).await;
                continue;
            }
        };
        let status = res.status().as_u16();
        let val: Value = match res.json().await {
            Ok(v) => v,
            Err(e) => {
                last_err = format!("Respuesta inválida: {}", e);
                tokio::time::sleep(Duration::from_secs(*backoff)).await;
                continue;
            }
        };
        // Mensaje real de Gemini (para saber por qué falla)
        let api_msg: String = val["error"]["message"]
            .as_str()
            .unwrap_or("")
            .chars()
            .take(200)
            .collect();
        if status == 429 || status >= 500 {
            last_err = format!("Gemini ocupado (HTTP {}) {}", status, api_msg);
            dlog!(
                "[IA TV] {} en espera (HTTP {}): {} | siguiente intento en {}s",
                model, status, api_msg, backoff
            );
            tokio::time::sleep(Duration::from_secs(*backoff)).await;
            continue;
        }
        if !(200..300).contains(&status) {
            dlog!("[IA TV] {} respondió HTTP {}: {}", model, status, api_msg);
            // Una clave inválida falla igual con cualquier modelo: no tiene sentido seguir
            let key_problem = status == 401
                || status == 403
                || api_msg.to_lowercase().contains("api key")
                || api_msg.to_lowercase().contains("permission");
            if key_problem {
                return Err(format!(
                    "Gemini rechazó la clave de API (HTTP {}): {}",
                    status, api_msg
                ));
            }
            last_err = format!(
                "Gemini respondió HTTP {} con {}: {}",
                status, model, api_msg
            );
            continue;
        }
        let mut text = String::new();
        if let Some(steps) = val["steps"].as_array() {
            for st in steps {
                if st["type"].as_str() == Some("model_output") {
                    if let Some(cs) = st["content"].as_array() {
                        for c in cs {
                            if let Some(t) = c["text"].as_str() {
                                text.push_str(t);
                            }
                        }
                    }
                }
            }
        }
        if !text.is_empty() {
            return Ok(text);
        }
        last_err = "Gemini devolvió una respuesta vacía".to_string();
    }
    Err(last_err)
}

/// Traduce un lote. Las líneas que la IA no devuelva se reintentan una vez.
pub(crate) async fn translate_batch(
    client: &Client,
    key: &str,
    anime: &str,
    episode: i32,
    cues: &[Cue],
    range: std::ops::Range<usize>,
    my_gen: u64,
) -> Result<Vec<Option<String>>, String> {
    let ctx_start = range.start.saturating_sub(3);
    let context: Vec<String> = cues[ctx_start..range.start]
        .iter()
        .map(|c| c.text.clone())
        .collect();
    let lines: Vec<(usize, String)> = range
        .clone()
        .enumerate()
        .map(|(i, idx)| (i, cues[idx].text.clone()))
        .collect();
    let n = lines.len();
    let prompt = build_translate_prompt(anime, episode, &lines, &context);
    let out = gemini_translate_text(client, key, &prompt, my_gen).await?;
    let mut parsed = parse_numbered_lines(&out, n);

    let missing: Vec<(usize, String)> = lines
        .iter()
        .filter(|(i, _)| parsed[*i].is_none())
        .cloned()
        .collect();
    if !missing.is_empty() && missing.len() < n {
        dlog!(
            "[IA TV] {} línea(s) sin traducir en el lote, reintentando",
            missing.len()
        );
        let p2 = build_translate_prompt(anime, episode, &missing, &context);
        if let Ok(o2) = gemini_translate_text(client, key, &p2, my_gen).await {
            let r2 = parse_numbered_lines(&o2, n);
            for (i, _) in &missing {
                if parsed[*i].is_none() {
                    parsed[*i] = r2[*i].clone();
                }
            }
        }
    }
    Ok(parsed)
}

pub(crate) const AI_BATCH: usize = 50;

/// Busca el subtítulo en inglés de ESTE archivo, lo traduce con Gemini y devuelve una opción
/// lista para aplicar. `perm_dir` guarda la traducción para siempre; `cache_dir` es donde
/// vive lo que el reproductor puede usar.
pub async fn ai_translate_subtitle(
    anilist_id: i32,
    anime_title: &str,
    episode: i32,
    cache_dir: &Path,
    perm_dir: &Path,
    stream_url: Option<&str>,
    progress: &(dyn Fn(&str, usize, usize) + Send + Sync),
) -> Result<SubOption, String> {
    let key = crate::keys::gemini();
    if key.trim().is_empty() {
        return Err("Falta la clave de Gemini: ponla en Ajustes > Claves de API.".to_string());
    }
    fs::create_dir_all(cache_dir).map_err(|e| format!("No se pudo crear la carpeta: {}", e))?;
    fs::create_dir_all(perm_dir).map_err(|e| format!("No se pudo crear la carpeta: {}", e))?;

    let perm = perm_dir.join(format!("crunchy_ai_{}_ep{}.srt", anilist_id, episode));
    let cached_copy = cache_dir.join(format!("{}ai.srt", opt_prefix(anilist_id, episode)));
    let make_option = |path: &Path, cues_es: &[Cue], exact: bool, note: String| SubOption {
        id: "ai".to_string(),
        provider: "IA (Gemini)".to_string(),
        label: "Español Latino (traducido con IA)".to_string(),
        format: "srt".to_string(),
        url: format!("ai://{}/{}", anilist_id, episode),
        path: path.to_string_lossy().to_string(),
        score: 85,
        exact_file: exact,
        cues: cues_es.len() as u32,
        preview: preview_lines(cues_es),
        notes: vec![note],
    };

    // Ya traducido antes: instantáneo
    if let Ok(text) = fs::read_to_string(&perm) {
        let cues = parse_cues(&text, "srt");
        if cues.len() >= 20 {
            fs::write(&cached_copy, text.as_bytes())
                .map_err(|e| format!("Error guardando: {}", e))?;
            dlog!(
                "[IA TV] Reutilizando traducción guardada ({} líneas)",
                cues.len()
            );
            return Ok(make_option(
                &cached_copy,
                &cues,
                true,
                "Traducción ya guardada".to_string(),
            ));
        }
    }

    let my_gen = AI_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    let client = crate::build_http_client(12)?;

    progress("Buscando el subtítulo en inglés...", 0, 0);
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
    let imdb = ids.imdb.ok_or_else(|| {
        "No pude identificar la serie para buscar subtítulos en inglés.".to_string()
    })?;
    let video_secs = video_duration_secs(&probe, stream_url).await;
    let filename = stream_url.and_then(filename_from_url);
    dlog!(
        "[IA TV] imdb={} ep={} hash={} duración_video={:?} archivo={:?}",
        imdb,
        episode,
        hash.is_some(),
        video_secs.map(|d| d.round()),
        filename
    );

    let urls = timeout(
        Duration::from_secs(10),
        collect_english_opensubtitles(
            &client,
            &imdb,
            episode + crate::torrent_episode_offset(&[anime_title.to_string()]),
            hash.as_ref(),
            filename.as_deref(),
        ),
    )
    .await
    .unwrap_or_default();
    dlog!("[IA TV] Candidatos en inglés encontrados: {}", urls.len());
    if urls.is_empty() {
        return Err("OpenSubtitles no tiene subtítulos en inglés para este episodio (revisa el log: [IA TV]).".to_string());
    }

    // Descargamos y analizamos los candidatos
    let mut cands: Vec<(EnCand, Vec<Cue>)> = Vec::new();
    for (exact, url) in urls.iter().take(4) {
        let got = timeout(
            Duration::from_secs(8),
            fetch_subtitle_content(&client, url, episode),
        )
        .await;
        let Ok(Ok((content, hint))) = got else {
            dlog!(
                "[IA TV] No se pudo descargar un candidato en inglés: {}",
                url
            );
            continue;
        };
        let text = decode_subtitle(content);
        let ext = sniff_ext(text.as_bytes(), hint);
        let cues = parse_cues(&text, ext);
        if cues.len() < 20 {
            dlog!("[IA TV] Candidato descartado: solo {} líneas", cues.len());
            continue;
        }
        let st = text_stats(&cues, &text);
        let words = st.words.max(1) as f64;
        let english_ok = st.en as f64 / words > 0.10 && st.en >= st.es;
        dlog!(
            "[IA TV] Candidato: exacto={} líneas={} fin={}s inglés={}",
            exact,
            cues.len(),
            cues.iter().map(|c| c.end_ms).max().unwrap_or(0) / 1000,
            english_ok
        );
        cands.push((
            EnCand {
                exact: *exact,
                cues: cues.len(),
                last_end_ms: cues.iter().map(|c| c.end_ms).max().unwrap_or(0),
                english_ok,
            },
            cues,
        ));
    }
    let meta: Vec<EnCand> = cands.iter().map(|c| c.0.clone()).collect();
    let pick = pick_english_candidate(&meta, video_secs).ok_or_else(|| {
        "Los subtítulos en inglés encontrados no coinciden con tu video (otra versión).".to_string()
    })?;
    let (chosen, cues) = cands.swap_remove(pick);
    dlog!(
        "[IA TV] Inglés elegido: {} líneas, exacto={}, duración video={:?}",
        cues.len(),
        chosen.exact,
        video_secs.map(|d| d.round())
    );

    // Traducción por lotes, 2 a la vez
    let total = cues.len().div_ceil(AI_BATCH);
    let ranges: Vec<std::ops::Range<usize>> = (0..total)
        .map(|b| (b * AI_BATCH)..(((b + 1) * AI_BATCH).min(cues.len())))
        .collect();
    let ai_client = crate::build_http_client(90)?;
    let mut texts: Vec<Option<String>> = vec![None; cues.len()];
    progress("Traduciendo con IA...", 0, total);

    let mut b = 0usize;
    while b < total {
        if AI_GEN.load(Ordering::SeqCst) != my_gen {
            return Err("Traducción cancelada.".to_string());
        }
        let r1 = ranges[b].clone();
        let r2 = ranges.get(b + 1).cloned();
        let (a1, a2) = tokio::join!(
            translate_batch(
                &ai_client,
                &key,
                anime_title,
                episode,
                &cues,
                r1.clone(),
                my_gen
            ),
            async {
                match r2.clone() {
                    Some(r) => Some(
                        translate_batch(&ai_client, &key, anime_title, episode, &cues, r, my_gen)
                            .await,
                    ),
                    None => None,
                }
            },
        );
        for (rng, res) in [(Some(r1), Some(a1)), (r2, a2)] {
            if let (Some(rng), Some(res)) = (rng, res) {
                let parsed = res?;
                for (i, t) in parsed.into_iter().enumerate() {
                    texts[rng.start + i] = t;
                }
            }
        }
        b += 2;
        progress("Traduciendo con IA...", b.min(total), total);
    }
    if AI_GEN.load(Ordering::SeqCst) != my_gen {
        return Err("Traducción cancelada.".to_string());
    }

    let missing = texts.iter().filter(|t| t.is_none()).count();
    if missing * 100 > cues.len() * 25 {
        return Err(format!(
            "La IA devolvió la traducción incompleta ({} de {} líneas sin traducir). Intenta de nuevo.",
            missing,
            cues.len()
        ));
    }
    // Líneas que faltaron: se deja el original en inglés (mejor eso que un hueco)
    let final_texts: Vec<String> = texts
        .into_iter()
        .zip(cues.iter())
        .map(|(t, c)| t.unwrap_or_else(|| c.text.clone()))
        .collect();
    let srt = cues_to_srt(&cues, &final_texts);
    fs::write(&perm, srt.as_bytes())
        .map_err(|e| format!("Error guardando la traducción: {}", e))?;
    fs::write(&cached_copy, srt.as_bytes()).map_err(|e| format!("Error guardando: {}", e))?;

    let cues_es = parse_cues(&srt, "srt");
    dlog!(
        "[IA TV] Traducción lista: {} líneas ({} sin traducir)",
        cues_es.len(),
        missing
    );
    let note = format!(
        "Traducido del inglés{}",
        if chosen.exact {
            " (hecho para tu archivo)"
        } else {
            ""
        }
    );
    Ok(make_option(&cached_copy, &cues_es, chosen.exact, note))
}
