# NextAnime TV

Aplicación para ver anime en **PC (Windows)**, **teléfono Android** y **Android TV**, hecha con [Tauri 2](https://tauri.app) (Rust + JavaScript) y un reproductor nativo en cada plataforma. Es un proyecto personal hecho entre amigos, en desarrollo.

> **Estado:** funciona, pero tiene partes en beta (modo sin TorBox, audio latino). Úsala bajo tu propio criterio y lee el [aviso legal](#aviso-legal).

## Qué hace

- Busca el episodio en varias fuentes a la vez (Nyaa, nekoBT, Animetosho, Knaben, BeatZ-Anime) y te deja elegir la versión.
- Reproduce con **mpv** en PC y con **ExoPlayer** en Android.
- Descarga los episodios con **TorBox** (recomendado) o, solo en PC, directamente por torrent (**modo sin TorBox**, beta).
- Subtítulos en español: busca los que ya vienen en el video, en proveedores externos, o los traduce con **Gemini** (IA).
- **Audio latino (beta):** prioriza versiones con doblaje latino cuando existen.
- Menús pensados para el control remoto de la TV.

## Tus claves

La app **no trae ninguna clave incluida**. Cada persona usa las suyas, se escriben en **Ajustes → Tus claves** y se guardan solo en tu equipo.

| Clave | Para qué sirve | Obligatoria |
|---|---|---|
| TorBox | Descargar los episodios (rápido y estable) | No en PC (hay modo sin TorBox). Sí en teléfono y TV |
| Gemini | Traducir subtítulos con IA | No |

En esa misma pantalla hay un enlace y un QR a la página de cada servicio para sacar tu clave.

Si usas la app compilada por otra persona, revisa que no lleve claves de esa persona dentro. En este proyecto ya no se incrustan al compilar.

## Modo sin TorBox (beta, solo PC)

Sirve para probar sin cuenta. Usa [rqbit](https://github.com/ikatson/rqbit), un cliente de torrents sin ventana que la app abre sola y que descarga solo el episodio que eliges.

- Puede tardar en empezar o cortarse con animes poco compartidos.
- Otras personas del torrent pueden ver tu dirección IP. Si te importa, usa una VPN.
- La primera vez, Windows pedirá permiso de red para `rqbit.exe`: pulsa *Permitir*.
- Se activa en **Ajustes → De dónde se descargan los episodios**. Si no hay clave de TorBox, se usa solo.
- No está disponible en teléfono ni en TV.

## Requisitos para compilar

- [Node.js](https://nodejs.org) y npm
- [Rust](https://rustup.rs) y los [requisitos de Tauri para Windows](https://tauri.app/start/prerequisites/)
- Para Android: Android Studio con SDK 37, NDK y JDK, y los objetivos de Rust para Android
- Programas externos (no están en el repositorio, cópialos tú en `src-tauri/bin/`):
  - `mpv.exe` ([mpv](https://mpv.io))
  - `ffmpeg.exe` ([ffmpeg](https://ffmpeg.org))
  - `rqbit.exe` ([releases de rqbit](https://github.com/ikatson/rqbit/releases), el programa de línea de comandos, no la versión con ventana)
  - `d3dcompiler_43.dll` si tu mpv lo necesita

## Cómo ejecutarla

```powershell
npm install
npx tauri dev
```

## Cómo generar los instaladores

Desde la raíz del proyecto, en PowerShell:

```powershell
.\entregar-pc.ps1               # PC: deja el .exe en el Escritorio, carpeta NextAnime-PC
.\entregar-pc.ps1 -instalador   # PC: además genera el instalador
.\entregar.ps1                  # Android: APK universal y de teléfono, en NextAnime-APKs
.\probar-tv.ps1 -tv             # Android TV: compila e instala por adb (-ip para cambiar la dirección)
```

Los APK se firman con un keystore de depuración que **no está en el repositorio**. Créalo una vez en la raíz del proyecto:

```powershell
keytool -genkey -v -keystore crunchy-tv-debug.keystore -storepass android -keypass android -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US"
```

## Estructura

```
src/                       Interfaz (HTML, CSS y JavaScript)
src-tauri/src/             Lógica en Rust: búsqueda, reproducción, subtítulos, claves
src-tauri/src/providers/   Fuentes de torrents
src-tauri/src/player/      Reproductor de PC (mpv)
src-tauri/src/p2p.rs       Modo sin TorBox
src-tauri/gen/android/     Proyecto de Android (reproductor ExoPlayer en un proceso aparte)
```

## Aviso legal

Este proyecto es una herramienta técnica para buscar y reproducir archivos. **No aloja, distribuye ni incluye contenido.** Las fuentes que consulta son índices públicos de terceros y tú eres responsable de lo que reproduces y de cumplir las leyes de tu país, incluidas las de derechos de autor. Apoya a los creadores viendo el anime en las plataformas oficiales cuando esté disponible.

El proyecto no está afiliado a Crunchyroll, Netflix, TorBox, Google ni a ninguno de los sitios que consulta.

## Licencia

Pendiente de definir por el autor.
