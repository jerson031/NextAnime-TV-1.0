//! Subtítulos: búsqueda en varios proveedores, análisis de calidad, descarga y traducción con IA.
//! Está partido por tema; todo lo público se re-exporta aquí.

use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashSet;
use std::env;
use std::fs;
use std::future::Future;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::task::JoinSet;
use tokio::time::timeout;

// ───────────────────────────── Endpoints ─────────────────────────────
/// ARM (mapeo AniList -> IMDb / TVDB)
const ARM_URL: &str = "https://arm.haglund.dev/api/v2/ids";
/// OpenSubtitles v3 (addon público de Stremio)
const OS_BASE: &str = "https://opensubtitles-v3.strem.io";
/// Animetosho: el feed se movió de dominio varias veces, probamos en orden.
const TOSHO_FEEDS: [&str; 2] = [
    "https://feed.animetosho.net/json",
    "https://feed.animetosho.org/json",
];
/// Gestdown (proxy de Addic7ed)
const GESTDOWN_BASE: &str = "https://api.gestdown.info";
/// SubDL (opcional: necesita API key gratuita, ver `set_subdl_key`)
const SUBDL_API: &str = "https://api.subdl.com/api/v1/subtitles";
const SUBDL_DL: &str = "https://dl.subdl.com";

const ARM_TIMEOUT: Duration = Duration::from_secs(4);
/// Máximo de candidatos que se descargan y analizan por búsqueda
const MAX_OPTIONS: usize = 8;
/// Puntaje mínimo para que la selección AUTOMÁTICA use un subtítulo
const MIN_AUTO_SCORE: u8 = 40;

// ───────────── Módulos (se re-exportan para que `fetcher::nombre` siga igual por fuera) ─────────────
mod ai;
mod download;
mod network;
mod probe;
mod pure;

pub use ai::*;
pub use download::*;
pub use network::*;
pub use probe::*;
pub use pure::*;
