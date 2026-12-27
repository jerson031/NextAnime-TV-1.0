package com.nextanime.tv

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.JavascriptInterface
import android.webkit.WebView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat

class MainActivity : TauriActivity() {

    private var webViewRef: WebView? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var webViewAttached = false
    private var ignoreBackUntilMs: Long = 0L
    private var pendingOpenSourcesFromIntent = false
    @Volatile private var pendingOpenSubsMs: Long = -1L

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        hideSystemBars()

        if (intent?.getBooleanExtra("OPEN_SOURCES", false) == true) {
            intent.removeExtra("OPEN_SOURCES")
            pendingOpenSourcesFromIntent = true
        }

        mainHandler.post {
            findViewById<ViewGroup>(android.R.id.content)?.let { rootContent ->
                attachWebViewBridge(rootContent, attempt = 0)
            }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (intent.getBooleanExtra("OPEN_SOURCES", false)) {
            intent.removeExtra("OPEN_SOURCES")
            pendingOpenSourcesFromIntent = true
            if (webViewAttached) {
                triggerOpenSourcesModal()
            }
        }
    }

    private fun hideSystemBars() {
        val insetsController = WindowCompat.getInsetsController(window, window.decorView)
        insetsController.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        insetsController.hide(WindowInsetsCompat.Type.systemBars())
    }

    private fun attachWebViewBridge(root: ViewGroup, attempt: Int) {
        if (webViewAttached || attempt > 40) return

        mainHandler.postDelayed({
            if (webViewAttached) return@postDelayed
            val wv = findWebView(root)
            if (wv != null) {
                webViewRef = wv
                wv.addJavascriptInterface(ExoBridge(), "AndroidExo")
                wv.isFocusable = true
                wv.isFocusableInTouchMode = true
                wv.requestFocus()
               webViewAttached = true
               val flagFile = java.io.File(applicationContext.filesDir, "open_sources.flag")
               if (flagFile.exists() || pendingOpenSourcesFromIntent) {
               flagFile.delete()
               triggerOpenSourcesModal()
            }
               checkSubsFlagAndTrigger()
            } else {
                attachWebViewBridge(root, attempt + 1)
            }
        }, 150L)
    }

    private fun triggerOpenSourcesModal() {
        pendingOpenSourcesFromIntent = false
        mainHandler.postDelayed({
            webViewRef?.evaluateJavascript(
                """
                (function() {
                    let tries = 0;
                    function attemptOpen() {
                        if (typeof window.openSourcesForCurrentEpisode === 'function') {
                            window.openSourcesForCurrentEpisode();
                        } else if (tries < 60) {
                            tries++;
                            setTimeout(attemptOpen, 150);
                        }
                    }
                    attemptOpen();
                })();
                """.trimIndent(),
                null
            )
        }, 200L)
    }

    /** Lee open_subs.flag (posición en ms) escrito por PlayerActivity y abre el selector de subtítulos. */
    private fun takeSubsFlag(): Long {
        val f = java.io.File(applicationContext.filesDir, "open_subs.flag")
        if (!f.exists()) return -1L
        val ms = try { f.readText().trim().toLongOrNull() ?: 0L } catch (_: Exception) { 0L }
        f.delete()
        return if (ms < 0L) 0L else ms
    }

    private fun takeEpFlag(): Int {
        val f = java.io.File(applicationContext.filesDir, "play_ep.flag")
        if (!f.exists()) return 0
        val ep = try { f.readText().trim().toIntOrNull() ?: 0 } catch (_: Exception) { 0 }
        f.delete()
        return ep
    }

    private fun checkSubsFlagAndTrigger() {
        val ms = takeSubsFlag()
        if (ms >= 0L) pendingOpenSubsMs = ms
        if (pendingOpenSubsMs >= 0L && webViewAttached) {
            val v = pendingOpenSubsMs
            pendingOpenSubsMs = -1L
            triggerOpenSubsModal(v)
        }
    }

    private fun triggerOpenSubsModal(startMs: Long) {
        mainHandler.postDelayed({
            webViewRef?.evaluateJavascript(
                """
                (function() {
                    let tries = 0;
                    function attemptOpen() {
                        if (typeof window.openSubtitlePickerForCurrentEpisode === 'function') {
                            window.openSubtitlePickerForCurrentEpisode($startMs);
                        } else if (tries < 60) {
                            tries++;
                            setTimeout(attemptOpen, 150);
                        }
                    }
                    attemptOpen();
                })();
                """.trimIndent(),
                null
            )
        }, 200L)
    }

    private fun findWebView(view: View): WebView? {
        if (view is WebView) return view
        if (view is ViewGroup) {
            for (i in 0 until view.childCount) {
                val found = findWebView(view.getChildAt(i))
                if (found != null) return found
            }
        }
        return null
    }

