//! Caché en memoria de los resultados de búsqueda de fuentes (Fase 4.1).
//!
//! Guarda la lista ya puntuada que devuelve `search_multi_provider_scored` (lo lento: red a 4
//! proveedores) durante unos minutos, para que reabrir el selector de un episodio o pulsar
//! "reproducir" justo después no repita la búsqueda. NO cambia el ranking ni los porcentajes:
//! solo reutiliza el mismo resultado. La consulta a TorBox ("¿está en caché?") se hace siempre
//! en vivo, fuera de esta caché.

use crate::providers::multi_aggregator::{search_multi_provider_scored, ScoredCandidate};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Cuánto se reutiliza un resultado.
const TTL: Duration = Duration::from_secs(10 * 60);
/// Máximo de búsquedas guardadas (las más antiguas se descartan).
const MAX_ENTRIES: usize = 30;
/// Solo se guarda si el mejor resultado llega a este porcentaje (el mismo umbral con el que
/// `search_episode_sources_torbox` decide buscar packs). Si es peor, puede que algún
/// proveedor haya fallado: mejor volver a buscar la próxima vez.
const MIN_BEST_PCT: u8 = 60;

/// Caché con caducidad y tamaño máximo. Lógica pura (recibe la hora) para poder probarla.
pub struct TtlCache<V> {
    map: HashMap<String, (Instant, V)>,
    ttl: Duration,
    max: usize,
}

impl<V: Clone> TtlCache<V> {
    pub fn new(ttl: Duration, max: usize) -> Self {
        Self { map: HashMap::new(), ttl, max }
    }

    pub fn get(&mut self, key: &str, now: Instant) -> Option<V> {
        let fresh = match self.map.get(key) {
            Some((at, _)) => now.saturating_duration_since(*at) < self.ttl,
            None => return None,
        };
        if !fresh {
            self.map.remove(key);
            return None;
        }
        self.map.get(key).map(|(_, v)| v.clone())
    }

    pub fn put(&mut self, key: String, value: V, now: Instant) {
        let ttl = self.ttl;
        self.map
            .retain(|_, (at, _)| now.saturating_duration_since(*at) < ttl);
        if !self.map.contains_key(&key) && self.map.len() >= self.max {
            if let Some(oldest) = self
                .map
                .iter()
                .min_by_key(|(_, (at, _))| *at)
                .map(|(k, _)| k.clone())
            {
                self.map.remove(&oldest);
            }
        }
        self.map.insert(key, (now, value));
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.map.len()
    }
}

/// Clave: títulos (minúsculas, en orden), episodio y año.
pub fn make_key(titles: &[String], episode: i32, year: Option<i32>) -> String {
    let t: Vec<String> = titles.iter().map(|s| s.trim().to_lowercase()).collect();
    format!("{}|{}|{}", t.join("\u{1f}"), episode, year.map(|y| y.to_string()).unwrap_or_default())
}

/// ¿Merece guardarse una lista cuyo mejor porcentaje es `best`?
pub fn pct_worth_caching(best: u8) -> bool {
    best >= MIN_BEST_PCT
}

fn store() -> &'static Mutex<TtlCache<Vec<ScoredCandidate>>> {
    static STORE: OnceLock<Mutex<TtlCache<Vec<ScoredCandidate>>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(TtlCache::new(TTL, MAX_ENTRIES)))
}

/// Igual que `search_multi_provider_scored`, pero reutiliza el resultado reciente si existe.
pub async fn scored_cached(
    titles: &[String],
    episode: i32,
    year: Option<i32>,
) -> Result<Vec<ScoredCandidate>, String> {
    let key = make_key(titles, episode, year);
    if let Ok(mut c) = store().lock() {
        if let Some(hit) = c.get(&key, Instant::now()) {
            return Ok(hit);
        }
    }
    let fresh = search_multi_provider_scored(titles, episode, year).await?;
    let best = fresh.iter().map(|s| s.total_pct).max().unwrap_or(0);
    if pct_worth_caching(best) {
        if let Ok(mut c) = store().lock() {
            c.put(key, fresh.clone(), Instant::now());
        }
    }
    Ok(fresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_ignores_case_and_spaces_but_not_episode_or_year() {
        let a = vec!["Frieren".to_string(), " Sousou no Frieren ".to_string()];
        let b = vec!["frieren".to_string(), "sousou no frieren".to_string()];
        assert_eq!(make_key(&a, 3, Some(2023)), make_key(&b, 3, Some(2023)));
        assert_ne!(make_key(&a, 3, Some(2023)), make_key(&a, 4, Some(2023)));
        assert_ne!(make_key(&a, 3, Some(2023)), make_key(&a, 3, None));
        assert_ne!(make_key(&a, 0, None), make_key(&a, 3, None));
    }

    #[test]
    fn entries_expire_after_ttl() {
        let t0 = Instant::now();
        let mut c: TtlCache<u32> = TtlCache::new(Duration::from_secs(60), 10);
        c.put("k".into(), 7, t0);
        assert_eq!(c.get("k", t0 + Duration::from_secs(59)), Some(7));
        assert_eq!(c.get("k", t0 + Duration::from_secs(61)), None);
        assert_eq!(c.len(), 0);
    }

    #[test]
    fn oldest_entry_is_dropped_when_full() {
        let t0 = Instant::now();
        let mut c: TtlCache<u32> = TtlCache::new(Duration::from_secs(600), 2);
        c.put("a".into(), 1, t0);
        c.put("b".into(), 2, t0 + Duration::from_secs(1));
        c.put("c".into(), 3, t0 + Duration::from_secs(2));
        assert_eq!(c.len(), 2);
        assert_eq!(c.get("a", t0 + Duration::from_secs(3)), None);
        assert_eq!(c.get("b", t0 + Duration::from_secs(3)), Some(2));
        assert_eq!(c.get("c", t0 + Duration::from_secs(3)), Some(3));
    }

    #[test]
    fn overwriting_a_key_does_not_evict_others() {
        let t0 = Instant::now();
        let mut c: TtlCache<u32> = TtlCache::new(Duration::from_secs(600), 2);
        c.put("a".into(), 1, t0);
        c.put("b".into(), 2, t0);
        c.put("a".into(), 9, t0 + Duration::from_secs(1));
        assert_eq!(c.len(), 2);
        assert_eq!(c.get("a", t0 + Duration::from_secs(2)), Some(9));
        assert_eq!(c.get("b", t0 + Duration::from_secs(2)), Some(2));
    }

    #[test]
    fn only_good_results_are_worth_caching() {
        assert!(!pct_worth_caching(0));
        assert!(!pct_worth_caching(59));
        assert!(pct_worth_caching(60));
        assert!(pct_worth_caching(100));
    }
}
