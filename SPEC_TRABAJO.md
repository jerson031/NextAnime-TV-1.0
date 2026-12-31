# SPEC DE TRABAJO — NextAnime TV

Documento de reglas y fases acordadas con el autor. **Se lee completo al empezar cada fase.**
Si algo no está aquí o no está aprobado en el chat, **no se hace: se pregunta.**

Última actualización: 2026-12-20

---

## 1. Reglas permanentes

1. Los cambios solo pueden mejorar; **nunca romper** lo que ya funciona.
2. Se trabaja **por partes**, diciendo exactamente qué archivos y qué líneas cambian.
3. **Analizar y proponer ANTES de aplicar.** Se aplica solo con el "sí" del autor.
4. Ante la duda o una orden poco clara: **preguntar** ("preguntame antes de cualquier cosa").
5. **No tocar la búsqueda ni el ranking de fuentes** (`multi_aggregator`, `nyaa`, orden de selectores,
   porcentajes) salvo aprobación explícita, caso por caso. El orden por bloques separados es intencional.
6. Nada de parches por anime concreto.
7. Lo exclusivo de Android no debe afectar a PC, y al revés.
8. **No borrar** funciones "sin uso" detectadas por `cargo check` en PC: Android las usa
   (`restore_subtitle`, `probe_mkv_subtitle_tracks`, `mkv_has_spanish_sub`, `get_subtitle_choice`,
   `save_last_play`, campos de `MkvSubTrack`/`MkvProbe`, `BeatzHit.folder`, `Pick.score`, `SrtBlock.index`).
9. Secretos, keystores, APKs y logs **fuera de git**. Las claves de TorBox/Gemini las regenera el autor.
10. **El commit lo hace el autor.** Desde la VM no se ejecutan operaciones de escritura de git:
    se le entregan los comandos de PowerShell.
11. Borrar archivos del proyecto requiere permiso explícito.
12. Quien compila y prueba es el autor (la VM no tiene cargo/adb/gradle). Todo lo escrito queda
    "sin probar" hasta que él pegue el resultado.
13. Respaldo antes de editar: copia en `/tmp/k/<archivo>.bakN` (la carpeta puede desaparecer: recrearla).
14. Cada dato nuevo debe tener **respaldo**: si falla, la pantalla o el flujo anterior sigue funcionando.
16. **Conservar los finales de línea originales** (los `.rs` del proyecto usan CRLF): al editar con scripts
    abrir/escribir sin convertir, y comprobar con `diff` que solo cambian las líneas previstas.
15. AniList es una **pista, nunca un límite**: puede ir atrasado o traer mal los episodios.
    La fuente de verdad de que un episodio existe son los torrents.

## 2. Método obligatorio de dos pasadas (antes de aplicar CUALQUIER fase o paso)

**Pasada 1 — Diseño.** Escribir cómo se hará: archivos, funciones, qué cambia, qué NO cambia,
cómo se prueba, cómo se revierte.

**Pasada 2 — Cuestionar el método (no solo revisar el resultado).** Responder por escrito:
- ¿Hay una forma más simple, o algo que ya existe en el código y se pueda reutilizar?
- ¿Estoy agregando algo que **nadie pidió** o que **no está en este spec**? (ej.: una lista, una
  opción, un ajuste "porque queda bien"). Si sí: **quitarlo o preguntar.**
- ¿Cambia algún comportamiento actual, aunque sea pequeño? ¿Afecta a Android/PC/TV de forma distinta?
- ¿Choca con las reglas de la sección 1 (búsqueda, parches por anime, funciones de Android)?
- ¿El método elegido es el mejor, o solo el primero que se me ocurrió? Si hay uno mejor,
  **cambiar de método** y decirle al autor qué cambió respecto a la pasada 1 y por qué.

**Entrega al autor:** resumen de ambas pasadas (incluyendo lo que se descartó en la 2ª) + lista exacta
de cambios. Esperar el "sí".

## 3. Checklist de cada paso

Antes: [ ] spec releído [ ] dos pasadas hechas [ ] respaldo [ ] "sí" del autor
Después: [ ] diff revisado contra lo prometido [ ] nada fuera de lo aprobado
[ ] comandos de prueba entregados (`cargo check`, `cargo test --lib`, `npm run tauri dev`; APK si toca Android)
[ ] resultado pegado por el autor [ ] estado actualizado en este spec

## 4. Fases

Estado: [ ] pendiente · [~] en curso · [x] hecho y probado por el autor

### Hecho antes de este spec
- [x] Claves por usuario (`keys.rs`), sin incrustar en el código
- [x] Modo "Sin TorBox" (rqbit, beta, solo PC)
- [x] Refactor: `commands/`, `subtitles/fetcher/`, `dlog!` — 77 tests OK en PC
- [x] README en español, repositorio público (1 commit)
- [x] Escape solo sale de pantalla completa; barra de Windows visible
- [~] Pantalla de bienvenida (aplicada; falta probar en APK y TV)

### Fase 0 — Robustez (backend, sin cambios visibles) — HECHA (cargo check OK, 80 tests OK el 2026-12-20; falta solo una prueba manual opcional en la app)
- [x] 0.1 Escritura atómica (archivo temporal + renombrar) en `mappings.rs`: `mappings.json`,
      `subtitle_choices.json`, `last_play` (líneas ~250, 337, 351, 394)
