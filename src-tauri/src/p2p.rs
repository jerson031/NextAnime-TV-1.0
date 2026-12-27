//! MODO SIN TORBOX (P2P, beta, solo PC).
//!
//! En vez de pedir el enlace a TorBox, se usa un servidor local de torrents (`rqbit.exe`, carpeta
//! `src-tauri/bin`, igual que mpv y ffmpeg) que baja solo las piezas del episodio elegido y lo sirve
//! por HTTP en 127.0.0.1 (con soporte de saltos de posición). mpv abre esa URL como cualquier otra.
//!
//! La elección del archivo dentro del torrent reutiliza `pick_episode_file` / `pick_movie_file`.
//! Solo se activa si el usuario lo elige en Ajustes (o si el programa se compiló sin clave de TorBox).
//! En Android este módulo no hace nada (devuelve error) y el flujo de TorBox no cambia.

#[cfg(not(target_os = "android"))]
mod imp {
    use crate::debrid::torbox::{pick_episode_file, pick_movie_file};
    use serde_json::Value;
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    /// Puerto local propio (distinto del 3030 por defecto de rqbit, para no chocar con otro rqbit).
    const PORT: u16 = 38930;

    /// Topes para que rqbit no sature la red (sin ellos llegó a ~600 Mbps y cortaba el internet
    /// de toda la red). Valores en bytes por segundo. 25 MB/s (200 Mbps) sobra para ver un
    /// episodio o una película (el video necesita 1-3 MB/s) y deja aire a la red compartida.
    /// Solo afecta al modo sin TorBox en PC.
    const LIMITE_BAJADA_BPS: u32 = 25_000_000;
    const LIMITE_SUBIDA_BPS: u32 = 524_288;
    /// Máximo de peers conectados por torrent.
    const LIMITE_PEERS: u32 = 40;

    /// Segundos desde la primera línea P2P de esta ejecución ("+12.3s"): sirve para medir
    /// cuánto tarda cada paso (el log de desarrollo no trae hora).
    fn marca_t() -> String {
        static T0: OnceLock<Instant> = OnceLock::new();
        format!("+{:.1}s", T0.get_or_init(Instant::now).elapsed().as_secs_f32())
    }

    static FORCED: AtomicBool = AtomicBool::new(false);
    static SERVER: Mutex<Option<Child>> = Mutex::new(None);
    /// Torrents agregados en esta sesión (se olvidan y borran al pedir el siguiente).
    static ADDED: Mutex<Vec<String>> = Mutex::new(Vec::new());

    pub fn set_forced(on: bool) {
        FORCED.store(on, Ordering::SeqCst);
    }

    pub fn forced() -> bool {
        FORCED.load(Ordering::SeqCst)
    }

    fn base() -> String {
        format!("http://127.0.0.1:{}", PORT)
    }

    fn data_dir() -> PathBuf {
        std::env::temp_dir().join("CrunchyTV").join("p2p")
    }

