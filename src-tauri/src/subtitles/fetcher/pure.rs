//! Parte "pura" de los subtítulos: lectura de cues, análisis de calidad, codificación, MKV y lógica de IA.
//! Usa solo `std` (así se puede probar sin red).

// Esta parte no necesita nada de afuera; la línea queda para los tests de abajo.
#[allow(unused_imports)]
use super::*;

// ==PURE-BEGIN==
// Todo lo de esta sección usa solo `std` (así se puede probar sin compilar el proyecto).

/// Magic bytes de un archivo .xz (Animetosho guarda adjuntos comprimidos así)
pub(crate) const XZ_MAGIC: [u8; 6] = [0xFD, 0x37, 0x7A, 0x58, 0x5A, 0x00];

pub(crate) fn spanish_sub_priority(lang: &str, label: &str) -> u8 {
    let l = lang.to_lowercase();
    let t = label.to_lowercase();
    if t.contains("spain") || t.contains("españa") || t.contains("castellano") {
        return 40;
    }
    // Nota: antes se usaba `l.contains("la")`, pero eso también coincidía con
    // idiomas como "lav" (letón) o "lao". Ahora solo códigos tipo "es-LA".
    // OpenSubtitles usa "spl" para español latino y "spa" para español genérico
    if l == "spl"
        || l.contains("419")
        || l.contains("mx")
        || l.ends_with("-la")
        || l.ends_with("_la")
        || t.contains("latin")
        || t.contains("latino")
    {
        return 100;
    }
    // Otras formas de decir "español" según el proveedor (ISO 639-1/2 y variantes)
    if matches!(l.as_str(), "spa" | "es" | "esp" | "spn" | "sp" | "lat" | "es-es" | "es_es")
        || l.starts_with("es-")
        || l.starts_with("es_")
        || t.contains("spanish")
        || t.contains("español")
        || t.contains("espanol")
        || t.contains("latam")
    {
        return 80;
    }
    0
}

// ───────────────────────── Parseo de subtítulos ─────────────────────────

#[derive(Debug, Clone)]
pub struct Cue {
    pub start_ms: i64,
    pub end_ms: i64,
    pub text: String,
}

/// "HH:MM:SS,mmm" | "HH:MM:SS.mmm" | "MM:SS.mmm" | "H:MM:SS.cc" (ASS)
pub(crate) fn parse_ts(s: &str) -> Option<i64> {
    let s = s.trim().replace(',', ".");
    let parts: Vec<&str> = s.split(':').collect();
    let (h, m, sec) = match parts.len() {
        3 => (parts[0], parts[1], parts[2]),
        2 => ("0", parts[0], parts[1]),
        _ => return None,
    };
    let h: i64 = h.trim().parse().ok()?;
    let m: i64 = m.trim().parse().ok()?;
    let sec: f64 = sec.trim().parse().ok()?;
    Some(((h * 3600 + m * 60) as f64 * 1000.0 + sec * 1000.0).round() as i64)
}

/// Quita etiquetas <i>, {\an8}, saltos \N, etc.
pub(crate) fn strip_markup(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut in_angle = false;
    let mut in_brace = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if in_brace {
            if c == '}' {
                in_brace = false;
            }
        } else if in_angle {
            if c == '>' {
                in_angle = false;
            }
        } else {
            match c {
                '{' => in_brace = true,
                '<' => in_angle = true,
                '\\' if i + 1 < chars.len() && matches!(chars[i + 1], 'N' | 'n' | 'h') => {
                    out.push(' ');
                    i += 1;
                }
                _ => out.push(c),
            }
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn parse_cues(text: &str, ext: &str) -> Vec<Cue> {
    let mut cues = Vec::new();
    if ext == "ass" {
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix("Dialogue:") else {
                continue;
            };
            let f: Vec<&str> = rest.splitn(10, ',').collect();
            if f.len() < 10 {
                continue;
            }
            let style = f[3].to_lowercase();
            if style.contains("sign") || style.contains("song") || style.contains("karaoke") {
                continue;
            }
            if f[9].contains("\\p1") {
                continue; // dibujo vectorial
            }
            let (Some(st), Some(en)) = (parse_ts(f[1]), parse_ts(f[2])) else {
                continue;
            };
            let t = strip_markup(f[9]);
            if !t.is_empty() {
                cues.push(Cue {
                    start_ms: st,
                    end_ms: en,
                    text: t,
                });
            }
        }
        return cues;
    }

    let lines: Vec<&str> = text.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        if let Some((a, b)) = lines[i].split_once("-->") {
            let st = parse_ts(a);
            let en = parse_ts(b.split_whitespace().next().unwrap_or(""));
            i += 1;
            let mut buf: Vec<&str> = Vec::new();
            while i < lines.len() && !lines[i].trim().is_empty() {
                buf.push(lines[i]);
                i += 1;
            }
            if let (Some(st), Some(en)) = (st, en) {
                let t = strip_markup(&buf.join(" "));
                if !t.is_empty() {
                    cues.push(Cue {
                        start_ms: st,
                        end_ms: en,
                        text: t,
                    });
                }
            }
        } else {
            i += 1;
        }
    }
    cues
}