- [x] 0.2 Si falla la lectura de `mappings.json`: guardar copia `.bak` y **no** sobrescribir con vacío
- [x] 0.3 `season_map.rs`: leer Fribb con struct tipado (solo `anilist_id`, `season.tvdb`) en vez de `Vec<Value>`
- [x] 0.4 Tests nuevos (archivo dañado). Los 77 existentes deben seguir en verde

### Fase 1 — Datos base — HECHA en código (cargo check OK, 85 tests OK el 2026-12-20); falta solo la prueba visual en la app
- [x] 1.1 Un solo fragmento de consulta GraphQL compartido en `metadata/anilist.rs`
- [x] 1.2 Caché de AniList SOLO en disco (`anilist_cache/`, un archivo por consulta, máx. 40): en emisión 15 min,
      hoy 5 min, catálogo 30 min; búsquedas de texto NO se cachean; solo se guarda si `data` no es null;
      si la red falla se sirve la copia vencida (hasta 7 días). Vigencias cortas a propósito: AniList puede ir
      atrasado y `aired_episodes` limita los episodios de la ficha (ver 4.4)
- [x] 1.3 Mostrar temporada en las tarjetas con un campo SOLO de visualización (`season_text`).
      `season_year` (el que viaja a la búsqueda) NO cambia: catálogo y "hoy" lo siguen enviando vacío (opción A).
- [x] 1.4 Quitar el `"Sub Español"` fijo: `anilist.rs:243-245`, `main.js:1788` y `main.js:1903`;
      `anime.ep` debe seguir empezando con `Episodio N` (se interpreta con regex en `main.js:1648` y `2595`).
      Título de la pestaña en `index.html:92`: "Catálogo Sub Español HD" -> "Catálogo" (aprobado por el autor)

### Fase 2 — Ficha del anime
- [~] 2.1 Comando `get_anime_detail(id)` (nota, estudio, tráiler, `airingAt`, ranking, relaciones,
      recomendaciones, personajes, `streamingEpisodes`), caché 24 h, con respaldo si falla
- [~] 2.2 Línea de datos + cuenta regresiva
  (2.1 y 2.2 aplicados en código el 2026-12-20, en versión reducida: nota, estudio, duración, ranking y próximo episodio; el resto de 2.1 va en pasos siguientes. cargo check y cargo test 87 ok el 2026-12-20. Falta solo la prueba visual en la app. Se quitó "SUB ESPAÑOL" de la ficha, badge del Inicio ahora "EN EMISIÓN" solo si aplica, texto de bienvenida corregido.)
- [~] 2.3 Episodios con miniatura/título/duración (respaldo: banner desenfocado; si no hay datos, la lista actual)
- [~] 2.4 Relaciones y recomendaciones
  (2.4 aplicado en código el 2026-12-20, incluye "Volver" en cadena entre fichas (pila `detailStack`, máx. 20). cargo test 92 ok. Pendiente: prueba visual/D-pad. Los animes abiertos desde estas tarjetas llevan `season_year` vacío, igual que el Catálogo.)
- [~] 2.5 Personajes (aplicado en código 2026-12-20: fila informativa sin foco, máx. 10, no en gama baja; pendiente cargo test (esperado 93) y prueba visual)
- Notas: en TV, ficha más simple (10-foot UI); en gama baja (`low-end`) miniaturas chicas y sin desenfoques.
  Sin vista previa de video al pasar el mouse.

### Fase 3 — Inicio
- [-] 3.1 Chips de género: DESCARTADO (ya existe el selector de género; duplicaría y añadiría foco en la TV)
- [~] 3.2 Pantalla vacía en Buscar + mensajes de sin resultados/error (sin botón: sin foco nuevo). Aplicado 2026-12-20; falta prueba visual
- [~] 3.3 Esqueletos de carga en Catálogo y Buscar. Aplicado; falta prueba visual
- [-] 3.4 Escala tipográfica global: DESCARTADO (cambio global, riesgo alto, poca ganancia)
- [~] 3.5 Extras aplicados: fila doble de la lista de fuentes (hover = borde), "▶" en modo texto (U+FE0E, sin verificar en la app), nota ★ resaltada en la ficha, carátulas con género en 1 línea y temporada en gris
- [ ] 3.6 Tamaños de letra para TV (14 px en etiquetas nuevas): falta un detector de TV (hoy no existe en JS ni en CSS; habría que pasarlo desde Kotlin)

### Fase 4 — Búsqueda: mejoras que NO cambian el ranking
- [~] 4.6 (nuevo, 2026-12-20) Reproductor PC: (A) los controles copian el estado "minimizado" de mpv (tarea de Rust cada 500 ms; antes quedaban flotando si mpv se minimizaba desde la barra de tareas) y (B) mpv muestra el ícono de NextAnime TV en la barra de tareas (ExtractIconExW + WM_SETICON). Solo player_controls.rs (PC); falta cargo check/test y prueba manual
- [~] 4.5 (nuevo, 2026-12-20) Avisos de espera: pantalla de carga con línea extra desde 15 s/40 s y cartel "Iniciando el video..." en PC cuando mpv aún no tiene duración (antes: pantalla negra sin aviso). Solo main.js; falta prueba visual
- [~] 4.1 Caché de resultados por anime y episodio (~10 min) — aplicado (src/search_cache.rs, solo en memoria, guarda si mejor ≥60 %); cargo test OK (98 passed, 10 avisos de siempre, incluye 2.5); falta prueba manual (reabrir selector = instantáneo)
- [ ] 4.2 Precarga del siguiente episodio
- [ ] 4.3 Segunda consulta con romaji en Animetosho y Knaben — EN PAUSA (2026-12-20): hoy esos dos proveedores tienen timeout corto a propósito (opcionales); un fallback secuencial duplicaría su peor caso. Medir primero con las líneas [Multi-Provider Raw] del log (Animetosho/Knaben = 0 con Nyaa alto)
- [~] 4.4a y 4.4b aplicados (tarjeta extra en emisión; pastilla "Ir al episodio…" como última de los rangos, solo >25 eps; main.js+css; falta prueba visual y D-pad) — Mostrar un episodio extra "puede estar disponible" (sin límite por `aired_episodes`) y
      campo "Ir al episodio…"  *(toca comportamiento de la ficha: confirmar con el autor)*

