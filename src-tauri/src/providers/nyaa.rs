use reqwest::Client;
use roxmltree::Document;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TorrentCandidate {
    pub title: String,
    pub magnet: String,
    pub info_hash: String,
    pub size_mb: u64,
    pub seeders: u32,
    pub resolution_score: u8,
    pub spanish_score: u8,
}

/// Convierte cadenas como "1.4 GiB" o "485.2 MiB" a megabytes para desempatar por ligereza en TVs
fn parse_nyaa_size_mb(raw_size: &str) -> u64 {
    let parts: Vec<&str> = raw_size.split_whitespace().collect();
    if parts.len() < 2 {
        return 9999;
    }
    let val: f64 = parts[0].parse().unwrap_or(9999.0);
    match parts[1].to_uppercase().as_str() {
        "GIB" | "GB" => (val * 1024.0) as u64,
        "MIB" | "MB" => val as u64,
        "KIB" | "KB" => (val / 1024.0) as u64,
        _ => 9999,
    }
}

/// Prioriza 1080p comprimido (WEB-DL/WEBRip/BDRip) sobre 720p, y deja BD Remux/ISO gigantes como respaldo
pub fn calculate_resolution_score(title: &str) -> u8 {
    let low = title.to_lowercase();
    if low.contains("remux") || low.contains("bdmv") || low.contains(".iso") {
        return 1;
    }
    if low.contains("1080p") || low.contains("1920x1080") {
        3
    } else if low.contains("720p") || low.contains("1280x720") {
        2
    } else if low.contains("480p") || low.contains("848x480") {
        0
    } else {
        1
    }
}

/// Rangos de episodios que menciona el título ("01 ~ 24", "1-48", "E25-E48", "001-190"):
/// (desde, hasta). No cuentan las resoluciones ("720-1080p"), los años ("2012-2015"),
/// "Season 1-4" / "Part 1-2" / "Vol.1-Vol.6" ni los rangos de menos de 4 episodios.
pub(crate) fn title_episode_ranges(title: &str) -> Vec<(i32, i32)> {
    let c: Vec<char> = title.to_lowercase().chars().collect();
    let n = c.len();
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        if !c[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && c[i].is_ascii_digit() {
            i += 1;
        }
        if i - start > 3 {
            continue;
        }
        // letras pegadas antes del número: nada o prefijo de episodio ("e", "ep", "eps")
        let mut p = start;
        let mut letters = String::new();
        while p > 0 && c[p - 1].is_ascii_alphabetic() {
            letters.insert(0, c[p - 1]);
            p -= 1;
        }
        if !matches!(letters.as_str(), "" | "e" | "ep" | "eps") {
            continue;
        }
        if p > 0 && c[p - 1].is_ascii_digit() {
            continue;
        }
        // palabra anterior ("season 1-4", "part 1-2", "vol.1-vol.6"): no son episodios
        let mut w = p;
        while w > 0 && (c[w - 1] == ' ' || c[w - 1] == '.') {
            w -= 1;
        }
        let mut word = String::new();
        let mut z = w;
        while z > 0 && c[z - 1].is_ascii_alphabetic() {
            word.insert(0, c[z - 1]);
            z -= 1;
        }
        if matches!(
            word.as_str(),
            "season" | "seasons" | "part" | "parts" | "vol" | "volume" | "cour" | "disc" | "s"
        ) {
            continue;
        }
        // separador "-", "~"
        let mut j = i;
        while j < n && c[j] == ' ' {
            j += 1;
        }
        if j >= n || !matches!(c[j], '-' | '~' | '–' | '—') {
            continue;
        }
        j += 1;
        while j < n && c[j] == ' ' {
            j += 1;
        }
        // prefijo opcional del segundo número ("E48")
        let mut q = j;
        while q < n && c[q].is_ascii_alphabetic() && q - j < 2 {
            q += 1;
        }
        let pre: String = c[j..q].iter().collect();
        if !matches!(pre.as_str(), "" | "e" | "ep") {
            continue;
        }
        let mut k = q;
        while k < n && c[k].is_ascii_digit() {
            k += 1;
        }
        let b_len = k - q;
        if b_len == 0 || b_len > 3 {
            continue;
        }
        // "720-1080p", "01-24v2", "4k": pegado a letras no es un rango de episodios
        if k < n && c[k].is_ascii_alphanumeric() {
            continue;
        }
        let a: i32 = c[start..i].iter().collect::<String>().parse().unwrap_or(0);
        let b: i32 = c[q..k].iter().collect::<String>().parse().unwrap_or(0);
        if b > a && b - a >= 3 && b <= 500 {
            out.push((a, b));
        }
    }
    out
}

