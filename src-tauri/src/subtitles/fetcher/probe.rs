//! Sondeo del encabezado del video (MKV y MP4): pistas de subtítulos y duración.

use super::*;

// ───────────────────────────── Sondeo del MKV ─────────────────────────────
// El `spanish_score` sale solo del título del release (p. ej. "multisub" => 95),
// no del archivo real de cada capítulo. Aquí leemos el encabezado del MKV para
// saber qué subtítulos trae de verdad y cuánto dura.

/// Cuántos bytes del inicio del archivo leemos como máximo
pub(crate) const PROBE_BYTES: usize = 1_500_000;

pub async fn probe_mkv(url: &str) -> Option<MkvProbe> {
    let client = crate::build_http_client(10).ok()?;
    let mut resp = client
        .get(url)
        .header("Range", format!("bytes=0-{}", PROBE_BYTES - 1))
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }

    let mut buf: Vec<u8> = Vec::with_capacity(256 * 1024);
    while buf.len() < PROBE_BYTES {
        match timeout(Duration::from_secs(6), resp.chunk()).await {
            Ok(Ok(Some(chunk))) => buf.extend_from_slice(&chunk),
            _ => break,
        }
        if buf.len() >= 4 && !buf.starts_with(&EBML_MAGIC) {
            return None; // no es MKV (p. ej. MP4): no podemos verificar
        }
        if let Some(p) = parse_mkv(&buf) {
            return Some(p);
        }
    }
    parse_mkv(&buf)
}

// ───────────────────── Duración de un MP4 (caja mvhd dentro de moov) ─────────────────────
// Un MP4 es una lista de cajas [tamaño][tipo][contenido]. La duración está en `mvhd`, primer hijo
// de `moov`. `moov` puede ir al inicio (faststart) o después de `mdat` (al final del archivo), así que
// se salta de caja en caja con peticiones Range pequeñas, sin bajar el video.

/// Bytes que se piden en cada salto (de sobra para una cabecera de caja + mvhd)
pub(crate) const MP4_FETCH: u64 = 4096;

#[derive(Debug, PartialEq)]
pub(crate) enum Mp4Step {
    Duration(f64),
    /// Salta tantos bytes desde el inicio de esta caja hasta la siguiente
    Skip(u64),
    Fail,
}