### Fase 5 — Búsqueda: cambios que SÍ tocan reglas (cada uno requiere aprobación individual)
- [ ] 5.1 Peso de seeders solo en modo P2P
- [ ] 5.2 Corregir `is_batch`
- [ ] 5.4 Unificar el año que viaja a la búsqueda (opción B): hoy un anime abierto desde Catálogo u "Hoy" llega
      con año vacío y desde Buscar/En emisión llega con año. Con año <= 2015 se activa el "modo clásico"
      (Nyaa: 2 variantes en vez de 4, sin salida anticipada, consultas extra Batch/Complete/Judas/Anime Time/AnimeRG;
      Animetosho: ajuste propio). NO es solo sumar: cambia consultas y puede cambiar la fuente ganadora.
      Antes de aplicar: comparar logs `[Multi-Provider Final]` y tiempos con 3-4 animes clásicos abiertos
      desde Catálogo vs. desde Buscar.
- [ ] 5.3 Marcas de temporada en español en `title_matches_season_context` (solo sumar, no quitar)

### Fase 6 — Futuro (sin fecha)
- Actualizador (GitHub Releases + `tauri-plugin-updater`) tras el primer release
- Seguimiento de progreso en AniList
- Sinopsis por episodio (Jikan, con caché; requiere `mal_id` de Fribb)
- Complementos de la comunidad: formato de datos (no código), sin fuentes preinstaladas

### Arreglos sueltos (2026-12-20)
- [~] PC sin clave de Gemini: antes descargaba el episodio entero (p. ej. 469 MB) y luego reproducía en inglés sin avisar. Ahora, sin clave, abre el flujo directo y muestra un aviso ("Solo hay subtítulos en inglés. Pon la clave de Gemini en Ajustes..."); si Gemini falla, avisa que se reproduce con el original. Textos "TorBox" neutros en el modo sin TorBox. cargo test 88 ok; falta prueba sin clave de Gemini.
- [~] Nota ★ en la esquina de las carátulas: aplicada, cargo test 88 ok (2026-12-20); falta prueba visual.
- [ ] Lista de fuentes: una sola fila resaltada (ahora hover + foco = dos naranjas). Solo estilo.

## 5. Decisiones tomadas (no volver a proponer)

- **Retirado:** reemplazar el filtro de temporada por la temporada TVDB. El filtro descarta secuelas por
  su nombre; los releases no traen el número de temporada.
- **Retirado:** no buscar episodios "aún no emitidos". AniList puede ir atrasado.
- **No se integra** ningún VPN, ni aviso de IP, ni SOCKS5 (por ahora).
- **No se integran** sitios de streaming directo (AnimeKai, Aniwave, 123Anime…).
- **No se copia** código ni imágenes de Seanime; solo ideas.
- Licencia de las listas derivadas de `anime-offline-database`: descargar en el equipo del usuario,
  no empaquetar; citar la fuente en el README.

## 6. Pendientes del autor (no del asistente)

- Regenerar claves de TorBox y Gemini y ponerlas en Ajustes
- Elegir licencia (README dice "Pendiente de definir")
- Probar bienvenida y claves en APK y TV
- Hacer el commit (los cambios de Escape, barra de Windows y bienvenida siguen sin commit)
- Valorar hacer privado el repo viejo `CrunchiTV2.1`
- Decidir qué hacer con `dbs.txt` y `packs.txt` de la raíz

---

## Pendientes anotados (2026-12-22) — el autor sigue probando; NADA de esto está aplicado