/// ¿El título trae un rango de episodios que contiene `episode`?
fn episode_in_range(title: &str, episode: i32) -> bool {
    title_episode_ranges(title)
        .iter()
        .any(|&(a, b)| a <= episode && episode <= b)
}

/// Valida de forma 100% genérica que el torrent corresponda al episodio o sea un pack/película completa
pub fn title_matches_episode(title: &str, episode: i32) -> bool {
    let low = title.to_lowercase();

    // 1. Si es un pack explícito de temporada/serie, lo permitimos (torbox.rs seleccionará el archivo exacto)
    if low.contains("batch")
        || low.contains("complete")
        || low.contains("season")
        || low.contains("001-")
        || low.contains("01-")
        || low.contains("1~")
    {
        return true;
    }

    // 1b. Pack con rango de episodios que incluye el pedido ("01 ~ 24", "1-48", "E25-E48")
    if episode_in_range(title, episode) {
        return true;
    }

    // 2. Quitamos etiquetas técnicas/años para ver si el título menciona algún número de episodio suelto
    let cleaned = low
        .replace("1080p", " ")
        .replace("720p", " ")
        .replace("480p", " ")
        .replace("2160p", " ")
        .replace("10bit", " ")
        .replace("10-bit", " ")
        .replace("x264", " ")
        .replace("x265", " ")
        .replace("h264", " ")
        .replace("h265", " ")
        .replace("aac2.0", " ")
        .replace("5.1", " ")
        .replace("2.0", " ");

    // Detectamos tokens numéricos de episodio (ej. "06", "12", "1180", "e06", "ep06") ignorando años (1980..2030)
    let has_any_episode_number = cleaned.split(|c: char| !c.is_alphanumeric()).any(|tok| {
        let num_str = tok
            .strip_prefix("ep")
            .or_else(|| tok.strip_prefix('e'))
            .unwrap_or(tok);
        if let Ok(n) = num_str.parse::<i32>() {
            // Es un número de episodio si tiene 2-4 dígitos y no es un año de estreno
            tok.len() >= 2 && !(1970..=2035).contains(&n)
        } else {
            false
        }
    });

    // Si el torrent no tiene número de episodio (es una película o un BDrip de serie completa), lo permitimos
    if !has_any_episode_number {
        return true;
    }

    // 3. Si sí tiene números de episodio, exigimos que coincida exactamente con el episodio pedido
    let patterns = if episode >= 100 {
        vec![
            format!(" - {} ", episode),
            format!(" - {}[", episode),
            format!(" - {}(", episode),
            format!("ep{}", episode),
            format!("ep {}", episode),
            format!("e{}", episode),
            format!(" {} ", episode),
            format!(" {}[", episode),
            format!(" {}(", episode),
        ]
    } else {
        vec![
            format!(" - {:02}", episode),
            format!("e{:02}", episode),
            format!("ep{:02}", episode),
            format!("ep {:02}", episode),
            format!(" {:02} ", episode),
            format!(" {:02}[", episode),
            format!(" {:02}(", episode),
            format!("_{:02}_", episode),
        ]
    };

    patterns.iter().any(|p| low.contains(p))
}