// ───────────────────────── Análisis de calidad ─────────────────────────

pub(crate) const ES_WORDS: &[&str] = &[
    "de", "la", "que", "el", "en", "y", "los", "se", "del", "las", "un", "por", "con", "no", "una",
    "su", "para", "es", "al", "lo", "como", "más", "pero", "sí", "me", "te", "qué", "está", "yo",
    "tú", "muy", "ya", "todo", "esto", "eso", "fue", "ser", "hay", "si", "le", "nos", "mi", "tu",
    "estoy", "bien", "porque", "cuando", "aquí", "ahora", "nada", "algo", "también",
];
pub(crate) const EN_WORDS: &[&str] = &[
    "the", "and", "you", "to", "is", "of", "that", "it", "in", "this", "i", "are", "was", "for",
    "not", "with", "he", "she", "we", "they", "have", "what", "my", "your", "do", "don't", "just",
    "be",
];
/// Palabras que existen en portugués pero no en español
pub(crate) const PT_WORDS: &[&str] = &[
    "não", "você", "vocês", "obrigado", "obrigada", "então", "também", "são", "muito", "isso",
    "estou", "pra", "ainda", "mas",
];
pub(crate) const SPAIN_WORDS: &[&str] = &[
    "vosotros", "vosotras", "vale", "tío", "tía", "joder", "coño", "ostras", "mola", "guay",
    "habéis", "tenéis", "sois", "estáis", "os",
];
pub(crate) const LATAM_WORDS: &[&str] = &[
    "ustedes", "ahorita", "órale", "chido", "carajo", "bacán", "pibe", "gringo", "celular",
    "chévere",
];

#[derive(Debug, Clone, Default)]
pub struct TextStats {
    pub words: usize,
    pub es: usize,
    pub en: usize,
    pub pt: usize,
    pub spain: usize,
    pub latam: usize,
    pub mojibake: usize,
}

/// Cuenta secuencias típicas de texto UTF-8 leído como Latin-1 ("Ã±", "â€™", "�")
pub fn count_mojibake(text: &str) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let mut n = 0;
    for (i, &c) in chars.iter().enumerate() {
        if c == '\u{FFFD}' {
            n += 1;
        } else if (c == 'Ã' || c == 'Â') && i + 1 < chars.len() {
            let nx = chars[i + 1] as u32;
            if (0x80..=0xBF).contains(&nx) {
                n += 1;
            }
        } else if c == 'â' && i + 2 < chars.len() && chars[i + 1] == '€' {
            n += 1;
        }
    }
    n
}

/// Si el texto es UTF-8 que alguien leyó como Latin-1, lo repara
pub fn fix_mojibake(text: &str) -> Option<String> {
    if !text.chars().all(|c| (c as u32) < 256) {
        return None;
    }
    let bytes: Vec<u8> = text.chars().map(|c| c as u8).collect();
    String::from_utf8(bytes).ok()
}

pub fn text_stats(cues: &[Cue], raw_text: &str) -> TextStats {
    let mut st = TextStats::default();
    st.mojibake = count_mojibake(raw_text);
    for cue in cues.iter().take(1500) {
        let low = cue.text.to_lowercase();
        for w in low.split(|c: char| !(c.is_alphabetic() || c == '\'')) {
            if w.is_empty() {
                continue;
            }
            st.words += 1;
            if ES_WORDS.contains(&w) {
                st.es += 1;
            }
            if EN_WORDS.contains(&w) {
                st.en += 1;
            }
            if PT_WORDS.contains(&w) || w.contains('ç') || w.ends_with("ões") {
                st.pt += 1;
            }
            if SPAIN_WORDS.contains(&w) {
                st.spain += 1;
            }
            if LATAM_WORDS.contains(&w) {
                st.latam += 1;
            }
        }
    }
    st
}