1. **Modo sin TorBox satura la red (PC).** Medido en el Administrador de tareas: `rqbit.exe` ≈ 600 Mbps de red y 35 MB/s de disco mientras carga un episodio; NextAnime TV y WebView2 ≈ 0,1 Mbps (descartado que sea la interfaz). `p2p.rs` arranca rqbit sin opciones (todo por defecto) y no cambió respecto al último commit. Propuesta pendiente de "sí": en `ensure_server`, opciones globales antes de `server start`: `--ratelimit-download 8000000`, `--peer-limit 40`, `--ratelimit-upload 524288`, `--disable-upnp-port-forward`. El autor dijo que "ahora anda bien": decidir si se aplica o se espera a que se repita.
2. **Subtítulos (log del 2026-12-22 corrige el diagnóstico anterior).** OpenSubtitles (Stremio), Gestdown y SubDL buscan por IMDb/TVDB (vía ARM); solo Animetosho busca por título. Pero en Beck ep. 2 los IDs SÍ se resolvieron (`IMDb tt0434662 | TVDB 75838`) y aun así Gestdown y OpenSubtitles dieron 0: no es un problema de mapeo, simplemente esas fuentes no traen español para ese episodio. SubDL solo funciona con `subdl_api_key.txt`. Observaciones: (a) Animetosho de subtítulos "sin respuesta a tiempo" en 3 de 3 casos (5000/6000/1500 ms); (b) `duración video: None | hash: None` en los tres: la búsqueda se lanza antes de abrir el video, así que nunca hay coincidencia exacta por hash. HxH 139: OpenSubtitles dio 1 candidato (Español Latino, 65 pts) y se usó. Pendiente: decidir si vale la pena (a) dar más tiempo a Animetosho y/o (b) buscar por hash cuando haya URL; medir antes.
3. **Etiquetas de "Relacionados" cortadas** ("Historia paralela" → "Historia para…"): mostrar "Paralela" y "Alternativa" solo en la interfaz (`renderDetailExtra`). Esperando "sí".
4. **Fase 5, casos de prueba reales para tests de puntaje** (primero tests con el comportamiento actual, luego un cambio a la vez):
   - My Hero Academia ep. 2 (T1): aparecen *Vigilantes* (spin-off 2025, 58 %/49 %) y packs de la T8 (61 %/53 %).
   - Hunter x Hunter (2011) ep. 139: el selector no mira dentro de los packs; "S06" arriba es un empate al 31 % resuelto por tamaño (menor primero); `title_matches_season_context` solo conoce marcadores hasta S05. El pack "Complete Series" (66 %, 264 personas, solo inglés) queda debajo porque el orden pone el español antes que el porcentaje. Al elegir un pack, el archivo se decide dentro con `pick_episode_file` (numeración absoluta como último recurso).
5. **4.3 (romaji) y 4.2 (precarga)** siguen en pausa: medir primero con las líneas `[Multi-Provider Raw]` del log.
6. Log completo para analizar: `npm run tauri dev *>&1 | Tee-Object -FilePath nxtv-log.log` (los `*.log` ya están ignorados por git).

## Pendientes anotados (2026-12-23) — BeatZ y Zero-A (nada aplicado)

- [ ] **BeatZ: catálogo medido.** 258 carpetas en `/BeatZ-Anime/Anime` (medido por el usuario con PowerShell; lista en `beatz-lista.log`, ignorado por git). Es pequeño: sirve de respaldo, no de fuente principal.
- [~] **BeatZ: debilidades del emparejado de nombres** — puntos 1 y 2 APLICADOS el 2026-12-23 en `providers/beatz.rs` (número final suelto 2–30 = temporada, salvo tras movie/ova/part/no/vol...; desempate por texto exacto solo reordena). Falta `cargo test --lib` (esperado: 98 + 2 pruebas nuevas = 100, mismas 10 advertencias) y prueba manual. Sigue sin cubrir: títulos con símbolo como marca de temporada (`Uzaki-chan wa Asobitai! ω`, 0.80 contra la carpeta base). (simulado con un port a Python de `title_similarity` contra la lista real; código sin cambios). El `꞉`, `:`, `?`, `!`, ordinales ("2nd Season"), "Season N", romanos y películas ya se manejan bien.
  1. Un número suelto al final ("Boku no Hero Academia 4", estilo AniList) NO se lee como temporada: da exactamente 0.80 contra la carpeta base (4 de 5 palabras) y pasa el umbral → podría servir la temporada 1 como si fuera la 4. Subir el umbral no lo arregla (con 5+ palabras daría 0.83). Propuesta: tratar un número final suelto (2–30) como temporada, igual que el romano, de forma simétrica para título y carpeta. Con prueba unitaria nueva.
  2. Carpetas idénticas tras normalizar (`Saenai Heroine no Sodatekata` / `♭`, `Okusama ga Seitokaichou!` / `!+!`, `Bokutachi wa Benkyou ga Dekinai` / `!`): hoy gana la primera por orden alfabético. Propuesta: desempate por igualdad exacta del texto (solo reordena empates).
  3. Por verificar: Kaguya-sama temporada 2 (si AniList trae "Kokurasetai?" el `?` se descarta y empata con la temporada 1).
  - Cómo verificar antes de tocar nada: buscar MHA T4 ep2, Kaguya T2 ep5, Saenai T2 ep3 y mirar la línea `[BeatZ] carpeta '...' (similitud ...)` en el log.