    override fun dispatchKeyEvent(event: KeyEvent): Boolean {
        if (event.keyCode == KeyEvent.KEYCODE_BACK ||
            event.keyCode == KeyEvent.KEYCODE_DPAD_CENTER ||
            event.keyCode == KeyEvent.KEYCODE_ENTER
        ) {
            if (SystemClock.uptimeMillis() < ignoreBackUntilMs) {
                return true
            }
            if (event.keyCode == KeyEvent.KEYCODE_BACK) {
                if (event.action == KeyEvent.ACTION_DOWN) {
                    webViewRef?.evaluateJavascript(
                        "window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape' }));",
                        null
                    )
                }
                return true
            }
        }
        return super.dispatchKeyEvent(event)
    }

        override fun onPause() {
        super.onPause()
        webViewRef?.onPause()
        webViewRef?.pauseTimers()
    }

    override fun onResume() {
        super.onResume()
        webViewRef?.onResume()
        webViewRef?.resumeTimers()
        hideSystemBars()
        ignoreBackUntilMs = SystemClock.uptimeMillis() + 600L

        if (intent?.getBooleanExtra("OPEN_SOURCES", false) == true) {
            intent.removeExtra("OPEN_SOURCES")
            pendingOpenSourcesFromIntent = true
        }

        val flagFile = java.io.File(applicationContext.filesDir, "open_sources.flag")
        android.util.Log.d("CR_TV", "onResume check flag exists=${flagFile.exists()} attached=$webViewAttached")
        if (flagFile.exists()) {
            flagFile.delete()
            pendingOpenSourcesFromIntent = true
        }

        // IIFE + try/catch por paso: un `const` global repetido o un fallo en updateFocus()
        // ya no impide que se ejecute crHandleReturnFromPlayer().
        val returnJs = """
            (function () {
              try { document.documentElement.classList.remove('playing-mode'); document.body.classList.remove('playing-mode'); } catch (e) {}
              try { var osd = document.getElementById('player-osd'); if (osd) osd.classList.add('hidden'); } catch (e) {}
              try { if (typeof isPlayerOpen !== 'undefined') isPlayerOpen = false; } catch (e) {}
              try { if (typeof updateFocus === 'function') updateFocus(); } catch (e) {}
              try { if (typeof window.crHandleReturnFromPlayer === 'function') window.crHandleReturnFromPlayer(); } catch (e) {}
            })();
        """.trimIndent()
        webViewRef?.evaluateJavascript(returnJs, null)
        // Reintento: si el flag de cambio de episodio sigue en disco, JS aún no lo consumió
        mainHandler.postDelayed({
            val f = java.io.File(applicationContext.filesDir, "play_ep.flag")
            if (f.exists()) {
                android.util.Log.d("CR_TV", "onResume retry: play_ep.flag sigue existiendo")
                webViewRef?.evaluateJavascript(returnJs, null)
            }
        }, 800L)
        webViewRef?.requestFocus()

        if (pendingOpenSourcesFromIntent && webViewAttached) {
            triggerOpenSourcesModal()
        }
        if (webViewAttached) {
            checkSubsFlagAndTrigger()
        }
    }


    override fun onDestroy() {
        mainHandler.removeCallbacksAndMessages(null)
        webViewRef = null
        super.onDestroy()
    }

    // ---------- Actualización remota (solo la dispara el usuario desde Ajustes → Acerca de) ----------
    @Volatile private var updState = "idle"   // idle | downloading | ready | error
    @Volatile private var updPct = 0
    @Volatile private var updMsg = ""
    @Volatile private var updCancelled = false
    @Volatile private var updFile: java.io.File? = null
    private val updPrefix = "https://github.com/jerson031/NextAnime-TV-1.0/releases/download/"
    private val updMaxBytes = 200L * 1024 * 1024