#[derive(Debug, Clone)]
pub struct Judged {
    pub score: u8,
    pub label: String,
    pub notes: Vec<String>,
}

pub fn judge(
    stats: &TextStats,
    cues: &[Cue],
    video_secs: Option<f64>,
    exact: bool,
    prio: u8,
) -> Judged {
    let mut score: i32 = 60;
    let mut notes: Vec<String> = Vec::new();

    if prio >= 100 {
        score += 10;
    } else if prio >= 80 {
        score += 5;
    }

    let words = stats.words.max(1) as f64;
    let es = stats.es as f64 / words;
    let en = stats.en as f64 / words;
    let pt = stats.pt as f64 / words;

    if stats.words < 30 {
        score -= 30;
        notes.push("Casi no tiene texto".to_string());
    }
    if en > es * 1.2 && en > 0.10 {
        score -= 70;
        notes.push("Parece estar en inglés".to_string());
    } else if pt > 0.015 && stats.pt >= 5 {
        score -= 70;
        notes.push("Parece portugués".to_string());
    } else if es < 0.12 {
        score -= 55;
        notes.push("No parece español".to_string());
    }
    if stats.mojibake > 3 {
        score -= 25;
        notes.push("Caracteres rotos (mala codificación)".to_string());
    }

    if let Some(v) = video_secs {
        if v > 60.0 && !cues.is_empty() {
            let last = cues.iter().map(|c| c.end_ms).max().unwrap_or(0) as f64 / 1000.0;
            let ratio = last / v;
            if ratio > 1.08 {
                score -= 30;
                notes.push(format!(
                    "Dura más que tu video ({:.0}%): probable otra versión",
                    ratio * 100.0
                ));
            } else if ratio < 0.5 {
                score -= 20;
                notes.push("Termina muy pronto (¿incompleto o de otra versión?)".to_string());
            } else if ratio >= 0.75 {
                score += 8;
            }
        }
    }

    if exact {
        score += 20;
    }

    let label = if prio == 40 && stats.latam <= stats.spain {
        "Español (España)"
    } else if prio >= 100 || stats.latam > stats.spain {
        "Español Latino"
    } else if stats.spain >= 2 && stats.spain > stats.latam {
        "Español (España)"
    } else {
        "Español"
    };

    Judged {
        score: score.clamp(0, 100) as u8,
        label: label.to_string(),
        notes,
    }
}

/// 3 líneas de diálogo repartidas por el archivo, para reconocerlo de un vistazo
pub fn preview_lines(cues: &[Cue]) -> Vec<String> {
    let n = cues.len();
    if n == 0 {
        return Vec::new();
    }
    let mut idxs = vec![n / 4, n / 2, (3 * n) / 4];
    idxs.dedup();
    idxs.iter()
        .map(|&i| {
            let t = &cues[i.min(n - 1)].text;
            if t.chars().count() > 90 {
                let cut: String = t.chars().take(90).collect();
                format!("{}…", cut)
            } else {
                t.clone()
            }
        })
        .collect()
}

// ───────────────────────── Codificación / formato ─────────────────────────

/// Convierte a UTF-8 si el archivo viene en UTF-16 o Latin-1 / Windows-1252
pub(crate) fn to_utf8(data: Vec<u8>) -> Vec<u8> {
    if data.len() >= 2
        && ((data[0] == 0xFF && data[1] == 0xFE) || (data[0] == 0xFE && data[1] == 0xFF))
    {
        let le = data[0] == 0xFF;
        let units: Vec<u16> = data[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return String::from_utf16_lossy(&units).into_bytes();
    }
    if std::str::from_utf8(&data).is_ok() {
        return data;
    }
    data.iter()
        .map(|&b| match b {
            0x85 => '\u{2026}',
            0x91 => '\u{2018}',
            0x92 => '\u{2019}',
            0x93 => '\u{201C}',
            0x94 => '\u{201D}',
            0x96 => '\u{2013}',
            0x97 => '\u{2014}',
            _ => b as char,
        })
        .collect::<String>()
        .into_bytes()
}

/// Bytes crudos -> texto UTF-8 limpio (sin BOM, con mojibake reparado)
pub fn decode_subtitle(content: Vec<u8>) -> String {
    let bytes = to_utf8(content);
    let mut s = String::from_utf8_lossy(&bytes).to_string();
    s = s.trim_start_matches('\u{feff}').to_string();
    if count_mojibake(&s) > 3 {
        if let Some(fixed) = fix_mojibake(&s) {
            s = fixed;
        }
    }
    s
}

/// Detecta el formato por contenido; si no se reconoce, usa la pista (ass / vtt / srt)
pub(crate) fn sniff_ext(content: &[u8], hint: &'static str) -> &'static str {
    let head = String::from_utf8_lossy(&content[..content.len().min(2048)]).to_lowercase();
    if head.contains("[script info]") || head.contains("[events]") {
        "ass"
    } else if head
        .trim_start_matches('\u{feff}')
        .trim_start()
        .starts_with("webvtt")
    {
        "vtt"
    } else {
        hint
    }
}

pub(crate) fn looks_like_html(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]).to_lowercase();
    let h = head.trim_start();
    h.starts_with("<!doctype") || h.starts_with("<html")
}

