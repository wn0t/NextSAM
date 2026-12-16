package com.nextsam.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONObject

object RustBridge {
    init {
        System.loadLibrary("nextsam_android")
    }

    @Volatile
    private var initialized = false

    @Volatile
    var onResponse: ((id: Long, ok: Boolean, payloadJson: String) -> Unit)? = null

    @Volatile
    var onEvent: ((event: String, payloadJson: String) -> Unit)? = null

    private var appContext: Context? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    fun ensureInitialized(context: Context) {
        appContext = context.applicationContext
        if (!initialized) {
            synchronized(this) {
                if (!initialized) {
                    initialized = nativeInit(context.applicationContext.filesDir.absolutePath)
                }
            }
        }
    }

    external fun nativeInit(dataDir: String): Boolean
    external fun nativeRpc(reqId: Long, method: String, paramsJson: String)
    external fun nativeStopAll()

    @JvmStatic
    fun onNativeResponse(reqId: Long, ok: Boolean, payloadJson: String) {
        mainHandler.post {
            onResponse?.invoke(reqId, ok, payloadJson)
        }
    }

    @JvmStatic
    fun onNativeEvent(event: String, payloadJson: String) {
        val ctx = appContext
        if (ctx != null) {
            when (event) {
                "notificationUpdate" -> {
                    try {
                        val obj = JSONObject(payloadJson)
                        val active = obj.optBoolean("active", false)
                        val title = obj.optString("title", "NextSAM")
                        val detail = obj.optString("detail", "")
                        NextSamService.updateFromRust(ctx, active, title, detail)
                    } catch (_: Exception) {
                    }
                }
                "vaultSaveAccount" -> {
                    try {
                        AccountVault.saveSessionJson(ctx, payloadJson)
                    } catch (_: Exception) {
                    }
                }
            }
        }

        mainHandler.post {
            onEvent?.invoke(event, payloadJson)
        }
    }
}
