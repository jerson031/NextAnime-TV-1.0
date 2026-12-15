//! AUDIO LATINO: búsqueda y puntaje propios, aparte de la búsqueda normal.
//! Solo se usa cuando el usuario activa el modo "Audio latino" y pulsa el botón del selector.
//! Busca en Nyaa releases que mencionan "latino" y descarta lo que no sirve para ver
//! (solo audio, archivos sin video, archivos de plataformas).

use std::collections::HashSet;

use crate::providers::nyaa::{
    query_nyaa_rss_sorted, title_matches_episode, title_matches_season_context, TorrentCandidate,
};

/// Palabras que indican que el release trae español latino.
const LATINO_MARKERS: [&str; 5] = ["latino", "es-419", "es_419", "latam", "spa-la"];
/// Frases explícitas (más confiables que la palabra suelta).
const STRONG_PHRASES: [&str; 5] = [
    "doblaje latino",
    "audio latino",
    "espanol latino",
    "esp latino",
    "dual latino",
];
/// Cosas que NO se pueden reproducir como video.
const JUNK_PHRASES: [&str; 8] = [
    "solo audio",
    "only audio",
    "audio only",
    "sin video",
    "no video",
    "archivo de",
    "archive",
    "soundtrack",
];
const STOP: [&str; 6] = ["the", "of", "a", "movie", "film", "season"];

/// Minúsculas y sin tildes/ñ (los releases mezclan "Español" y "Espanol").
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