// ───────────────────────── Hash de OpenSubtitles ─────────────────────────

/// Hash estándar de OpenSubtitles: tamaño + suma de u64 (little-endian) de los
/// primeros y últimos 64 KiB del archivo.
pub fn os_hash_from_parts(size: u64, head: &[u8], tail: &[u8]) -> Option<String> {
    if head.len() != 65536 || tail.len() != 65536 {
        return None;
    }
    let mut h: u64 = size;
    for chunk in head.chunks_exact(8).chain(tail.chunks_exact(8)) {
        h = h.wrapping_add(u64::from_le_bytes(chunk.try_into().ok()?));
    }
    Some(format!("{:016x}", h))
}

// ───────────────────────── Lectura del encabezado MKV ─────────────────────────

pub(crate) const EBML_MAGIC: [u8; 4] = [0x1A, 0x45, 0xDF, 0xA3];

#[derive(Debug, Clone)]
pub struct MkvSubTrack {
    pub lang: String,
    pub name: String,
    pub codec: String,
}

#[derive(Debug, Clone, Default)]
pub struct MkvProbe {
    pub tracks: Vec<MkvSubTrack>,
    pub duration_secs: Option<f64>,
}

/// Lee un ID EBML (conserva los bits marcadores). Devuelve (id, bytes usados)
pub(crate) fn read_vint_id(b: &[u8], pos: usize) -> Option<(u32, usize)> {
    let first = *b.get(pos)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 4 || pos + len > b.len() {
        return None;
    }
    let mut v: u32 = 0;
    for i in 0..len {
        v = (v << 8) | b[pos + i] as u32;
    }
    Some((v, len))
}

/// Lee un tamaño EBML. `None` interno = tamaño desconocido.
pub(crate) fn read_vint_size(b: &[u8], pos: usize) -> Option<(Option<u64>, usize)> {
    let first = *b.get(pos)?;
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || pos + len > b.len() {
        return None;
    }
    let mut v: u64 = (first as u64) & ((1u64 << (8 - len)) - 1);
    for i in 1..len {
        v = (v << 8) | b[pos + i] as u64;
    }
    let all_ones = (1u64 << (7 * len)) - 1;
    Some((if v == all_ones { None } else { Some(v) }, len))
}

pub(crate) fn ebml_uint(data: &[u8]) -> u64 {
    data.iter().fold(0u64, |a, &x| (a << 8) | x as u64)
}

pub(crate) fn ebml_str(data: &[u8]) -> String {
    String::from_utf8_lossy(data)
        .trim_end_matches('\0')
        .to_string()
}

pub(crate) fn parse_track_entry(data: &[u8]) -> Option<MkvSubTrack> {
    let mut pos = 0usize;
    let mut ttype = 0u64;
    let mut lang = String::new();
    let mut bcp47 = String::new();
    let mut name = String::new();
    let mut codec = String::new();

    while pos < data.len() {
        let Some((id, il)) = read_vint_id(data, pos) else {
            break;
        };
        let Some((Some(size), sl)) = read_vint_size(data, pos + il) else {
            break;
        };
        let start = pos + il + sl;
        let end = start.saturating_add(size as usize);
        if end > data.len() {
            break;
        }
        let body = &data[start..end];
        match id {
            0x83 => ttype = ebml_uint(body),
            0x22B59C => lang = ebml_str(body),
            0x22B59D => bcp47 = ebml_str(body),
            0x536E => name = ebml_str(body),
            0x86 => codec = ebml_str(body),
            _ => {}
        }
        pos = end;
    }

    if ttype != 17 {
        return None; // 17 = pista de subtítulos
    }
    // Por especificación, sin idioma declarado se asume inglés
    let lang = if !bcp47.is_empty() {
        bcp47
    } else if lang.is_empty() {
        "eng".to_string()
    } else {
        lang
    };
    Some(MkvSubTrack { lang, name, codec })
}