/// Evita que al pedir Temporada 1 de una franquicia (ej. "Tokyo Ghoul") se cuelen secuelas (ej. ":Re", "Season 2", "Part 2")
pub fn title_matches_season_context(torrent_title: &str, requested_titles: &[String]) -> bool {
    let t_low = torrent_title.to_lowercase();
    let req_joined = requested_titles.join(" ").to_lowercase();

    // Si es un pack completo multi-temporada explícito, lo permitimos
    if t_low.contains("complete") || t_low.contains("s01-s") || t_low.contains("season 1-") {
        return true;
    }

    let sequel_markers = [
        "season 2",
        "season 3",
        "season 4",
        "season 5",
        "season 02",
        "season 03",
        "season 04",
        "season 05",
        "2nd season",
        "3rd season",
        "4th season",
        "s02",
        "s03",
        "s04",
        "s05",
        "part 2",
        "part 3",
        "cour 2",
        "ghoul:re",
        "ghoul-re",
        "ghoul - re",
        "ghoul re",
        "root a",
        "√a",
        "shippuden",
        "brotherhood",
        "alicization",
    ];

    for marker in sequel_markers {
        let torrent_has = t_low.contains(marker);
        let request_has = req_joined.contains(marker);
        // Si el torrent pertenece a una secuela que el usuario NO pidió, lo descartamos
        if torrent_has && !request_has {
            return false;
        }
    }

    // Numerales romanos de temporada ("Mob Psycho 100 III - 01"): palabra suelta, no substring
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_string())
            .collect()
    };
    let t_words = words(&t_low);
    let r_words = words(&req_joined);
    for roman in ["ii", "iii", "iv"] {
        let torrent_has = t_words.iter().any(|w| w == roman);
        let request_has = r_words.iter().any(|w| w == roman);
        if torrent_has && !request_has {
            return false;
        }
    }

    true
}
/// Calcula la probabilidad real de contener Español Latino/España (CR > MultiSub occidental > BILI > Inglés)
pub fn calculate_spanish_score(title: &str, category: &str) -> u8 {
    let low = title.to_lowercase();

    let is_bili = low.contains("bili") || low.contains("bilibili");
    let is_cr_or_western_sub = low.contains("erai-raws")
        || low.contains("puyasubs")
        || low.contains("came-esp")
        || low.contains("darkmahou")
        || low.contains(" cr ")
        || low.contains("[cr]")
        || low.contains("crunchyroll");

    let has_explicit_spanish = [
        "latino",
        "es-la",
        "es-419",
        "español",
        "espanol",
        "sub esp",
        "sub-esp",
        "subesp",
        "castellano",
        "[esp]",
        "(esp)",
        "[spa]",
        "(spa)",
    ]
    .iter()
    .any(|t| low.contains(t));

    let has_multisub = [
        "multisub",
        "multi-sub",
        "multi subs",
        "multi-subs",
        "[multi]",
        "(multi)",
        "multiple subtitle",
    ]
    .iter()
    .any(|t| low.contains(t));

    // Si el título enumera idiomas explícitos como [ENG][POR-BR][ARA] pero NO incluye [SPA] ni [ESP], no tiene español
    let lists_specific_langs_without_spanish =
        low.contains("[eng]") && low.contains("[ara]") && !has_explicit_spanish;

    // 1. Máxima prioridad (100): Español explícito o rip de Crunchyroll/Fansub Latino con MultiSub
    if has_explicit_spanish
        || (is_cr_or_western_sub && has_multisub && !lists_specific_langs_without_spanish)
    {
        return 100;
    }

    // 2. Alta prioridad (90): Multi-Subs de fuentes occidentales (Judas, DKB, VARYG, dragsterPS, AMZN, NF)
    if has_multisub && !is_bili && !lists_specific_langs_without_spanish {
        return 90;
    }
    // 3. Prioridad media-alta (75): Multi-Subs de BILI (Bilibili) o categoría 1_3 (Non-English)
    if (has_multisub && is_bili) || category == "1_3" {
        return 75;
    }

    // 4. Prioridad media (60): Grupos que suelen incluir softsubs múltiples sin etiquetar
    let multi_track_groups = [
        "erai-raws",
        "varyg",
        "judas",
        "dkb",
        "dragsterps",
        "ducksterps",
        "toonshub",
    ];
    if multi_track_groups.iter().any(|g| low.contains(g)) && !is_bili {
        return 60;
    }

    // 5. Prioridad baja (40): Dual-Audio
    if low.contains("dual") {
        return 40;
    }

    // 6. Último recurso (20): Releases solo inglés (SubsPlease, Ember) -> activarán traducción IA
    if low.contains("subsplease") || low.contains("ember") {
        return 20;
    }

    10
}