fn tokens(s: &str) -> Vec<String> {
    fold(s)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// Mayor fracción de palabras de algún título pedido que aparecen en el release.
fn best_overlap(cand_tokens: &[String], titles: &[String]) -> f64 {
    let mut best = 0.0f64;
    for t in titles {
        let mut tt: Vec<String> = tokens(t)
            .into_iter()
            .filter(|w| w.chars().count() > 1 && !STOP.contains(&w.as_str()))
            .collect();
        tt.sort();
        tt.dedup();
        if tt.is_empty() {
            continue;
        }
        let hit = tt.iter().filter(|w| cand_tokens.contains(*w)).count();
        best = best.max(hit as f64 / tt.len() as f64);
    }
    best
}

/// Puntaje 1..=100 de un release con audio latino, o `None` si no sirve
/// (no dice latino, es solo audio/archivo, o no es la obra pedida).
pub fn latino_score(cand: &TorrentCandidate, titles: &[String]) -> Option<u8> {
    let low = fold(&cand.title);
    let toks = tokens(&cand.title);

    if JUNK_PHRASES.iter().any(|j| low.contains(j)) || toks.iter().any(|t| t == "ost") {
        return None;
    }
    if !LATINO_MARKERS.iter().any(|m| low.contains(m)) {
        return None;
    }
    // "Latino" puede referirse solo a los subtítulos: audio original japonés o lista de multi-subs
    // sin una frase explícita de audio/doblaje latino -> no es audio latino.
    let has_strong = STRONG_PHRASES.iter().any(|p| low.contains(p));
    let jpn_audio = ["audio jpn", "audio japones", "audio japanese", "audio ja]", "jpn audio"]
        .iter()
        .any(|p| low.contains(p));
    let multi_subs = ["multi-sub", "multisub", "multi sub", "multiple subtitle"]
        .iter()
        .any(|p| low.contains(p));
    if !has_strong && (jpn_audio || multi_subs) {
        return None;
    }
    let overlap = best_overlap(&toks, titles);
    if overlap < 0.5 {
        return None;
    }
    if !title_matches_season_context(&cand.title, titles) {
        return None;
    }

    let mut pts: i32 = 30 + (overlap * 40.0).round() as i32;
    if has_strong {
        pts += 15;
    }
    // Trae además la pista original (japonés): más útil que un doblaje suelto
    if low.contains("dual") || low.contains("japones") || (low.contains("multi") && !multi_subs) {
        pts += 8;
    }
    pts += (cand.resolution_score.min(3) as i32) * 2;
    if cand.seeders >= 5 {
        pts += 5;
    } else if cand.seeders > 0 {
        pts += 2;
    }
    Some(pts.clamp(1, 100) as u8)
}

/// Texto apto para la búsqueda de Nyaa: sin signos, máx. 8 palabras.
fn clean_query(title: &str) -> String {
    title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .take(8)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Busca releases con audio latino para el anime (y episodio, si `episode > 0`).
/// Devuelve (release, puntaje) ordenado de mejor a peor. Vacío si no hay.
pub async fn search_latino_audio(
    titles: &[String],
    episode: i32,
) -> Result<Vec<(TorrentCandidate, u8)>, String> {
    let mut bases: Vec<String> = Vec::new();
    let mut seen_q: HashSet<String> = HashSet::new();
    for t in titles {
        let q = clean_query(t);
        if q.len() >= 3 && seen_q.insert(q.to_lowercase()) {
            bases.push(q);
        }
        if bases.len() >= 2 {
            break;
        }
    }
    if bases.is_empty() {
        return Err("Título vacío para la búsqueda de audio latino.".to_string());
    }

    let mut queries: Vec<String> = Vec::new();
    for (i, b) in bases.iter().enumerate() {
        queries.push(format!("{} latino", b));
        if i == 0 {
            queries.push(format!("{} doblaje latino", b));
        }
    }

    let client = crate::build_http_client(12)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<(TorrentCandidate, u8)> = Vec::new();
    let mut any_ok = false;
    let mut last_err = String::new();

    for q in &queries {
        match query_nyaa_rss_sorted(&client, q, "1_0", true).await {
            Ok(list) => {
                any_ok = true;
                for c in list {
                    if !seen.insert(c.info_hash.clone()) {
                        continue;
                    }
                    if episode > 0 && !title_matches_episode(&c.title, episode) {
                        continue;
                    }
                    if let Some(score) = latino_score(&c, titles) {
                        dlog!("[Latino] + {} pts: {}", score, c.title);
                        out.push((c, score));
                    }
                }
            }
            Err(e) => last_err = e,
        }
    }
    if !any_ok {
        return Err(last_err);
    }
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| b.0.seeders.cmp(&a.0.seeders)));
    dlog!("[Latino] {} fuentes con audio latino", out.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(title: &str, seeders: u32, res: u8) -> TorrentCandidate {
        TorrentCandidate {
            title: title.to_string(),
            magnet: String::new(),
            info_hash: String::new(),
            size_mb: 1500,
            seeders,
            resolution_score: res,
            spanish_score: 100,
        }
    }
    fn t(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn latino_solo_en_subtitulos_se_descarta() {
        let s = latino_score(
            &cand("[ItachiUchiha] The Yakuza's Guide to Babysitting S01 (Season 1) [BD 1080p][AV1 Opus][Audio JPN][Multi-Subs][ENG][ITA][SPA][SPA-LA][POR-BR] | Kumichou Musume to Sewagakari S1", 10, 3),
            &t(&["The Yakuza's Guide to Babysitting"]),
        );
        assert!(s.is_none(), "{:?}", s);
    }

    #[test]
    fn web_con_latino_en_el_titulo_sirve() {
        let s = latino_score(
            &cand("[Fluffyblock] Seitokai ni mo Ana wa Aru! - 01 [WEB 1080p H264 AAC Latino]", 10, 3),
            &t(&["Seitokai ni mo Ana wa Aru!"]),
        );
        assert!(s.is_some(), "{:?}", s);
    }

    #[test]
    fn doblaje_reciente_en_pack_sirve() {
        let s = latino_score(
            &cand("[Tinosoft] Lycoris Recoil Season 1 (Doblaje Latino) [HEVC x265 1080p][Dual Audio][Multiple Subtitle] (Batch)", 20, 3),
            &t(&["Lycoris Recoil"]),
        );
        assert!(s.unwrap() >= 80, "{:?}", s);
    }

    #[test]
    fn solo_audio_se_descarta() {
        let s = latino_score(
            &cand("Spy x Family Code: White (AC3 Stereo) Audio EspaÃ±ol Latino (solo audio / only audio)", 5, 0),
            &t(&["Spy x Family Code: White"]),
        );
        assert!(s.is_none());
        let s2 = latino_score(
            &cand("Spy x Family Code: White Audio Español Latino (only audio)", 5, 0),
            &t(&["Spy x Family Code: White"]),
        );
        assert!(s2.is_none());
    }

    #[test]
    fn archivo_sin_videos_se_descarta() {
        let s = latino_score(
            &cand("Archivo de Anime Onegai v0 (solo audio/subs/miniaturas, sin videos) (Español latino)", 9, 0),
            &t(&["Anime Onegai"]),
        );
        assert!(s.is_none());
    }

    #[test]
    fn sin_marca_latina_se_descarta() {
        let s = latino_score(
            &cand("[Erai-raws] Lycoris Recoil - 01 [1080p][Multiple Subtitle]", 30, 3),
            &t(&["Lycoris Recoil"]),
        );
        assert!(s.is_none());
    }

    #[test]
    fn otra_obra_se_descarta() {
        let s = latino_score(
            &cand("Kenyuu Densetsu Yaiba 1993 Audio Latino DVDRIP", 4, 1),
            &t(&["Lycoris Recoil"]),
        );
        assert!(s.is_none());
    }

    #[test]
    fn tildes_y_frase_explicita_puntuan_mas() {
        let titles = t(&["Hataraku Maou-sama!!"]);
        let fuerte = latino_score(
            &cand("Hataraku Maou-sama!! (Temporada 02) (Doblaje Latino) [1080p HEVC][Dual-Audio] (Batch)", 10, 3),
            &titles,
        )
        .unwrap();
        let suelto = latino_score(&cand("Hataraku Maou-sama!! latino 480p", 10, 1), &titles).unwrap();
        assert!(fuerte > suelto, "{} {}", fuerte, suelto);
    }

    #[test]
    fn consulta_limpia() {
        assert_eq!(clean_query("Spy x Family: Code White!"), "Spy x Family Code White");
    }
}