/// Duración en segundos desde el elemento Info (Duration * TimecodeScale)
pub(crate) fn parse_info_duration(body: &[u8]) -> Option<f64> {
    let mut pos = 0usize;
    let mut scale: u64 = 1_000_000;
    let mut dur: Option<f64> = None;
    while pos < body.len() {
        let Some((id, il)) = read_vint_id(body, pos) else {
            break;
        };
        let Some((Some(size), sl)) = read_vint_size(body, pos + il) else {
            break;
        };
        let start = pos + il + sl;
        let end = start.saturating_add(size as usize);
        if end > body.len() {
            break;
        }
        let b = &body[start..end];
        match id {
            0x2AD7B1 => scale = ebml_uint(b),
            0x4489 => {
                dur = match b.len() {
                    4 => Some(f32::from_be_bytes([b[0], b[1], b[2], b[3]]) as f64),
                    8 => Some(f64::from_be_bytes([
                        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
                    ])),
                    _ => None,
                }
            }
            _ => {}
        }
        pos = end;
    }
    dur.map(|d| d * scale as f64 / 1_000_000_000.0)
        .filter(|d| d.is_finite() && *d > 0.0)
}

/// Busca Info y Tracks dentro del buffer.
/// `None` = no se pudo determinar (archivo no MKV, buffer incompleto, etc.)
pub fn parse_mkv(buf: &[u8]) -> Option<MkvProbe> {
    if !buf.starts_with(&EBML_MAGIC) {
        return None;
    }
    let mut duration: Option<f64> = None;
    let mut pos = 0usize;
    while pos < buf.len() {
        let (id, il) = read_vint_id(buf, pos)?;
        let (size, sl) = read_vint_size(buf, pos + il)?;
        let start = pos + il + sl;
        match id {
            0x18538067 => {
                // Segment: entramos a sus hijos
                pos = start;
            }
            0x1F43B675 => return None, // Cluster: ya hay datos y no vimos Tracks
            0x1549A966 => {
                let end = start.checked_add(size? as usize)?;
                if end > buf.len() {
                    return None;
                }
                duration = parse_info_duration(&buf[start..end]);
                pos = end;
            }
            0x1654AE6B => {
                let end = start.checked_add(size? as usize)?;
                if end > buf.len() {
                    return None;
                }
                let body = &buf[start..end];
                let mut tracks = Vec::new();
                let mut p = 0usize;
                while p < body.len() {
                    let Some((eid, eil)) = read_vint_id(body, p) else {
                        break;
                    };
                    let Some((Some(esz), esl)) = read_vint_size(body, p + eil) else {
                        break;
                    };
                    let es = p + eil + esl;
                    let ee = es.saturating_add(esz as usize);
                    if ee > body.len() {
                        break;
                    }
                    if eid == 0xAE {
                        if let Some(t) = parse_track_entry(&body[es..ee]) {
                            tracks.push(t);
                        }
                    }
                    p = ee;
                }
                return Some(MkvProbe {
                    tracks,
                    duration_secs: duration,
                });
            }
            _ => {
                pos = start.checked_add(size? as usize)?;
            }
        }
    }
    None
}
/// Si un ZIP trae varios subtítulos (pack de temporada), elige el del episodio pedido.
/// `names` son los nombres de archivo de subtítulo dentro del ZIP. Devuelve el índice en `names`.
pub(crate) fn pick_zip_entry(names: &[String], episode: i32) -> Option<usize> {
    if names.is_empty() {
        return None;
    }
    if names.len() == 1 || episode <= 0 {
        return Some(0);
    }
    let two = format!("{:02}", episode);
    let pats = [
        format!("e{}", two),
        format!("ep{}", two),
        format!("x{}", two),
        format!(" {} ", two),
        format!("- {}", two),
        format!("_{}_", two),
        format!(".{}.", two),
    ];
    let mut best: Option<usize> = None;
    for (i, n) in names.iter().enumerate() {
        let low = n.to_lowercase();
        // evitamos confundir E1 con E12: el patrón no debe continuar con otro dígito
        let hit = pats.iter().any(|p| {
            low.match_indices(p.as_str()).any(|(pos, _)| {
                low[pos + p.len()..]
                    .chars()
                    .next()
                    .map_or(true, |c| !c.is_ascii_digit())
            })
        });
        if hit {
            best = Some(i);
            break;
        }
    }
    best.or(Some(0))
}