/// Normalización 100% genérica para cualquier título de anime
fn normalize_generic_title(raw: &str) -> Vec<String> {
    let mut results = Vec::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return results;
    }

    let sanitized = trimmed
        .chars()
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
        .join(" ");

    if !sanitized.is_empty() {
        results.push(sanitized.clone());
    }

    let tokens: Vec<&str> = sanitized.split_whitespace().collect();
    let structural_markers = [
        "season",
        "stage",
        "part",
        "cour",
        "arc",
        "chapter",
        "tv",
        "animation",
    ];
    let ordinals = ["1st", "2nd", "3rd", "4th", "5th", "6th", "7th", "final"];

    let mut cut_index = tokens.len();
    for (i, token) in tokens.iter().enumerate() {
        let low = token.to_lowercase();
        if i >= 2
            && (ordinals.contains(&low.as_str()) || structural_markers.contains(&low.as_str()))
        {
            cut_index = i;
            break;
        }
    }

    if cut_index < tokens.len() && cut_index >= 1 {
        let base_title = tokens[..cut_index].join(" ");
        if base_title.len() >= 3 {
            results.push(base_title);
        }
    }

    if let Some((before_colon, after_colon)) = trimmed.split_once(':') {
        // 1. Siempre agregamos la parte ANTES de ':' (ej. "Ninja Scroll: The Series" -> "Ninja Scroll")
        let pre = before_colon
            .chars()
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
            .join(" ");
        if pre.len() >= 4 {
            results.push(pre);
        }

        // 2. Solo agregamos la parte DESPUÉS de ':' si es un subtítulo real (nunca "The Series", "The Animation", etc.)
        let sub = after_colon
            .chars()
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
            .join(" ");

        let sub_low = sub.to_lowercase();
        let generic_subtitles = [
            "the series",
            "the animation",
            "the movie",
            "tv",
            "ova",
            "ona",
            "special",
            "part",
            "season",
        ];
        if sub.len() >= 6
            && !generic_subtitles
                .iter()
                .any(|g| sub_low == *g || sub_low.starts_with(g))
            && !ordinals.iter().any(|o| sub_low.starts_with(o))
            && !structural_markers.iter().any(|m| sub_low.starts_with(m))
        {
            results.push(sub);
        }
    }

    results.dedup();
    results
}

async fn query_nyaa_rss(
    client: &Client,
    query: &str,
    category: &str,
) -> Result<Vec<TorrentCandidate>, String> {
    query_nyaa_rss_sorted(client, query, category, false).await
}