- [ ] **Zero-A (Nyaa, subs en español).** Nombre uniforme `[Z-A] Título - S04E37 (WEB 1080p AAC) [Sub. Español]`, semillas 8–20 en lo reciente, cientos de descargas. Ya se reconoce como español (`"español"` en `ES_MARKERS`, puntaje 100); no hace falta cambiar nada para eso. Idea para Fase 5 (requiere medir y aprobación aparte): consulta extra acotada al usuario (`&u=Zero-A`) o lista de uploaders hispanos como DATOS, no como regla por anime.
- [ ] **rqbit y cortes de internet (búsqueda web 2026-12-23).** No hay reportes específicos de rqbit; es el patrón conocido de cualquier cliente torrent: muchas conexiones/semillas rápidas saturan la tabla de conexiones (NAT) de routers baratos o de operador, o se llena el ancho de banda y no queda para lo demás. Soluciones habituales: limitar la velocidad de bajada a ~80 % de la línea y bajar el número de conexiones. **APLICADO 2026-12-23** en `p2p.rs` (`ensure_server`): `--ratelimit-download 12000000` (12 MB/s), `--ratelimit-upload 524288`, `--peer-limit 40` (por torrent), como opciones globales antes de `server start`; confirmado que `rqbit.exe` v9.1.0 contiene las tres. NO se tocó UPnP. Falta `cargo check` y prueba manual (modo sin TorBox: que arranque rqbit, que reproduzca y mirar rqbit.exe en el Administrador de tareas: debería quedar ≲100 Mbps). Si no arranca, restaurar el backup o quitar las opciones.
- [~] **rqbit: causa real del internet cortado/lentitud (2026-12-23).** `GET /torrents` mostró 15 torrents vivos (rqbit persiste su estado en disco y los reanuda en cada arranque; un solo torrent vio 747 peers, 695 muertos). Tras borrarlos a mano el ep. 141 cargó en ~19 s (antes 105 s) y rqbit bajó a ~15 Mbps, muy bajo el tope de 12 MB/s: el tope NO era el cuello de botella. APLICADO `--disable-persistence` (después de `start`, antes de la carpeta) en `p2p.rs`; cargó bien con los topes (cargo check OK, 10 advertencias). Tope de bajada SUBIDO a 25 MB/s (200 Mbps) por decisión del usuario el 2026-12-23 (si vuelve a cortarse el internet, bajar a 12). **VERIFICADO 2026-12-23:** tras reiniciar la app, `GET /torrents` mostró solo 1 torrent (antes 15), así que `--disable-persistence` funciona y rqbit arranca con las opciones nuevas.
- [ ] **Películas en modo sin TorBox (pruebas 2026-12-23, nada aplicado).**
  1. *Princess Mononoke*: torrent `ce534a74…` elegido solo (pasó la regla de `seeders >= 10` de lib.rs:685), dos intentos y ninguno llegó a "N archivos en el torrent" → no hubo metadatos en 45 s ("me botó"). Las semillas de Nyaa pueden estar desactualizadas. Spirited Away, Totoro y Fumetsu sí cargaron. Sin pruebas aún de que sea el torrent y no rqbit en frío; diagnóstico: `GET /dht/stats` de rqbit y probar otra fuente desde el selector.
  2. *Arrietty*: torrent `e51a378c…` con 2 archivos → "Ningún archivo del torrent es claramente la película". Causa en `pick_movie_file` (torbox.rs): con 2 archivos que comparten las palabras del título (película + extra) ninguna palabra "distingue", no hay señal y el puntaje no llega a 25. Pendiente ver los nombres reales (`GET /torrents/<hash>`). Propuesta (sin aplicar): si un video es ≥5× más grande que el resto, elegirlo; y registrar `pick.top` cuando falle.
  3. Log: faltan marcas de hora y el nombre/semillas del torrent elegido junto a la línea `[P2P] Agregando torrent <hash>`. Solo logging, sin cambiar comportamiento.
  4. La búsqueda de películas se repite entera al reintentar (la caché de búsqueda solo envuelve series).

## Conectar TorBox desde el celular (2026-12-23) — solo Android (celular y TV), NO en PC

Flujo de "código de dispositivo" de TorBox (en vez de servidor local en la TV): la app pide un código, muestra QR + 6 dígitos, el usuario aprueba en torbox.app y la app recibe la clave. La clave nunca pasa por JS ni por logs.

- [x] Parte 1 (Rust): `commands/torbox_link.rs` (`torbox_link_start/poll/cancel`), registrado en `commands/mod.rs` y `lib.rs`. `cargo test --lib` = 103 passed (+3), 10 warnings esperados.
- [~] Parte 2 (interfaz): botón "📲 Conectar con TorBox (recomendado)" en Ajustes > Claves, solo si `window.AndroidExo`; panel con QR, código, cuenta regresiva (10 min), consulta cada 5 s; la bienvenida enfoca ese botón. Escrita, **falta probar en TV/celular**.
- Incógnitas de TorBox (no documentadas): si el token es la propia clave, si vence, formato del canje (se envía JSON; si responde 415/422 reintenta como formulario), intervalo. La app valida con `GET /user/me` y solo rechaza si hay 401/403/BAD_TOKEN.
- Si falla en la prueba real, el log (`NEXTANIME_DEBUG`) muestra líneas `[TorBoxLink]` con el HTTP y el código de error, nunca el token.
- Pendiente aparte: Gemini sigue manual; "aviso de falta de clave" no tiene botón directo todavía.

## Packs en modo clásico (2026-12-23) — Fase 5, aplicado, falta prueba
- Síntoma: Kekkai Sensen ep. 2–5 no mostraba el pack `[Erai-raws] Kekkai Sensen - 01 ~ 12` (sí en el ep. 1, donde entraba por la consulta `Kekkai Sensen 01`). Log: `[Nyaa Modo Clásico (2015)] Buscando batches para: Blood Blockade Battlefront` — las consultas de packs solo usaban el primer título (inglés).
- [x] `providers/nyaa.rs`: nueva `classic_batch_queries(variants)`: las 5 consultas de siempre (mismo orden) + `Batch` y `Complete` con el segundo título. Solo suma; sin cambios de ranking ni de `multi_aggregator`. 3 pruebas nuevas (`classic_queries_tests`).
- [x] PROBADO 2026-12-23: `cargo test --lib` = 106 passed, 0 failed. Kekkai Sensen ep. 2: `Kekkai Sensen Batch` (15 resultados) trajo el pack Erai-raws 01~12 (91 %, 16 semillas) y se eligió el archivo del ep. 2 con subtítulo ES interno.
- Observado, sin tocar: nekoBT con errores de red/500 y Animetosho con timeout en varias consultas.
- Pendiente de decidir (no aplicado): nekoBT hace 3 consultas en serie con timeout de 12 s y no corta tras el primer error de conexión; Animetosho usa 6 s. Diagnosticar primero con `curl.exe` (ver conversación 2026-12-23).