// ───────────────────────── IA para la TV: lógica pura ─────────────────────────

/// Un subtítulo en inglés ya descargado y analizado
#[derive(Debug, Clone)]
pub struct EnCand {
    pub exact: bool,
    pub cues: usize,
    pub last_end_ms: i64,
    /// El texto realmente parece inglés
    pub english_ok: bool,
}

/// Elige el mejor subtítulo en inglés: que sea inglés, con diálogos suficientes y, si se conoce
/// la duración del video, que termine cerca del final (si no, es de otra versión y se desincroniza).
pub fn pick_english_candidate(c: &[EnCand], video_secs: Option<f64>) -> Option<usize> {
    let mut best: Option<(usize, i64)> = None;
    for (i, x) in c.iter().enumerate() {
        if !x.english_ok || x.cues < 60 {
            continue;
        }
        let mut score: i64 = 0;
        if let Some(v) = video_secs {
            if v > 60.0 {
                let ratio = x.last_end_ms as f64 / 1000.0 / v;
                if ratio > 1.10 || ratio < 0.60 {
                    continue; // otra versión del video: se desincronizaría
                }
                if ratio >= 0.80 {
                    score += 50;
                }
            }
        }
        if x.exact {
            score += 100;
        }
        score += (x.cues as i64 / 10).min(30);
        if best.map_or(true, |(_, b)| score > b) {
            best = Some((i, score));
        }
    }
    best.map(|(i, _)| i)
}

/// Prompt de traducción: líneas numeradas + las 3 anteriores como contexto (no se traducen)
pub fn build_translate_prompt(
    anime: &str,
    episode: i32,
    lines: &[(usize, String)],
    context: &[String],
) -> String {
    let mut p = format!(
        "Eres un traductor profesional de anime para Crunchyroll Latinoamérica.\n\
Serie: \"{}\" (episodio {}).\n\
Traduce los diálogos del inglés al Español Latino neutro, natural y conciso, como subtítulos.\n\
REGLAS ESTRICTAS:\n\
1. Devuelve UNA línea por cada línea numerada, con el MISMO prefijo [n]. No unas ni dividas líneas.\n\
2. Mantén los nombres propios de personajes y lugares; no traduzcas nombres de técnicas si son nombres propios.\n\
3. Textos entre paréntesis como (suspira) tradúcelos igual, entre paréntesis.\n\
4. Sin explicaciones, sin comillas, sin comentarios. Solo las líneas traducidas.\n",
        anime, episode
    );
    if !context.is_empty() {
        p.push_str("\nCONTEXTO (líneas anteriores, NO las traduzcas):\n");
        for c in context {
            p.push_str(&format!("- {}\n", c));
        }
    }
    p.push_str("\nTRADUCE ESTAS LÍNEAS:\n");
    for (i, t) in lines {
        p.push_str(&format!("[{}] {}\n", i, t));
    }
    p
}

/// Lee "[n] texto" de la respuesta. Devuelve un Option por cada índice 0..n.
pub fn parse_numbered_lines(output: &str, n: usize) -> Vec<Option<String>> {
    let mut res: Vec<Option<String>> = vec![None; n];
    for line in output.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix('[') {
            if let Some((idx, txt)) = rest.split_once(']') {
                if let Ok(i) = idx.trim().parse::<usize>() {
                    let txt = txt.trim();
                    if i < n && !txt.is_empty() && res[i].is_none() {
                        res[i] = Some(txt.to_string());
                    }
                }
            }
        }
    }
    res
}

