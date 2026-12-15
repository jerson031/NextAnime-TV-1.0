//! Claves de API del usuario (TorBox y Gemini).
//!
//! Ya no se incrustan al compilar: cada persona escribe las suyas en Ajustes y se guardan en la
//! carpeta de datos de la app de ese equipo (`torbox_api_key.txt`, `gemini_api_key.txt`).
//! Si falta la de TorBox, la app usa el modo sin TorBox (P2P en PC); si falta la de Gemini,
//! solo se desactivan los subtítulos con IA.

use serde_json::{json, Value};
use std::path::Path;
use std::sync::RwLock;

const TORBOX_FILE: &str = "torbox_api_key.txt";
const GEMINI_FILE: &str = "gemini_api_key.txt";

static TORBOX: RwLock<String> = RwLock::new(String::new());
static GEMINI: RwLock<String> = RwLock::new(String::new());

/// Limpia lo que suele venir al copiar y pegar: espacios, saltos de línea y comillas.
fn clean(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c| c == '"' || c == '\'')
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect()
}

pub fn torbox() -> String {
    TORBOX.read().map(|g| g.clone()).unwrap_or_default()
}

pub fn gemini() -> String {
    GEMINI.read().map(|g| g.clone()).unwrap_or_default()
}

fn store(slot: &RwLock<String>, value: String) {
    if let Ok(mut g) = slot.write() {
        *g = value;
    }
}

/// Lee las claves guardadas (se llama al iniciar la app).
pub fn init(dir: &Path) {
    if let Ok(t) = std::fs::read_to_string(dir.join(TORBOX_FILE)) {
        store(&TORBOX, clean(&t));
    }
    if let Ok(t) = std::fs::read_to_string(dir.join(GEMINI_FILE)) {
        store(&GEMINI, clean(&t));
    }
}

fn save(dir: &Path, file: &str, slot: &RwLock<String>, value: &str) -> Result<(), String> {
    let v = clean(value);
    let path = dir.join(file);
    if v.is_empty() {
        let _ = std::fs::remove_file(&path);
    } else {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("No se pudo crear la carpeta de datos: {}", e))?;
        std::fs::write(&path, &v).map_err(|e| format!("No se pudo guardar la clave: {}", e))?;
    }
    store(slot, v);
    Ok(())
}

/// `None` deja la clave como está; `Some("")` la borra; `Some(texto)` la guarda.
pub fn set(dir: &Path, torbox: Option<&str>, gemini: Option<&str>) -> Result<(), String> {
    if let Some(t) = torbox {
        save(dir, TORBOX_FILE, &TORBOX, t)?;
    }
    if let Some(g) = gemini {
        save(dir, GEMINI_FILE, &GEMINI, g)?;
    }
    Ok(())
}

fn last4(s: &str) -> String {
    let n = s.chars().count();
    if n <= 4 {
        return String::new();
    }
    s.chars().skip(n - 4).collect()
}

/// Estado para mostrar en Ajustes: nunca devuelve la clave completa.
pub fn status() -> Value {
    let t = torbox();
    let g = gemini();
    json!({
        "torbox": { "set": !t.is_empty(), "last4": last4(&t) },
        "gemini": { "set": !g.is_empty(), "last4": last4(&g) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limpia_espacios_y_comillas() {
        assert_eq!(clean("  \"abc def\"\r\n"), "abcdef");
        assert_eq!(clean("'xyz'"), "xyz");
        assert_eq!(clean("   "), "");
    }

    #[test]
    fn ultimos_cuatro() {
        assert_eq!(last4("abcdefgh"), "efgh");
        assert_eq!(last4("abc"), "");
    }
}