/// Igual que `query_nyaa_rss`; con `by_seeders` Nyaa ordena por semillas (no por fecha).
pub(crate) async fn query_nyaa_rss_sorted(
    client: &Client,
    query: &str,
    category: &str,
    by_seeders: bool,
) -> Result<Vec<TorrentCandidate>, String> {
    let sort_suffix = if by_seeders { "&s=seeders&o=desc" } else { "" };
    let encoded_query = urlencoding::encode(query);
    let hosts = ["nyaa.si", "nyaa.land"];
    let mut last_err = String::new();

    for host in hosts {
        let url = format!(
            "https://{}/?page=rss&q={}&c={}&f=0{}",
            host, encoded_query, category, sort_suffix
        );

        let resp = match client
            .get(&url)
            .header(
                "Accept",
                "application/rss+xml, application/xml, text/xml, */*",
            )
            .header("Accept-Language", "es-ES,es;q=0.9,en;q=0.8")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                last_err = format!("Error de red con {}: {}", host, e);
                dlog!("[Nyaa Error] {}", last_err);
                continue;
            }
        };

        let status = resp.status();
        if !status.is_success() {
            last_err = format!("{} devolvió HTTP {}", host, status);
            dlog!("[Nyaa Error] {}", last_err);
            continue;
        }

        let xml_text = match resp.text().await {
            Ok(t) => t,
            Err(e) => {
                last_err = format!("Error leyendo XML de {}: {}", host, e);
                continue;
            }
        };

        let doc = match Document::parse(&xml_text) {
            Ok(d) => d,
            Err(e) => {
                last_err = format!(
                    "{} no devolvió un RSS válido (posible bloqueo/captcha): {}",
                    host, e
                );
                dlog!("[Nyaa Error] {}", last_err);
                continue;
            }
        };

        let mut candidates = Vec::new();
        for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
            let title = item
                .children()
                .find(|n| n.has_tag_name("title"))
                .and_then(|n| n.text())
                .unwrap_or_default()
                .to_string();

            let info_hash = item
                .children()
                .find(|n| n.tag_name().name() == "infoHash")
                .and_then(|n| n.text())
                .unwrap_or_default()
                .to_lowercase();

            let size_str = item
                .children()
                .find(|n| n.tag_name().name() == "size")
                .and_then(|n| n.text())
                .unwrap_or_default();

            let seeders = item
                .children()
                .find(|n| n.tag_name().name() == "seeders")
                .and_then(|n| n.text())
                .and_then(|s| s.trim().parse::<u32>().ok())
                .unwrap_or(1);

            if !title.is_empty() && !info_hash.is_empty() {
                let spanish_score = calculate_spanish_score(&title, category);
                let resolution_score = calculate_resolution_score(&title);
                let size_mb = parse_nyaa_size_mb(size_str);
                let magnet = format!(
                    "magnet:?xt=urn:btih:{}&dn={}",
                    info_hash,
                    urlencoding::encode(&title)
                );

                candidates.push(TorrentCandidate {
                    title,
                    info_hash,
                    magnet,
                    spanish_score,
                    resolution_score,
                    size_mb,
                    seeders,
                });
            }
        }

        dlog!(
            "[Nyaa OK] {} -> '{}' devolvió {} resultados",
            host,
            query,
            candidates.len()
        );
        return Ok(candidates);
    }

    Err(last_err)
}

