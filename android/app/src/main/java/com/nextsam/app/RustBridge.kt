package com.nextsam.app

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.util.Log
import org.json.JSONObject

object RustBridge {
    private const val TAG = "NextSAM.RustBridge"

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
                    try {
                        initialized = nativeInit(context.applicationContext.filesDir.absolutePath)
                    } catch (t: Throwable) {
                        Log.e(TAG, "nativeInit failed", t)
                    }
                }
            }
        }
    }

    @JvmStatic
    external fun nativeInit(dataDir: String): Boolean

    @JvmStatic
    external fun nativeRpc(reqId: Long, method: String, paramsJson: String)

    @JvmStatic
    external fun nativeStopAll()

    @JvmStatic
    external fun nativeSetPaused(paused: Boolean)

    @JvmStatic
    external fun nativeOnNetworkChanged(transport: String)

    @JvmStatic
    external fun nativeRestoreIfNeeded(sessionJson: String)

    @JvmStatic
    fun onNativeResponse(reqId: Long, ok: Boolean, payloadJson: String) {
        mainHandler.post {
            try {
                onResponse?.invoke(reqId, ok, payloadJson)
            } catch (t: Throwable) {
                Log.e(TAG, "onNativeResponse dispatch error", t)
            }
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
                        val paused = obj.optBoolean("paused", false)
                        val title = obj.optString("title", "NextSAM")
                        val detail = obj.optString("detail", "")
                        NextSamService.updateFromRust(ctx, active, paused, title, detail)
                    } catch (t: Throwable) {
                        Log.e(TAG, "notificationUpdate failed", t)
                    }
                }
                "vaultSaveAccount" -> {
                    try {
                        AccountVault.saveSessionJson(ctx, payloadJson)
                    } catch (t: Throwable) {
                        Log.e(TAG, "vaultSaveAccount failed", t)
                    }
                }
            }
        }

        mainHandler.post {
            try {
                onEvent?.invoke(event, payloadJson)
            } catch (t: Throwable) {
                Log.e(TAG, "onNativeEvent dispatch error", t)
            }
        }
    }
}
