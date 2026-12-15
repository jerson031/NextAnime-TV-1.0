fn main() {
    // Las claves de API (TorBox, Gemini) ya no se incrustan al compilar:
    // cada usuario las escribe en Ajustes y se guardan en su equipo (ver src/keys.rs).
    tauri_build::build()
}