/// Números de temporada que menciona un título ("season 2", "season 02", "2nd season", "s02").
fn season_numbers_in(low: &str) -> Vec<i32> {
    let mut out = Vec::new();
    let mut rest = low;
    while let Some(pos) = rest.find("season ") {
        let after = &rest[pos + 7..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if let Ok(n) = digits.parse::<i32>() {
            out.push(n);
        }
        rest = after;
    }
    for (ord, n) in [
        ("1st season", 1),
        ("2nd season", 2),
        ("3rd season", 3),
        ("4th season", 4),
        ("5th season", 5),
    ] {
        if low.contains(ord) {
            out.push(n);
        }
    }
    for w in low.split(|c: char| !c.is_alphanumeric()) {
        if let Some(d) = w.strip_prefix('s') {
            if d.len() == 2 {
                if let Ok(n) = d.parse::<i32>() {
                    out.push(n);
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Pack que reúne varias temporadas ("S01-S05", "Season 1 + 2", "Seasons 1-3").
pub fn is_multi_season_pack_title(title: &str) -> bool {
    let low = title.to_lowercase();
    if season_numbers_in(&low).len() >= 2 {
        return true;
    }
    low.contains("seasons ")
        || low.contains("season 1 +")
        || low.contains("season 1+")
        || low.contains("season 1 &")
}

/// Temporada (>= 2) que pide el usuario según los títulos de búsqueda; None = temporada 1 o sin marca.
fn detect_requested_season(titles: &[String]) -> Option<i32> {
    for t in titles.iter().take(3) {
        let nums = season_numbers_in(&t.to_lowercase());
        if let Some(n) = nums.iter().copied().find(|n| *n >= 2) {
            return Some(n);
        }
    }
    None
}

/// ¿Aparece " - 11" (episodio suelto) en el título? Los rangos "01-12" no cuentan.
fn has_dash_episode(low: &str) -> bool {
    let mut rest = low;
    while let Some(pos) = rest.find(" - ") {
        let after = &rest[pos + 3..];
        let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && digits.len() <= 4 {
            let next = after[digits.len()..].chars().next();
            if !matches!(next, Some('-') | Some('~')) {
                return true;
            }
        }
        rest = after;
    }
    false
}

/// Pack (batch) que cubre la temporada pedida. Solo se usa en la búsqueda de packs.
fn is_season_pack_for(title: &str, season: Option<i32>) -> bool {
    let low = title.to_lowercase();
    let explicit = low.contains("batch") || low.contains("complete") || low.contains("season pack");
    if !explicit && !(low.contains("season") && !has_dash_episode(&low)) {
        return false;
    }
    let nums = season_numbers_in(&low);
    match season {
        Some(n) => {
            if nums.is_empty() {
                // Serie completa sin número de temporada: se admite solo si dice batch/complete
                return explicit;
            }
            let in_range = nums.len() >= 2 && nums[0] <= n && n <= nums[nums.len() - 1];
            nums.contains(&n) || in_range
        }
        None => nums.is_empty() || nums.contains(&1),
    }
}

/// Consultas de packs del modo clásico. Las 5 de siempre usan el primer título; además
/// "Batch" y "Complete" se repiten con el segundo título (p. ej. el romaji), porque muchos
/// packs ("[Erai-raws] Kekkai Sensen - 01 ~ 12 [BATCH]") no llevan el título en inglés.
/// Solo suma consultas al final: el orden y el contenido de las anteriores no cambian.
fn classic_batch_queries(variants: &[String]) -> Vec<String> {
    let Some(primary) = variants.first() else {
        return Vec::new();
    };
    let mut q = vec![
        format!("{} Batch", primary),
        format!("{} Complete", primary),
        format!("{} Judas", primary),
        format!("{} \"Anime Time\"", primary),
        format!("{} AnimeRG", primary),
    ];
    if let Some(second) = variants.get(1) {
        if second != primary {
            for extra in [format!("{} Batch", second), format!("{} Complete", second)] {
                if !q.contains(&extra) {
                    q.push(extra);
                }
            }
        }
    }
    q
}

pub async fn search_anime_generic(
    titles: &[String],
    episode: i32,
    year: Option<i32>,
) -> Result<Vec<TorrentCandidate>, String> {
    let client = crate::build_http_client(15)?;
    let is_classic = year.map(|y| y <= 2015).unwrap_or(false);

    let mut all_variants = Vec::new();
    for raw_title in titles {
        for v in normalize_generic_title(raw_title) {
            if v.len() >= 5 && !all_variants.contains(&v) {
                all_variants.push(v);
            }
        }
    }
    let ep_classic = if episode >= 100 {
        format!("{}", episode)
    } else {
        format!("{:02}", episode)
    };

    let mut combined = Vec::new();
    let mut seen_hashes = HashSet::new();
    let mut last_network_error: Option<String> = None;

    // 1. Consultas por episodio (en clásicos usamos 2 variantes principales para dejar espacio a packs)
    let variant_limit = if is_classic { 2 } else { 4 };
    let mut queries_to_try: Vec<String> = Vec::new();
    for variant in all_variants.iter().take(variant_limit) {
        queries_to_try.push(format!("{} {}", variant, ep_classic));
    }

    for raw_t in titles.iter().take(2) {
        let low_t = raw_t.to_lowercase();
        let season_num = if low_t.contains("season 2")
            || low_t.contains("2nd season")
            || low_t.ends_with(" 2")
        {
            Some(2)
        } else if low_t.contains("season 3")
            || low_t.contains("3rd season")
            || low_t.ends_with(" 3")
        {
            Some(3)
        } else if low_t.contains("season 4")
            || low_t.contains("4th season")
            || low_t.ends_with(" 4")
        {
            Some(4)
        } else {
            None
        };

        if let Some(s_num) = season_num {
            if let Some(base_clean) = normalize_generic_title(raw_t).into_iter().last() {
                queries_to_try.push(format!("{} S{:02}E{:02}", base_clean, s_num, episode));
            }
        }
    }
    queries_to_try.dedup();

    for q in queries_to_try {
        match query_nyaa_rss(&client, &q, "1_0").await {
            Ok(items) => {
                for item in items {
                    if title_matches_episode(&item.title, episode)
                        && title_matches_season_context(&item.title, titles)
                        && seen_hashes.insert(item.info_hash.clone())
                    {
                        combined.push(item);
                    }
                }
            }
            Err(e) => {
                last_network_error = Some(e);
            }
        }

        // En modernos cortamos si ya tenemos español; en clásicos siempre buscamos packs también
        // (no se corta antes de probar todas las variantes del título: el romaji, p. ej.
        // "Steel Ball Run - 11" de Erai-raws, solo aparece con su propia consulta)
        if !is_classic && combined.len() >= 12 && combined.iter().any(|c| c.spanish_score >= 90) {
            break;
        }
    }

    // 1b. Packs de temporada: su título no lleva número de episodio, así que las consultas
    // anteriores ("Título 11") nunca los devuelven. Se piden ordenados por semillas y solo se
    // SUMAN a lo ya encontrado; no se quita ni se reordena nada de lo anterior.
    if !is_classic && episode > 0 {
        let season = detect_requested_season(titles);
        let mut pack_queries: Vec<String> = Vec::new();
        for v in all_variants.iter().take(2) {
            match season {
                Some(n) => pack_queries.push(format!("{} Season {:02}", v, n)),
                None => pack_queries.push(format!("{} Batch", v)),
            }
        }
        pack_queries.dedup();
        for pq in pack_queries {
            match query_nyaa_rss_sorted(&client, &pq, "1_0", true).await {
                Ok(items) => {
                    for item in items.into_iter().take(15) {
                        if is_season_pack_for(&item.title, season)
                            && title_matches_season_context(&item.title, titles)
                            && seen_hashes.insert(item.info_hash.clone())
                        {
                            dlog!("[Nyaa Packs] + {}", item.title);
                            combined.push(item);
                        }
                    }
                }
                Err(e) => dlog!("[Nyaa Packs] '{}' falló: {}", pq, e),
            }
        }
    }

    // 2. Modo Clásico (<= 2015): búsqueda dirigida a packs completos y grupos de re-encode
    if is_classic {
        if let Some(primary_title) = all_variants.first() {
            dlog!(
                "[Nyaa Modo Clásico ({})] Buscando batches para: {}",
                year.unwrap_or(0),
                primary_title
            );
            let classic_queries = classic_batch_queries(&all_variants);

            for cq in classic_queries {
                match query_nyaa_rss(&client, &cq, "1_0").await {
                    Ok(items) => {
                        for item in items.into_iter().take(25) {
                            if title_matches_episode(&item.title, episode)
                                && title_matches_season_context(&item.title, titles)
                                && seen_hashes.insert(item.info_hash.clone())
                            {
                                combined.push(item);
                            }
                        }
                    }
                    Err(e) => {
                        last_network_error = Some(e);
                    }
                }
            }
        }
    }

    // 3. Respaldo genérico para OVAs/Specials/Packs antiguos (ampliado a take(65))
    if !combined.iter().any(|c| c.spanish_score >= 85) {
        if let Some(primary_title) = all_variants.first() {
            dlog!(
                "[Nyaa Fallback] Buscando packs/OVAs por título completo: {}",
                primary_title
            );
            match query_nyaa_rss(&client, primary_title, "1_0").await {
                Ok(items) => {
                    for item in items.into_iter().take(65) {
                        if title_matches_episode(&item.title, episode)
                            && title_matches_season_context(&item.title, titles)
                            && seen_hashes.insert(item.info_hash.clone())
                        {
                            combined.push(item);
                        }
                    }
                }
                Err(e) => {
                    last_network_error = Some(e);
                }
            }
        }
    }

    if combined.is_empty() {
        if let Some(err) = last_network_error {
            return Err(format!("No se pudo consultar Nyaa: {}", err));
        }
    }

    // Ordenamos: 1° mayor puntuación en español, 2° mejor resolución (1080p > 720p > 480p), 3° archivo más ligero
    combined.sort_by(|a, b| {
        b.spanish_score
            .cmp(&a.spanish_score)
            .then_with(|| b.resolution_score.cmp(&a.resolution_score))
            .then_with(|| a.size_mb.cmp(&b.size_mb))
    });

    for c in combined.iter().take(5) {
        dlog!(
            "[Nyaa Ranking] Score: {} | Res: {} | {} MB | {}",
            c.spanish_score, c.resolution_score, c.size_mb, c.title
        );
    }

    Ok(combined)
}

#[cfg(test)]
mod range_tests {
    use super::*;

    #[test]
    fn ranges_that_contain_the_episode() {
        for (t, ep) in [
            ("[Erai-raws] JoJo no Kimyou na Bouken - Stardust Crusaders - 01 ~ 24 [1080p][Multiple Subtitle]", 5),
            ("[Fate-Subs] Le Bizzarre Avventure di JoJo - Stardust Crusaders 1-48", 30),
            ("[KaiDubs] JoJo's Bizarre Adventure Stardust Crusaders - 18-44 [Closed Captions]", 30),
            ("[Meakes] JoJo's Bizarre Adventure S02 E25-E48 | Stardust Crusaders (BD Remux 1080p)", 30),
            ("Show [Sergio00166] 001-190 (S01-S05) (BD 1080p AV1 OPUS)", 120),
            ("[Group] Show - 01-12 [1080p]", 12),
        ] {
            assert!(episode_in_range(t, ep), "debía aceptar ep {}: {}", ep, t);
        }
    }

    #[test]
    fn ranges_that_do_not_contain_the_episode() {
        assert!(!episode_in_range("[Erai-raws] Show - 01 ~ 24 [1080p]", 30));
        assert!(!episode_in_range("[KaiDubs] Show - 18-44 [CC]", 5));
        assert!(!episode_in_range("[Group] Show - 25 ~ 48 [1080p]", 1));
    }

    #[test]
    fn not_episode_ranges() {
        for t in [
            "[Group] Show [720-1080p] [x265-10bit]",
            "[Cleo] Show (2012-2015) [Dual Audio 10bit BD1080p][HEVC-x265]",
            "[BDMV] Show S2 [Vol.1-Vol.6 Fin] [JP]",
            "[Judas] Show (Seasons 1-4 + OVAs) [BD 1080p]",
            "[RH] Show - 22-24 END [BDRip]",
            "[Group] Show Part 1-4 [1080p]",
            "[Group] Show S01-S05 [1080p]",
            "[Group] Show 01-24v2 [1080p]",
        ] {
            assert!(title_episode_ranges(t).is_empty(), "no es rango: {}", t);
        }
    }
}

#[cfg(test)]
mod classic_queries_tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn keeps_the_original_five_in_order() {
        let q = classic_batch_queries(&v(&["Blood Blockade Battlefront"]));
        assert_eq!(
            q,
            vec![
                "Blood Blockade Battlefront Batch",
                "Blood Blockade Battlefront Complete",
                "Blood Blockade Battlefront Judas",
                "Blood Blockade Battlefront \"Anime Time\"",
                "Blood Blockade Battlefront AnimeRG",
            ]
        );
    }

    #[test]
    fn adds_batch_and_complete_for_the_second_title() {
        let q = classic_batch_queries(&v(&["Blood Blockade Battlefront", "Kekkai Sensen"]));
        assert_eq!(q.len(), 7);
        assert_eq!(q[0], "Blood Blockade Battlefront Batch");
        assert_eq!(q[5], "Kekkai Sensen Batch");
        assert_eq!(q[6], "Kekkai Sensen Complete");
    }

    #[test]
    fn no_duplicates_and_no_titles() {
        assert_eq!(classic_batch_queries(&v(&["Beck", "Beck"])).len(), 5);
        assert!(classic_batch_queries(&[]).is_empty());
    }
}