    private fun updStart(url: String, sha: String): String {
        if (updState == "downloading") return "ok"
        if (!url.startsWith(updPrefix) || !url.endsWith(".apk")) return "error:Dirección de descarga no permitida"
        val want = sha.trim().lowercase()
        if (!Regex("^[0-9a-f]{64}$").matches(want)) return "error:Esta versión no trae código de verificación"
        updState = "downloading"; updPct = 0; updMsg = ""; updCancelled = false; updFile = null
        Thread {
            var conn: java.net.HttpURLConnection? = null
            try {
                val dir = java.io.File(applicationContext.cacheDir, "updates")
                dir.mkdirs()
                dir.listFiles()?.forEach { it.delete() }
                val out = java.io.File(dir, "NextAnime-update.apk")
                conn = (java.net.URL(url).openConnection() as java.net.HttpURLConnection).apply {
                    connectTimeout = 15000; readTimeout = 30000; instanceFollowRedirects = true
                    setRequestProperty("User-Agent", "NextAnimeTV-updater")
                }
                if (conn.responseCode != 200) throw Exception("El servidor respondió " + conn.responseCode)
                val total = conn.contentLengthLong
                if (total > updMaxBytes) throw Exception("El archivo es demasiado grande")
                val md = java.security.MessageDigest.getInstance("SHA-256")
                var done = 0L
                conn.inputStream.use { ins ->
                    out.outputStream().use { os ->
                        val buf = ByteArray(64 * 1024)
                        while (true) {
                            if (updCancelled) throw Exception("Descarga cancelada")
                            val n = ins.read(buf)
                            if (n < 0) break
                            os.write(buf, 0, n); md.update(buf, 0, n); done += n
                            if (done > updMaxBytes) throw Exception("El archivo es demasiado grande")
                            if (total > 0) updPct = ((done * 100) / total).toInt()
                        }
                    }
                }
                val got = md.digest().joinToString("") { "%02x".format(it) }
                if (got != want) { out.delete(); throw Exception("La descarga no coincide con el código de verificación") }
                val info = packageManager.getPackageArchiveInfo(out.absolutePath, 0)
                if (info == null || info.packageName != packageName) { out.delete(); throw Exception("El archivo no es de esta app") }
                val cur = packageManager.getPackageInfo(packageName, 0)
                val curCode = if (Build.VERSION.SDK_INT >= 28) cur.longVersionCode else cur.versionCode.toLong()
                val newCode = if (Build.VERSION.SDK_INT >= 28) info.longVersionCode else info.versionCode.toLong()
                if (newCode <= curCode) { out.delete(); throw Exception("Esa versión no es más nueva que la instalada") }
                updFile = out; updPct = 100; updState = "ready"
            } catch (e: Exception) {
                updMsg = e.message ?: "Error al descargar"; updState = "error"
            } finally {
                try { conn?.disconnect() } catch (_: Exception) {}
            }
        }.start()
        return "ok"
    }