    fn rqbit_candidates() -> Vec<PathBuf> {
        let mut v = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                v.push(dir.join("bin").join("rqbit.exe"));
            }
        }
        // `tauri dev` ejecuta cargo desde src-tauri
        v.push(PathBuf::from("bin").join("rqbit.exe"));
        v.push(PathBuf::from("src-tauri").join("bin").join("rqbit.exe"));
        // Carpeta del proyecto donde se compiló (útil en `tauri dev`)
        v.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin").join("rqbit.exe"));
        v.push(PathBuf::from(r"C:\Program Files\rqbit\rqbit.exe"));
        v
    }

    fn find_rqbit() -> PathBuf {
        rqbit_candidates()
            .into_iter()
            .find(|p| p.exists())
            .unwrap_or_else(|| PathBuf::from("rqbit"))
    }

    fn client() -> Result<reqwest::Client, String> {
        crate::build_http_client(30)
    }

    async fn server_alive(c: &reqwest::Client) -> bool {
        c.get(format!("{}/", base()))
            .timeout(Duration::from_secs(2))
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false)
    }

    /// Arranca rqbit si no está corriendo (o reutiliza uno que ya responda en nuestro puerto).
    pub async fn ensure_server() -> Result<(), String> {
        let c = client()?;
        if server_alive(&c).await {
            return Ok(());
        }
        let exe = find_rqbit();
        let dir = data_dir();
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("No se pudo crear la carpeta temporal P2P: {}", e))?;

        let mut cmd = Command::new(&exe);
        cmd.arg("--http-api-listen-addr")
            .arg(format!("127.0.0.1:{}", PORT))
            .arg("--ratelimit-download")
            .arg(LIMITE_BAJADA_BPS.to_string())
            .arg("--ratelimit-upload")
            .arg(LIMITE_SUBIDA_BPS.to_string())
            .arg("--peer-limit")
            .arg(LIMITE_PEERS.to_string())
            .arg("server")
            .arg("start")
            // Sin esto rqbit guarda su estado en disco y al abrir la app REANUDA todos los
            // torrents de ejecuciones anteriores (llegaron a ser 15 vivos a la vez, miles de
            // conexiones y el internet cortado). Cada ejecución debe empezar limpia.
            .arg("--disable-persistence")
            .arg(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // sin ventana de consola
        }
        let child = cmd.spawn().map_err(|e| {
            format!(
                "Modo sin TorBox: no se pudo iniciar rqbit ({}). Copia rqbit.exe en src-tauri\\bin. Detalle: {}",
                exe.display(),
                e
            )
        })?;
        if let Ok(mut g) = SERVER.lock() {
            if let Some(mut old) = g.take() {
                let _ = old.kill();
            }
            *g = Some(child);
        }
        dlog!("[P2P {}] rqbit iniciado en el puerto {} ({})", marca_t(), PORT, exe.display());

        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(20) {
            if server_alive(&c).await {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(300)).await;
        }
        Err("Modo sin TorBox: rqbit no respondió a tiempo.".to_string())
    }

    /// Cierra el servidor local (al salir de la app).
    pub fn shutdown() {
        if let Ok(mut g) = SERVER.lock() {
            if let Some(mut child) = g.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    fn base32_to_hex(s: &str) -> Option<String> {
        const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut bits: u64 = 0;
        let mut nbits = 0u32;
        let mut out: Vec<u8> = Vec::new();
        for ch in s.trim_end_matches('=').to_uppercase().bytes() {
            let v = ALPHA.iter().position(|&a| a == ch)? as u64;
            bits = (bits << 5) | v;
            nbits += 5;
            if nbits >= 8 {
                nbits -= 8;
                out.push(((bits >> nbits) & 0xFF) as u8);
            }
        }
        if out.len() != 20 {
            return None;
        }
        Some(out.iter().map(|b| format!("{:02x}", b)).collect())
    }

    /// Infohash en hexadecimal (40 caracteres) a partir del magnet.
    fn hash_from_magnet(magnet: &str) -> Option<String> {
        let low = magnet.trim().to_lowercase();
        let rest = low.split_once("xt=urn:btih:")?.1;
        let raw = rest.split('&').next().unwrap_or("").trim().to_string();
        if raw.len() == 40 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(raw);
        }
        if raw.len() == 32 {
            return base32_to_hex(&raw);
        }
        None
    }

    /// Busca (de forma tolerante) la lista de archivos en la respuesta JSON de rqbit.
    fn find_files(v: &Value) -> Vec<(String, i64)> {
        match v {
            Value::Object(m) => {
                if let Some(Value::Array(arr)) = m.get("files") {
                    let mut out = Vec::new();
                    for f in arr {
                        let name = f
                            .get("name")
                            .and_then(|x| x.as_str())
                            .map(|s| s.to_string())
                            .or_else(|| {
                                f.get("components").and_then(|c| c.as_array()).map(|a| {
                                    a.iter()
                                        .filter_map(|x| x.as_str())
                                        .collect::<Vec<_>>()
                                        .join("/")
                                })
                            });
                        let len = f.get("length").and_then(|x| x.as_i64()).unwrap_or(0);
                        if let Some(n) = name {
                            out.push((n, len));
                        }
                    }
                    if !out.is_empty() {
                        return out;
                    }
                }
                for (_, x) in m {
                    let r = find_files(x);
                    if !r.is_empty() {
                        return r;
                    }
                }
                Vec::new()
            }
            Value::Array(a) => {
                for x in a {
                    let r = find_files(x);
                    if !r.is_empty() {
                        return r;
                    }
                }
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    /// Trackers públicos que se agregan al magnet para encontrar gente más rápido
    /// (muchos magnets de Animetosho/Knaben vienen sin ninguno).
    const TRACKERS: &[&str] = &[
        "udp://tracker.opentrackr.org:1337/announce",
        "udp://open.stealth.si:80/announce",
        "udp://tracker.torrent.eu.org:451/announce",
        "udp://exodus.desync.com:6969/announce",
        "udp://open.demonii.com:1337/announce",
        "udp://explodie.org:6969/announce",
        "udp://tracker.tiny-vps.com:6969/announce",
        "udp://opentracker.i2p.rocks:6969/announce",
        "http://nyaa.tracker.wf:7777/announce",
    ];

    fn encode_tracker(t: &str) -> String {
        t.replace(':', "%3A").replace('/', "%2F")
    }

    /// Devuelve el magnet con los trackers públicos que aún no traía.
    fn with_trackers(magnet: &str) -> String {
        let low = magnet.to_lowercase();
        let mut out = magnet.trim().to_string();
        for t in TRACKERS {
            let host = t.split("//").nth(1).and_then(|r| r.split('/').next()).unwrap_or(t);
            if !low.contains(&host.to_lowercase().replace(':', "%3a")) && !low.contains(&host.to_lowercase()) {
                out.push_str("&tr=");
                out.push_str(&encode_tracker(t));
            }
        }
        out
    }

    /// Segundos que se espera a que aparezca alguien con el torrent
    const ESPERA_METADATOS: u64 = 45;

    fn short(s: &str) -> String {
        s.chars().take(300).collect()
    }

    /// Devuelve la URL local de streaming del archivo correcto del torrent.
    pub async fn resolve(
        magnet: &str,
        episode: i32,
        season: i32,
        movie_titles: Option<&[String]>,
    ) -> Result<String, String> {
        ensure_server().await?;
        let c = client()?;
        let hash = hash_from_magnet(magnet)
            .ok_or_else(|| "Modo sin TorBox: el magnet no trae un infohash válido.".to_string())?;

        // Se olvidan (y borran) los torrents de reproducciones anteriores
        let previous: Vec<String> = ADDED
            .lock()
            .map(|mut g| std::mem::take(&mut *g))
            .unwrap_or_default();
        for h in previous {
            if h != hash {
                let _ = c
                    .post(format!("{}/torrents/{}/delete", base(), h))
                    .timeout(Duration::from_secs(10))
                    .send()
                    .await;
            }
        }

        dlog!("[P2P {}] Agregando torrent {} (esperando metadatos por DHT/trackers)...", marca_t(), hash);
        let resp = c
            .post(format!("{}/torrents?overwrite=true", base()))
            .body(with_trackers(magnet))
            .timeout(Duration::from_secs(ESPERA_METADATOS))
            .send()
            .await;
        let resp = match resp {
            Ok(r) => r,
            Err(e) => {
                dlog!(
                    "[P2P {}] No se pudo agregar el torrent {} ({}): {}",
                    marca_t(),
                    hash,
                    if e.is_timeout() { "sin metadatos en el plazo" } else { "error" },
                    e
                );
                // Se abandona este torrent para que no siga buscando en segundo plano
                let _ = c
                    .post(format!("{}/torrents/{}/delete", base(), hash))
                    .timeout(Duration::from_secs(5))
                    .send()
                    .await;
                return Err(if e.is_timeout() {
                    format!(
                        "No se encontró a nadie que tenga este episodio (esperé {} segundos). Prueba con otra fuente, mejor si tiene más semillas.",
                        ESPERA_METADATOS
                    )
                } else if e.is_connect() {
                    "No se pudo conectar con el programa de descargas (rqbit). Cierra y vuelve a abrir la app.".to_string()
                } else {
                    format!("No se pudo agregar el torrent: {}", e)
                });
            }
        };
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(format!("Modo sin TorBox: rqbit respondió {} ({})", status, short(&text)));
        }
        if let Ok(mut g) = ADDED.lock() {
            g.push(hash.clone());
        }

        let mut files = serde_json::from_str::<Value>(&text)
            .map(|v| find_files(&v))
            .unwrap_or_default();
        if files.is_empty() {
            // Algunas versiones devuelven la lista solo en el detalle del torrent
            for _ in 0..20 {
                if let Ok(r) = c
                    .get(format!("{}/torrents/{}", base(), hash))
                    .timeout(Duration::from_secs(10))
                    .send()
                    .await
                {
                    if let Ok(t) = r.text().await {
                        if let Ok(v) = serde_json::from_str::<Value>(&t) {
                            files = find_files(&v);
                            if !files.is_empty() {
                                break;
                            }
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(750)).await;
            }
        }
        if files.is_empty() {
            return Err(format!(
                "Modo sin TorBox: rqbit no devolvió la lista de archivos. Respuesta: {}",
                short(&text)
            ));
        }
        dlog!("[P2P {}] {} archivos en el torrent", marca_t(), files.len());

        let pick = match movie_titles {
            Some(w) => pick_movie_file(&files, w),
            None => pick_episode_file(&files, episode, season),
        };
        let idx = match pick.index {
            Some(i) => i,
            None => {
                dlog!("[P2P {}] Sin ganador claro ({}). Mejores: {:?}", marca_t(), pick.note, pick.top);
                dlog!(
                    "[P2P {}] Archivos del torrent (hasta 15): {:?}",
                    marca_t(),
                    files
                        .iter()
                        .take(15)
                        .map(|(n, sz)| format!("{} ({} MB)", n, sz / 1_000_000))
                        .collect::<Vec<_>>()
                );
                return Err(if movie_titles.is_some() {
                    format!("Ningún archivo del torrent es claramente la película ({}).", pick.note)
                } else {
                    format!(
                        "Ningún archivo del torrent corresponde al episodio {} de la temporada {} ({}).",
                        episode, season, pick.note
                    )
                });
            }
        };
        dlog!("[P2P {}] Archivo elegido #{}: {}", marca_t(), idx, files[idx].0);

        // Solo se descarga el archivo elegido
        let _ = c
            .post(format!("{}/torrents/{}/update_only_files", base(), hash))
            .json(&serde_json::json!({ "only_files": [idx] }))
            .timeout(Duration::from_secs(15))
            .send()
            .await;

        Ok(format!("{}/torrents/{}/stream/{}", base(), hash, idx))
    }
}

#[cfg(target_os = "android")]
mod imp {
    pub fn set_forced(_on: bool) {}
    pub fn forced() -> bool {
        false
    }
    pub fn shutdown() {}
    pub async fn resolve(
        _magnet: &str,
        _episode: i32,
        _season: i32,
        _movie_titles: Option<&[String]>,
    ) -> Result<String, String> {
        Err("Para reproducir en teléfono y TV necesitas tu clave de TorBox. Ponla en Ajustes, en \"Tus claves\".".to_string())
    }
}

pub use imp::*;