## Interfaz: Inicio PC y tiempo restante (2026-12-23)
- [x] Ícono de "Mi lista" (marcador) y de "Ajustes" (controles deslizantes): PROBADO en PC.
- [ ] Tiempo restante consistente (PC + Android). Sin probar:
  - Si el reproductor no informa la duración, se usa la que ese mismo reproductor midió antes para el anime (`durMs` en el historial `cr_history_v1`), y si no hay, los minutos por episodio de AniList (`durMin` / caché de la ficha). Se muestra con "≈" ("≈ -14:06 · Termina a las ≈ 21:40") y pasa al valor real, sin "≈", cuando el reproductor lo sabe.
  - Android: `setEstimatedDuration(ms)` en el puente (MainActivity) deja `est_dur.txt` en filesDir; PlayerActivity (otro proceso) lo lee una vez y lo borra. `playEpisode` no cambió.
  - `applyProgressRaw` también aprende `durMs` cuando `dur` >= 120 s.
- Sinopsis del banner: ya usaba `line-clamp` de 2 líneas; no se cambió. El "…" a mitad de frase es del recorte natural por líneas.
- Descartado por ahora: títulos de tarjeta a 2 líneas, color de "N Episodios", tamaño de etiquetas de la barra lateral (afectan a todas las pantallas con tarjetas; se miden aparte).
- Pendiente: Parte 3 (hero con puntuación/año y "+ Mi lista"), Parte 4 ("Continuar viendo"), rediseño del reproductor de celular y TV (propuesta en Penpot).
- Otros cambios sin registrar antes: arreglo de `.detail-hero` (`flex-shrink: 0`, "Volver" cortado con títulos largos), botón "⌂ Salir (N)", rediseño del reproductor de PC, reintentos del reproductor de Android con reanudación y aviso final.
- [x] Banner de Inicio con línea `★ nota · año · N episodios` (`#hero-meta`). Aplicado; falta verlo en TV/celular.
- [x] "Guardados" / "+ Mi lista" (PC) — PROBADO en PC (pestaña, botón en la ficha y contador):
  - Almacén aparte `cr_saved_v1` (local + nativo "saved"); el historial no se toca.
  - Mi lista tiene tres pestañas: Viendo / Vistos / Guardados. Botón "+ Mi lista" en el banner (`#hero-save`) y en la ficha (`#detail-save-btn`).
  - Foco de teclado/control: banner con ◄ ► entre sus dos botones; la ficha usa `detailActionBtns()` (solo botones visibles).
  - Al empezar a ver un anime guardado, `recordWatch` lo quita de Guardados.
  - Pendiente: probar foco del control remoto en TV y APK de celular (listas separadas por dispositivo, sin sincronizar).
- [x] Fila "Continuar viendo" compacta en Inicio (PC): franja de hasta 5 chips (`#continue-strip`), PROBADA en PC. El banner cede ~100 px (`.has-continue`). Foco: banner ▼ franja ▼ tarjetas. En PC solo "Ep. N" (sin minuto/barra: el historial de PC no guarda `resume`); en Android sí.

## Rediseño del reproductor de celular y TV (2026-12-23)
- Diseño en Penpot (Page 1): `Reproductor / controles` (TV), `Reproductor / ajustes`, `Reproductor / celular (controles)` (escala 0.8125).
- [x] Parte A (compilada; el usuario reporta el reproductor de Android listo): medidas por tipo de equipo. `values/cr_dimens.xml` (celular, compacto) y `values-television/cr_dimens.xml` (TV); `exo_player_control_view.xml` usa `@dimen/cr_*`. Píldoras "Volver al catálogo" y "Audio y subtítulos" más sutiles (`#26FFFFFF`); el ⚙ se cambió por el ícono de línea `drawable/ic_cr_subtitles.xml` (`app:icon`). Si un equipo de TV no reporta modo televisión usará las medidas de celular (más chicas, sigue funcionando).
- [ ] Parte B (aplicada, SIN compilar/probar): botones circulares con `@dimen/cr_btn`/`cr_btn_play` (celular 40/48 dp, TV 44/56 dp), íconos propios (`ic_cr_play/pause/rew10/ffwd10/next`). Se aplican de 3 formas: reemplazo por nombre en `values/cr_exo_icons.xml` (`exo_icon_*` y `exo_styled_controls_*`; los nombres inexistentes se ignoran), `setImageResource` en rew/ffwd y listener `onPlayWhenReadyChanged` para play/pause. Botón central blanco con ícono oscuro; con foco, naranja con ícono blanco (`styleFocus(v, solidWhite)`).
- [ ] Parte C (aplicada, SIN compilar/probar): menús sin emojis. `renderOverlayMenu` mapea el marcador inicial (🔊 💬 🎥 🔎 ✕ ▶ ‹) a íconos de línea (`ic_cr_audio/subtitles/source/search/close/play/back`) sin cambiar los textos ni las firmas de las llamadas. Ancho y texto del menú por `cr_menu_w`/`cr_menu_text`. La pestaña lateral "‹" se reemplazó por la píldora "Episodios" (`cr_episodes_btn`, abajo a la derecha, solo si hay lista de episodios); la tecla MENU sigue abriendo la lista. `episodesTab` queda en null (la lógica D-pad asociada se omite sola). Si algo del foco falla, revertir `installEpisodesTab`.
- Prueba redonda pendiente: ver lista en la respuesta del chat (celular y TV).

