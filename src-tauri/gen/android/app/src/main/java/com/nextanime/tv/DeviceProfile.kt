package com.nextanime.tv

import android.app.ActivityManager
import android.app.UiModeManager
import android.content.Context
import android.content.res.Configuration
import java.io.File

/**
 * Perfil de rendimiento del equipo (TV y celular).
 * El ajuste "perfil" lo guarda la interfaz con writeKv (archivo kv_perfil.json): auto | low | normal.
 * En "auto" se considera gama baja un equipo marcado como de poca RAM por Android o con ~1,75 GB o menos.
 * Lo leen MainActivity (puente con la interfaz) y PlayerActivity (proceso :player).
 */
object DeviceProfile {
    private const val LOW_RAM_LIMIT_MB = 1792L

    /** "auto", "low" o "normal". Cualquier otro valor se trata como "auto". */
    fun mode(ctx: Context): String {
        return try {
            val f = File(ctx.filesDir, "kv_perfil.json")
            if (!f.exists()) return "auto"
            val v = f.readText(Charsets.UTF_8).trim().trim('"').lowercase()
            if (v == "low" || v == "normal") v else "auto"
        } catch (_: Exception) {
            "auto"
        }
    }

    /** Ajuste "Audio latino" de la interfaz (archivo kv_audio_modo.json = "latino"). Por defecto false. */
    fun latinoAudio(ctx: Context): Boolean {
        return try {
            val f = File(ctx.filesDir, "kv_audio_modo.json")
            f.exists() && f.readText(Charsets.UTF_8).trim().trim('"').lowercase() == "latino"
        } catch (_: Exception) {
            false
        }
    }

    /** Ajuste "Subtítulos con estilo" (archivo kv_subs_estilo.json): auto | estilo | simple. */
    fun subsEstiloModo(ctx: Context): String {
        return try {
            val f = File(ctx.filesDir, "kv_subs_estilo.json")
            if (!f.exists()) return "auto"
            val v = f.readText(Charsets.UTF_8).trim().trim('"').lowercase()
            if (v == "estilo" || v == "simple") v else "auto"
        } catch (_: Exception) {
            "auto"
        }
    }

    fun isTv(ctx: Context): Boolean {
        return try {
            val um = ctx.getSystemService(Context.UI_MODE_SERVICE) as UiModeManager
            um.currentModeType == Configuration.UI_MODE_TYPE_TELEVISION
        } catch (_: Exception) {
            false
        }
    }

    /**
     * true = subtítulos ASS con estilo (libass). En "auto" solo en TV que no sea de gama baja:
     * en algunos teléfonos libass dibuja el texto sin espacios y con colores raros.
     */
    fun useStyledSubs(ctx: Context): Boolean = when (subsEstiloModo(ctx)) {
        "estilo" -> true
        "simple" -> false
        else -> !isLowEnd(ctx) && isTv(ctx)
    }

    fun totalRamMb(ctx: Context): Long {
        return try {
            val am = ctx.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            val info = ActivityManager.MemoryInfo()
            am.getMemoryInfo(info)
            info.totalMem / (1024L * 1024L)
        } catch (_: Exception) {
            0L
        }
    }

    /** Lo que detecta el sistema, sin tener en cuenta el ajuste del usuario. */
    fun detectedLow(ctx: Context): Boolean {
        return try {
            val am = ctx.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
            val ram = totalRamMb(ctx)
            am.isLowRamDevice || (ram in 1..LOW_RAM_LIMIT_MB)
        } catch (_: Exception) {
            false
        }
    }

    fun isLowEnd(ctx: Context): Boolean = when (mode(ctx)) {
        "low" -> true
        "normal" -> false
        else -> detectedLow(ctx)
    }
}