pub(crate) fn be_u32(b: &[u8], o: usize) -> Option<u32> {
    b.get(o..o + 4)
        .map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

pub(crate) fn be_u64(b: &[u8], o: usize) -> Option<u64> {
    b.get(o..o + 8)
        .map(|s| u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

/// Contenido de `mvhd` (empieza en versión+flags) -> segundos
pub(crate) fn parse_mvhd_secs(c: &[u8]) -> Option<f64> {
    let (timescale, duration) = match *c.first()? {
        0 => (be_u32(c, 12)? as u64, be_u32(c, 16)? as u64),
        1 => (be_u32(c, 20)? as u64, be_u64(c, 24)?),
        _ => return None,
    };
    if timescale == 0 || duration == 0 || duration == u32::MAX as u64 {
        return None;
    }
    Some(duration as f64 / timescale as f64)
}

/// Lee la caja que empieza en `buf[0]`. `first` = es el inicio del archivo (valida que parezca MP4).
pub(crate) fn mp4_scan_step(buf: &[u8], first: bool) -> Mp4Step {
    let (Some(size32), Some(kind)) = (be_u32(buf, 0), buf.get(4..8)) else {
        return Mp4Step::Fail;
    };
    if first
        && !matches!(
            kind,
            b"ftyp" | b"moov" | b"free" | b"mdat" | b"wide" | b"skip"
        )
    {
        return Mp4Step::Fail;
    }
    let (size, header) = if size32 == 1 {
        match be_u64(buf, 8) {
            Some(s) => (s, 16usize),
            None => return Mp4Step::Fail,
        }
    } else {
        (size32 as u64, 8usize)
    };
    if size < header as u64 {
        return Mp4Step::Fail; // tamaño 0 ("hasta el final") o corrupto
    }
    if kind == b"moov" {
        let body = buf.get(header..).unwrap_or(&[]);
        if body.get(4..8) != Some(b"mvhd".as_slice()) {
            return Mp4Step::Fail;
        }
        return match parse_mvhd_secs(&body[8..]) {
            Some(d) => Mp4Step::Duration(d),
            None => Mp4Step::Fail,
        };
    }
    Mp4Step::Skip(size)
}

/// Duración en segundos de un MP4 remoto; `None` si no es MP4 o no se pudo leer.
pub async fn probe_mp4_duration(url: &str) -> Option<f64> {
    let client = crate::build_http_client(10).ok()?;
    let mut offset: u64 = 0;
    for _ in 0..16 {
        let resp = client
            .get(url)
            .header(
                "Range",
                format!("bytes={}-{}", offset, offset + MP4_FETCH - 1),
            )
            .send()
            .await
            .ok()?;
        if resp.status().as_u16() != 206 {
            return None;
        }
        let buf = timeout(Duration::from_secs(6), resp.bytes())
            .await
            .ok()?
            .ok()?;
        match mp4_scan_step(&buf, offset == 0) {
            Mp4Step::Duration(d) => return Some(d),
            Mp4Step::Skip(n) => offset = offset.checked_add(n)?,
            Mp4Step::Fail => return None,
        }
    }
    None
}

/// Duración del video: del encabezado MKV y, si no hay (MP4, etc.), de la caja mvhd.
pub(crate) async fn video_duration_secs(probe: &Option<MkvProbe>, stream_url: Option<&str>) -> Option<f64> {
    if let Some(d) = probe.as_ref().and_then(|p| p.duration_secs) {
        return Some(d);
    }
    let u = stream_url?;
    timeout(Duration::from_secs(7), probe_mp4_duration(u))
        .await
        .ok()
        .flatten()
}

/// Compatibilidad: solo las pistas de subtítulo del MKV
pub async fn probe_mkv_subtitle_tracks(url: &str) -> Option<Vec<MkvSubTrack>> {
    probe_mkv(url).await.map(|p| p.tracks)
}

/// ¿Alguna pista del MKV es en español?
pub fn mkv_has_spanish_sub(tracks: &[MkvSubTrack]) -> bool {
    tracks
        .iter()
        .any(|t| spanish_sub_priority(&t.lang, &t.name) > 0)
}


#[cfg(test)]
mod mp4_tests {
    use super::*;

    fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(body);
        v
    }

    fn mvhd_v0(timescale: u32, duration: u32) -> Vec<u8> {
        let mut c = vec![0u8; 4]; // versión 0 + flags
        c.extend_from_slice(&[0; 8]); // creación + modificación
        c.extend_from_slice(&timescale.to_be_bytes());
        c.extend_from_slice(&duration.to_be_bytes());
        c.extend_from_slice(&[0; 80]);
        bx(b"mvhd", &c)
    }

    fn mvhd_v1(timescale: u32, duration: u64) -> Vec<u8> {
        let mut c = vec![1u8, 0, 0, 0];
        c.extend_from_slice(&[0; 16]);
        c.extend_from_slice(&timescale.to_be_bytes());
        c.extend_from_slice(&duration.to_be_bytes());
        c.extend_from_slice(&[0; 80]);
        bx(b"mvhd", &c)
    }

    /// Recorre el archivo como lo hace probe_mp4_duration, pero en memoria
    fn walk(file: &[u8]) -> Option<f64> {
        let mut off: usize = 0;
        for _ in 0..16 {
            if off >= file.len() {
                return None;
            }
            let end = (off + MP4_FETCH as usize).min(file.len());
            match mp4_scan_step(&file[off..end], off == 0) {
                Mp4Step::Duration(d) => return Some(d),
                Mp4Step::Skip(n) => off += n as usize,
                Mp4Step::Fail => return None,
            }
        }
        None
    }

    #[test]
    fn moov_first_faststart() {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"moov", &mvhd_v0(1000, 1_440_000)));
        f.extend(bx(b"mdat", &[0u8; 5000]));
        assert_eq!(walk(&f), Some(1440.0));
    }

    #[test]
    fn moov_after_mdat() {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"free", &[0u8; 100]));
        f.extend(bx(b"mdat", &vec![7u8; 20_000]));
        f.extend(bx(b"moov", &mvhd_v0(600, 864_000)));
        assert_eq!(walk(&f), Some(1440.0));
    }

    #[test]
    fn version_1_with_64bit_duration() {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"moov", &mvhd_v1(90_000, 129_600_000)));
        assert_eq!(walk(&f), Some(1440.0));
    }

    #[test]
    fn large_size_mdat_header_is_skipped() {
        let mut f = bx(b"ftyp", b"isom0000");
        let body = vec![1u8; 3000];
        let mut big = 1u32.to_be_bytes().to_vec();
        big.extend_from_slice(b"mdat");
        big.extend_from_slice(&((body.len() + 16) as u64).to_be_bytes());
        big.extend(body);
        f.extend(big);
        f.extend(bx(b"moov", &mvhd_v0(1000, 60_000)));
        assert_eq!(walk(&f), Some(60.0));
    }

    #[test]
    fn rejects_non_mp4_and_bad_values() {
        assert_eq!(walk(b"\x1A\x45\xDF\xA3 esto es un mkv....."), None);
        assert_eq!(walk(&[0u8; 64]), None);
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"moov", &mvhd_v0(0, 1000)));
        assert_eq!(walk(&f), None);
        let mut g = bx(b"ftyp", b"isom0000");
        g.extend(bx(b"moov", &mvhd_v0(1000, 0)));
        assert_eq!(walk(&g), None);
    }

    #[test]
    fn moov_without_mvhd_first_fails() {
        let mut f = bx(b"ftyp", b"isom0000");
        f.extend(bx(b"moov", &bx(b"udta", &[0u8; 100])));
        assert_eq!(walk(&f), None);
    }
}
