//! MODO PELÍCULA / OVA / ESPECIAL: puntaje propio para las fuentes.
//! El puntaje de series (`calculate_statistical_score`) castiga justo lo que una película trae
//! ("movie 01", archivos grandes) y premia los batch; aquí se puntúa sin esas reglas.
//! Solo se usa cuando el frontend marca la obra como película/OVA/especial de 1 episodio.

use crate::providers::nyaa::TorrentCandidate;

const STOP: [&str; 5] = ["the", "movie", "film", "a", "of"];
const MOVIE_WORDS: [&str; 6] = [
    "movie", "film", "gekijouban", "pelicula", "película", "theatrical",
];

fn tokens(s: &str) -> Vec<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(|t| t.to_string())
        .collect()
}

/// Mayor fracción de palabras de algún título (sin palabras vacías) presentes en el candidato.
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

/// Porcentaje (1..=100) de una fuente para una película/OVA/especial.
/// `media_format`: "MOVIE", "OVA" o "SPECIAL" (cambia solo si las OVA se castigan o no).
pub fn movie_pct(cand: &TorrentCandidate, titles: &[String], media_format: Option<&str>) -> u8 {
    let low = cand.title.to_lowercase();
    let toks = tokens(&low);
    let has_movie_word = toks.iter().any(|t| MOVIE_WORDS.contains(&t.as_str()));
    let mut pts: i32 = 20;

    // Parecido con los títulos de la obra
    pts += (best_overlap(&toks, titles) * 40.0).round() as i32;

    // Dice que es película
    if has_movie_word {
        pts += 20;
    }

    // Español (el puntaje ya viene calculado por el proveedor)
    if cand.spanish_score >= 90 {
        pts += 15;
    } else if cand.spanish_score >= 70 {
        pts += 8;
    }

    // Resolución y semillas, poco peso
    pts += (cand.resolution_score.min(3) as i32) * 2;
    if cand.seeders >= 5 {
        pts += 5;
    } else if cand.seeders > 0 {
        pts += 2;
    }

    // Lo que NO es la película (si el título ya dice movie/film, no se castiga)
    if !has_movie_word {
        // Arco de TV / rango de episodios: es la serie, no la película
        if toks.iter().any(|t| t == "tv") {
            pts -= 35;
        }
        if crate::providers::nyaa::title_episode_ranges(&cand.title)
            .iter()
            .any(|(a, b)| b - a >= 2)
        {
            pts -= 30;
        }
        // Pack de temporadas sin mención de película
        if toks.iter().any(|t| t == "season" || t == "seasons" || t == "batch" || t == "complete") {
            pts -= 20;
        }
        // OVA / bonus / especial cuando lo pedido es una película
        if media_format == Some("MOVIE")
            && toks
                .iter()
                .any(|t| matches!(t.as_str(), "ova" | "oad" | "bonus" | "special" | "specials"))
        {
            pts -= 30;
        }
    }

    pts.clamp(1, 100) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(title: &str, seeders: u32, es: u8) -> TorrentCandidate {
        TorrentCandidate {
            title: title.to_string(),
            magnet: String::new(),
            info_hash: String::new(),
            size_mb: 1500,
            seeders,
            resolution_score: 3,
            spanish_score: es,
        }
    }
    fn t(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn pelicula_real_gana_al_arco_de_tv() {
        let titles = t(&["Demon Slayer -Kimetsu no Yaiba- The Movie: Mugen Train", "Kimetsu no Yaiba: Mugen Ressha-hen"]);
        let movie = movie_pct(&cand("[Judas] Kimetsu no Yaiba (Demon Slayer) - Movie 01 - Mugen Train [1080p]", 18, 0), &titles, Some("MOVIE"));
        let tv = movie_pct(&cand("[Erai-raws] Kimetsu no Yaiba - Mugen Ressha Hen (TV) - 01 ~ 07 [1080p][Multiple Subtitle]", 11, 90), &titles, Some("MOVIE"));
        assert!(movie > tv + 20, "movie {} tv {}", movie, tv);
    }

    #[test]
    fn pack_con_movie_no_se_castiga() {
        let titles = t(&["No Game, No Life Zero"]);
        let pack = movie_pct(&cand("[Judas] No Game No Life (Season 1 + Movie) [BD 1080p]", 48, 0), &titles, Some("MOVIE"));
        assert!(pack >= 60, "pack {}", pack);
    }

    #[test]
    fn ova_bonus_no_es_la_pelicula() {
        let titles = t(&["Konosuba: Legend of Crimson"]);
        let ova = movie_pct(&cand("[Judas] Konosuba 3 Bonus Stage - OVA 01 [1080p]", 5, 0), &titles, Some("MOVIE"));
        let mov = movie_pct(&cand("[Group] Konosuba Legend of Crimson Movie [1080p]", 5, 0), &titles, Some("MOVIE"));
        assert!(mov > ova + 20, "mov {} ova {}", mov, ova);
    }

    #[test]
    fn rango_no_aplica_a_ova_cuando_se_pide_ova() {
        let titles = t(&["Some Show OVA"]);
        let p = movie_pct(&cand("[G] Some Show OVA [1080p]", 3, 0), &titles, Some("OVA"));
        assert!(p >= 50, "p {}", p);
    }
}