## Rediseño de Ajustes y Catálogo en PC (2026-12-23)
- Diseños en Penpot (página "Inicio PC (propuesta)"): `Ajustes / PC (propuesta) · Interfaz / Reproducción / Descargas y claves / Conectando TorBox` y `Catálogo / PC (propuesta minimalista)`.
- Respaldo de los archivos antes del cambio: `respaldo/2026-12-23_antes_ajustes_catalogo/` (main.js y styles.css). No es para git: borrar cuando todo esté probado.
- [ ] Ajustes (SOLO PC, sin probar en la app):
  - `renderSettingsTab()` ahora despacha: Android → `renderSettingsTabClasico()` (el código de siempre, sin cambios); PC → `renderSettingsTabPC()`.
  - Menú de secciones (Interfaz / Reproducción / Descargas y claves, variable `crSetSeccion`) y filas con título + descripción a la izquierda y el control a la derecha: control segmentado (tamaño, audio, red, fuente), círculos de color (acento), botones (claves, bienvenida).
  - La descripción de cada fila es la de la opción elegida (no se perdió ningún texto: aviso de VPN/permiso de red de "Sin TorBox", etc.).
  - Mismas acciones de antes: `setEscala`, `setAcento`, `setAudioModo`, `setRed`, `setFuente`, `editarClave`, `abrirEnlace`, `bienvenidaAbrir`. Claves: estado "Sin configurar"/"✓ Guardada · termina en XXXX", botones "Pegar clave"/"Cambiar clave", "Abrir página", "Mostrar/Ocultar QR".
  - Teclado/control: `settingsKeyPC()`: ▲▼ cambian de fila, ◄► de control dentro de la fila (◄ en el primero va al menú de secciones, ◄ en el menú va a la barra lateral), Enter activa. En el menú de secciones, Enter cambia de sección.
  - La bienvenida ("Último paso: tus claves") abre la sección "Descargas y claves" y deja el foco en "Pegar clave" de TorBox (`data-clave="torbox"`).
  - Android (TV y celular): el mismo renderizador (`renderSettingsTabPC`) con `AJUSTES_NUEVO_ANDROID = true` (poner en `false` para volver al Ajustes antiguo, que sigue en `renderSettingsTabClasico`). Secciones Interfaz / Reproducción / Claves. Tamaño incluye "Automático"; fila "Rendimiento del equipo" (Automático/Liviano/Normal + memoria detectada) en Reproducción; sin fuente ni uso de red (solo PC). Clave de TorBox: botón "Conectar con TorBox" (`linkIniciar`) y, mientras hay conexión en curso, el panel de `linkElemento()` (QR, código, tiempo; Enter cancela) debajo de la fila. Pantalla angosta (<700 px): pestañas arriba y filas en vertical. SIN compilar/probar en equipo. Respaldo: `respaldo/2026-12-23_antes_ajustes_android/`.
- [ ] Catálogo (SOLO CSS, sin probar en la app): bloque al final de `styles.css`, todo con prefijo `#view-catalogo`. Filtros como píldoras compactas, páginas como pestañas con subrayado, tarjetas sin caja con portada 2:3, título y línea gris de género/temporada. No cambia el HTML ni el JS (foco, columnas por `offsetTop`, paginación igual). Se mantiene la línea de temporada (`card-season`) en gris debajo del género.
- Nota de método: la maqueta se revisó con una página de prueba en Chrome headless usando el CSS real (no con la app).