/// Parte en 2 líneas equilibradas si es larga (pantalla de TV)
pub fn wrap_for_tv(text: &str) -> String {
    let clean = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= 44 {
        return clean;
    }
    let words: Vec<&str> = clean.split(' ').collect();
    if words.len() < 2 {
        return clean;
    }
    let total = clean.chars().count();
    let mut acc = 0usize;
    let mut split = words.len() - 1;
    for (i, w) in words.iter().enumerate() {
        acc += w.chars().count() + 1;
        if acc >= total / 2 {
            split = (i + 1).min(words.len() - 1);
            break;
        }
    }
    format!("{}\n{}", words[..split].join(" "), words[split..].join(" "))
}

pub(crate) fn fmt_srt_ts(ms: i64) -> String {
    let ms = ms.max(0);
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        ms % 1000
    )
}

/// Arma el .srt con los tiempos originales (así queda sincronizado igual que el inglés)
pub fn cues_to_srt(cues: &[Cue], texts: &[String]) -> String {
    let mut out = String::new();
    let mut n = 0;
    for (c, t) in cues.iter().zip(texts.iter()) {
        if t.trim().is_empty() {
            continue;
        }
        n += 1;
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            n,
            fmt_srt_ts(c.start_ms),
            fmt_srt_ts(c.end_ms.max(c.start_ms + 300)),
            wrap_for_tv(t)
        ));
    }
    out
}

#[cfg(test)]
mod ai_tests {
    use super::*;

    fn en(exact: bool, cues: usize, last_s: i64) -> EnCand {
        EnCand {
            exact,
            cues,
            last_end_ms: last_s * 1000,
            english_ok: true,
        }
    }

    #[test]
    fn prefers_exact_and_matching_duration() {
        let c = vec![
            en(false, 400, 1400),
            en(true, 380, 1420),
            en(false, 500, 1900),
        ];
        assert_eq!(pick_english_candidate(&c, Some(1440.0)), Some(1));
    }

    #[test]
    fn rejects_other_versions_by_duration() {
        let c = vec![en(false, 400, 2400), en(false, 300, 600)];
        assert_eq!(pick_english_candidate(&c, Some(1440.0)), None);
    }

    #[test]
    fn rejects_non_english_and_tiny() {
        let mut a = en(true, 400, 1400);
        a.english_ok = false;
        let b = en(true, 20, 1400);
        assert_eq!(pick_english_candidate(&[a, b], Some(1440.0)), None);
    }

    #[test]
    fn unknown_duration_still_picks() {
        let c = vec![en(false, 100, 100), en(false, 200, 100)];
        assert_eq!(pick_english_candidate(&c, None), Some(1));
    }

    #[test]
    fn parses_numbered_output() {
        let out = "[0] Hola\n[2] Adiós\n  [1]   ¿Qué?  \nbasura\n[9] fuera de rango\n[0] repetida";
        let r = parse_numbered_lines(out, 3);
        assert_eq!(
            r,
            vec![
                Some("Hola".into()),
                Some("¿Qué?".into()),
                Some("Adiós".into())
            ]
        );
    }

    #[test]
    fn missing_lines_are_none() {
        let r = parse_numbered_lines("[0] a\n[2] c", 3);
        assert_eq!(r[1], None);
    }

    #[test]
    fn wraps_long_lines_only() {
        assert_eq!(wrap_for_tv("Hola"), "Hola");
        let w = wrap_for_tv("Esta es una frase bastante larga que necesita partirse en dos líneas");
        assert_eq!(w.lines().count(), 2);
        assert!(w.lines().all(|l| l.chars().count() <= 44), "{}", w);
    }

    #[test]
    fn srt_has_original_timing() {
        let cues = vec![
            Cue {
                start_ms: 1500,
                end_ms: 3200,
                text: "Hi".into(),
            },
            Cue {
                start_ms: 3_661_005,
                end_ms: 3_662_000,
                text: "Bye".into(),
            },
        ];
        let srt = cues_to_srt(&cues, &["Hola".into(), "Adiós".into()]);
        assert!(srt.contains("1\n00:00:01,500 --> 00:00:03,200\nHola\n"));
        assert!(srt.contains("2\n01:01:01,005 --> 01:01:02,000\nAdiós\n"));
    }

    #[test]
    fn prompt_contains_numbers_and_context() {
        let p = build_translate_prompt(
            "Naruto",
            3,
            &[(0, "Hi".into()), (1, "Bye".into())],
            &["Before".into()],
        );
        assert!(
            p.contains("[0] Hi")
                && p.contains("[1] Bye")
                && p.contains("- Before")
                && p.contains("Naruto")
        );
    }
}

// ==PURE-END==
