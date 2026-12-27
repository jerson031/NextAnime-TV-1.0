//! Catálogo de anime (AniList): en emisión, hoy, búsqueda y explorador.

use crate::metadata::anilist::{
    fetch_airing_anime, fetch_catalog_page, fetch_today_airing_anime, search_anime_anilist, AnimeItem,
    fetch_anime_detail, AnimeDetail,
};

#[tauri::command]
pub async fn get_airing_anime() -> Result<Vec<AnimeItem>, String> {
    fetch_airing_anime().await
}
#[tauri::command]
pub async fn search_anime(query: String) -> Result<Vec<AnimeItem>, String> {
    search_anime_anilist(&query).await
}
#[tauri::command]
pub async fn get_today_anime() -> Result<Vec<AnimeItem>, String> {
    fetch_today_airing_anime().await
}

#[tauri::command]
pub async fn get_catalog_page(
    page: i32,
    genre: String,
    sort: String,
    year: Option<String>,
    format: Option<String>,
) -> Result<Vec<AnimeItem>, String> {
    fetch_catalog_page(page, 25, genre, sort, year, format).await
}

/// Datos extra de la ficha (nota, estudio, próximo episodio...). Todo opcional.
#[tauri::command]
pub async fn get_anime_detail(id: i32) -> Result<AnimeDetail, String> {
    fetch_anime_detail(id).await
}

/// Fotos y títulos de episodios de respaldo (Kitsu), para cuando AniList no trae ninguna.
/// Nunca da error: si Kitsu falla o no tiene el anime, devuelve una lista vacía.
#[tauri::command]
pub async fn get_episode_thumbs_extra(
    id: i32,
) -> Result<Vec<crate::metadata::anilist::EpisodeThumb>, String> {
    Ok(crate::metadata::kitsu::fetch_episode_thumbs(id).await)
}