## Paneo de interfaz por pestañas (2026-12-23)
- [ ] Sin probar en la app. Respaldo: `respaldo/2026-12-23_antes_paneo_pestanas/` (styles.css; index.html cambió una línea de texto).
- Mismo estilo minimalista del Catálogo en Buscar, Para ti y Mi lista (cabecera transparente, tarjetas sin caja, portada 2:3) y en el carrusel de Inicio (`#cards-row`). Mi lista: Viendo / Vistos / Guardados como pestañas con subrayado.
- `index.html`: "Se guarda solo en esta TV" → "Se guarda solo en este equipo".
- Textos de ayuda (`.section-hint`, género y temporada) un poco más claros (#9aa0ae). En pantallas de menos de 700 px se ocultan las ayudas de teclado/control remoto (menos `#reco-sub`).
- Todo es CSS (bloque al final de `styles.css`) salvo la línea de texto. No cambia el JS, el foco ni la paginación. Revisión hecha con una página de prueba en Chrome (datos de mentira), no con la app.
- No revisado visualmente: ficha del anime y reproductor.

## Actualizador remoto (2026-12-26)
Estado: `[~]` implementado, **sin probar** (hay que crear un primer Release en GitHub para que encuentre algo).
- Ajustes → **Acerca de**: versión instalada, "Buscar actualizaciones", y si hay una nueva: Android "Descargar e instalar" (descarga → verifica → abre el instalador de Android); PC "Abrir página de descarga".
- Fuente: GitHub Releases de `jerson031/NextAnime-TV-1.0` (`/releases/latest`). Aviso silencioso (toast) 12 s después de abrir, máximo cada 12 h.
- Seguridad (Android, en Kotlin): solo URL `https://github.com/jerson031/NextAnime-TV-1.0/releases/download/...apk`; exige SHA-256 (viene en el texto del release o en `digest`); comprueba mismo paquete y versionCode mayor; Android además exige la misma firma (`crunchy-tv-debug.keystore`).
- Archivos: `main.js` (UPD_*, `updBuscar`, sección "acerca"), `MainActivity.kt` (updStart/updInstall + métodos ExoBridge), `AndroidManifest.xml` (REQUEST_INSTALL_PACKAGES), `entregar.ps1` (parámetro `-version`), nuevo `publicar-version.ps1`.
- IMPORTANTE: guardar copia de `crunchy-tv-debug.keystore` fuera de git; si se pierde, nadie podrá actualizar.
- Pendiente: actualizador automático de PC (`tauri-plugin-updater`, requiere llave de firma generada por el autor), probar flujo completo.

## Fotos de episodios: respaldo Kitsu, temporadas mezcladas y películas (2026-12-27)
Estado: `[~]` aplicado, **sin compilar ni probar** (hace falta `cargo check`, `cargo test` y prueba visual).
- **Respaldo Kitsu** (`metadata/kitsu.rs`, comando `get_episode_thumbs_extra`): si AniList trae menos de 3 fotos de episodios, la ficha las pide a Kitsu en segundo plano (equivalencia por ID de AniList, caché en disco 3 días / 1 día si no hay). Si falla, la ficha queda como antes.
- **Temporadas mezcladas** (`anilist.rs::build_episode_thumbs`): si un mismo número de episodio trae fotos distintas, la lista se descarta entera (caso real: SAO II mostraba las fotos de SAO 1). Una foto repetida en 3+ episodios se descarta. `main.js::episodiosEnRango` ignora episodios con número mayor al total.
- **Películas/OVA/especiales de 1 episodio**: tarjeta con banner/carátula (`decorateSingleCard`) en vez de botón liso.
- Pruebas: SAO II (debe mostrar sus propias fotos o carátulas, nunca las de SAO 1), NANA (fotos de Kitsu), una película, un anime con fotos de AniList (sin cambios).

## Cancelar la carga de un episodio (2026-12-27)
Estado: `[~]` aplicado, **sin compilar ni probar**.
- Bug: al cancelar una carga, la búsqueda/preparación seguía por debajo y abría mpv después (con retraso).
- Arreglo: contador `PLAY_GEN` en `lib.rs` (`play_gen_begin/cancel/now/alive`). Cada intento de reproducción lo sube; `cancel_episode_load` también. El intento se detiene con "Carga cancelada por el usuario." tras buscar fuentes, tras resolver el archivo, antes del selector y antes de abrir mpv; `launch_mpv_player` (PC) lo revisa justo antes de lanzar mpv. En `main.js` la cancelación previa a un episodio nuevo ahora se espera (`await`).
- Prueba: cancelar a los 2 s de empezar un episodio/OVA/película → mpv no debe abrirse después; iniciar otro episodio mientras uno carga → solo debe abrirse el último.
- Pendiente aparte: el torrent ya agregado a rqbit sigue en segundo plano tras cancelar.

## Lista de episodios del reproductor de PC (2026-12-27)
Estado: `[~]` aplicado, sin probar. Al abrir el panel "Episodios" (tecla E o botón), la lista se centra en el episodio que se reproduce (antes empezaba arriba: el `scrollIntoView` se ejecutaba con el panel aún oculto y no hacía nada). Función `centrarEpisodioActualOsd` en `main.js`. Solo PC (el panel no existe en Android).

## Fotos de otra temporada y subtítulos en teléfonos (2026-12-31)
Estado: `[~]` aplicado, **sin compilar ni probar** (hace falta `cargo`-no cambia-, compilar APK y probar en teléfono).
- **Fotos (JoJo DiU mostraba otra temporada):** `episodiosEnRango(list, anime, estricto)` en `main.js`. Para AniList (estricto): se descarta la lista entera si algún número supera el total del anime, o si el anime está FINISHED y la lista cubre menos del 60 %. En ambos casos entra Kitsu. Para Kitsu solo se quitan los números mayores al total.
- **Subtítulos (teléfono: sin espacios y colores raros por libass):** nuevo ajuste Android "Subtítulos con estilo" (auto | estilo | simple), `DeviceProfile.useStyledSubs`. Auto = con estilo solo en TV que no sea de gama baja; en teléfonos, simples. Antes dependía de "gama baja", que también apaga fotos y animaciones. `PlayerActivity.kt` elige la fábrica de medios con este ajuste. El control está solo en el diseño nuevo de Ajustes (el clásico no lo tiene).
- Pruebas: JoJo DiU en teléfono (fotos de su temporada o carátulas, nunca de otra); mismo episodio con subtítulos: simples en auto, con estilo si se elige "Con estilo"; TV sigue con estilo en auto.