    private fun updInstall(): String {
        val f = updFile
        if (updState != "ready" || f == null || !f.exists()) return "error:No hay una descarga lista"
        if (Build.VERSION.SDK_INT >= 26 && !packageManager.canRequestPackageInstalls()) {
            try {
                startActivity(
                    Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, android.net.Uri.parse("package:" + packageName))
                        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                )
            } catch (_: Exception) {}
            return "permiso"
        }
        return try {
            val uri = androidx.core.content.FileProvider.getUriForFile(this, packageName + ".fileprovider", f)
            startActivity(
                Intent(Intent.ACTION_VIEW)
                    .setDataAndType(uri, "application/vnd.android.package-archive")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            )
            "ok"
        } catch (e: Exception) {
            "error:" + (e.message ?: "No se pudo abrir el instalador")
        }
    }

      inner class ExoBridge {
        /** Versión instalada (versionName), para "Ajustes → Acerca de". */
        @JavascriptInterface
        fun appVersion(): String {
            return try { packageManager.getPackageInfo(packageName, 0).versionName ?: "" } catch (_: Exception) { "" }
        }

        @JavascriptInterface
        fun updateStart(url: String, sha256: String): String = updStart(url, sha256)

        @JavascriptInterface
        fun updateStatus(): String {
            val o = org.json.JSONObject()
            o.put("state", updState); o.put("pct", updPct); o.put("msg", updMsg)
            return o.toString()
        }

        @JavascriptInterface
        fun updateCancel() {
            updCancelled = true
            if (updState != "downloading") { updState = "idle" }
        }

        @JavascriptInterface
        fun updateInstall(): String = updInstall()

        /** Duración estimada (ms) del episodio que se va a abrir; el reproductor (otro proceso) la lee por archivo. 0 = sin estimación. */
        @JavascriptInterface
        fun setEstimatedDuration(ms: Long) {
            try {
                java.io.File(applicationContext.filesDir, "est_dur.txt").writeText(if (ms > 0L) ms.toString() else "0")
            } catch (_: Exception) {}
        }

        @JavascriptInterface
        fun consumeOpenSourcesFlag(): Boolean {
            val flagFile = java.io.File(applicationContext.filesDir, "open_sources.flag")
            if (flagFile.exists()) {
                flagFile.delete()
                pendingOpenSourcesFromIntent = false
                android.util.Log.d("CR_TV", "consumeOpenSourcesFlag -> TRUE (leído por JS)")
                return true
            }
            return false
        }

        /** Devuelve la posición (ms) guardada por el reproductor, o -1 si no hay flag. */
        @JavascriptInterface
        fun consumeOpenSubsFlag(): Long {
            val ms = takeSubsFlag()
            if (ms >= 0L) {
                pendingOpenSubsMs = -1L
                android.util.Log.d("CR_TV", "consumeOpenSubsFlag -> $ms (leído por JS)")
            }
            return ms
        }

        /** true si la interfaz debe usar el modo liviano (según el ajuste "perfil" y la detección del equipo). */
        @JavascriptInterface
        fun isLowEnd(): Boolean = DeviceProfile.isLowEnd(applicationContext)

        /** "ramMb|detectadoGamaBaja|modo" para la pantalla de Ajustes. */
        @JavascriptInterface
        fun deviceInfo(): String =
            "${DeviceProfile.totalRamMb(applicationContext)}|${DeviceProfile.detectedLow(applicationContext)}|${DeviceProfile.mode(applicationContext)}"

        /** Guardado inmediato (con fsync) de pequeños JSON: el WebView puede perder localStorage si el proceso muere. */
        @JavascriptInterface
        fun writeKv(name: String, value: String): Boolean {
            return try {
                val safe = name.replace(Regex("[^a-zA-Z0-9_]"), "_")
                val dir = applicationContext.filesDir
                val tmp = java.io.File(dir, "kv_$safe.json.tmp")
                java.io.FileOutputStream(tmp).use { out ->
                    out.write(value.toByteArray(Charsets.UTF_8))
                    out.fd.sync()
                }
                tmp.renameTo(java.io.File(dir, "kv_$safe.json"))
            } catch (_: Exception) {
                false
            }
        }

        @JavascriptInterface
        fun readKv(name: String): String {
            return try {
                val safe = name.replace(Regex("[^a-zA-Z0-9_]"), "_")
                val f = java.io.File(applicationContext.filesDir, "kv_$safe.json")
                if (f.exists()) f.readText(Charsets.UTF_8) else ""
            } catch (_: Exception) {
                ""
            }
        }

        /** "animeId|episodio|posMs|durMs" guardado por el reproductor, o "" si no hay. */
        @JavascriptInterface
        fun consumeProgress(): String {
            val f = java.io.File(applicationContext.filesDir, "progress.txt")
            if (!f.exists()) return ""
            val raw = try { f.readText().trim() } catch (_: Exception) { "" }
            f.delete()
            return raw
        }

        /** Episodio pedido desde el reproductor (siguiente / lista), o 0 si no hay. */
        @JavascriptInterface
        fun consumePlayEpFlag(): Int = takeEpFlag()

        /** Mensajes del JS hacia logcat (etiqueta CR_TV) para diagnosticar. */
        @JavascriptInterface
        fun log(msg: String) {
            android.util.Log.d("CR_TV", "JS " + msg)
        }

        @JavascriptInterface
        fun playEpisode(
            url: String, subtitlePath: String?, title: String?, startMs: Long,
            epNum: Int, epMax: Int, animeKey: String?
        ) {
            mainHandler.post {
                val intent = Intent(this@MainActivity, PlayerActivity::class.java).apply {
                    putExtra("VIDEO_URL", url)
                    putExtra("SUBTITLE_PATH", subtitlePath)
                    putExtra("EPISODE_TITLE", title)
                    putExtra("START_MS", startMs)
                    putExtra("EP_NUM", epNum)
                    putExtra("EP_MAX", epMax)
                    putExtra("ANIME_KEY", animeKey ?: "")
                }
                startActivity(intent)
            }
        }

        @JavascriptInterface
        fun playWithTitle(url: String, subtitlePath: String?, title: String?) {
            playWithTitleAt(url, subtitlePath, title, 0L)
        }

        @JavascriptInterface
        fun playWithTitleAt(url: String, subtitlePath: String?, title: String?, startMs: Long) {
            mainHandler.post {
                val intent = Intent(this@MainActivity, PlayerActivity::class.java).apply {
                    putExtra("VIDEO_URL", url)
                    putExtra("SUBTITLE_PATH", subtitlePath)
                    putExtra("EPISODE_TITLE", title)
                    putExtra("START_MS", startMs)
                }
                startActivity(intent)
            }
        }

        @JavascriptInterface
        fun pauseToggle() {}

        @JavascriptInterface
        fun seekTo(seconds: Double) {}

        @JavascriptInterface
        fun seekRelative(offsetSeconds: Double) {}

        @JavascriptInterface
        fun stop() {}

        @JavascriptInterface
        fun setTrack(trackType: String, trackIndex: Int) {}

        @JavascriptInterface
        fun getStatusJson(): String {
            return """{"paused":false,"time_pos":0.0,"duration":0.0,"tracks":[]}"""
        }


        
    }
}