package com.nextsam.app

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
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
    private var netMonitorRegistered = false

    @Volatile
    private var currentNetHandle: Long = 0L

    @Volatile
    private var lastTransport: String = ""

    @Volatile
    private var lastValidated: Boolean = false

    @Volatile
    var onResponse: ((id: Long, ok: Boolean, payloadJson: String) -> Unit)? = null

    @Volatile
    var onEvent: ((event: String, payloadJson: String) -> Unit)? = null

    private var appContext: Context? = null
    private val mainHandler = Handler(Looper.getMainLooper())

    fun ensureInitialized(context: Context) {
        val ctx = context.applicationContext
        appContext = ctx
        if (!initialized) {
            synchronized(this) {
                if (!initialized) {
                    try {
                        initialized = nativeInit(ctx.filesDir.absolutePath)
                    } catch (t: Throwable) {
                        Log.e(TAG, "nativeInit failed", t)
                    }
                }
            }
        }
        if (initialized && !netMonitorRegistered) {
            registerGlobalNetworkMonitor(ctx)
        }
    }

    private fun describeTransport(caps: NetworkCapabilities?): String {
        if (caps == null) return "Online"
        return when {
            caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "Wi-Fi"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "4G/5G"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "Ethernet"
            caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) -> "VPN"
            else -> "Online"
        }
    }

    private fun registerGlobalNetworkMonitor(ctx: Context) {
        synchronized(this) {
            if (netMonitorRegistered) return
            try {
                val cm = ctx.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
                val cb = object : ConnectivityManager.NetworkCallback() {
                    override fun onAvailable(network: Network) {
                        try {
                            val caps = cm.getNetworkCapabilities(network)
                            val transport = describeTransport(caps)
                            val handle = network.networkHandle
                            val validated = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
                            currentNetHandle = handle
                            lastTransport = transport
                            lastValidated = validated
                            nativeOnNetworkChanged(transport, true, handle)
                        } catch (_: Throwable) {
                        }
                    }

                    override fun onCapabilitiesChanged(network: Network, caps: NetworkCapabilities) {
                        try {
                            val handle = network.networkHandle
                            val transport = describeTransport(caps)
                            val hasNet = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
                            val validated = caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED)
                            val changed = (handle != currentNetHandle)
                                || (transport != lastTransport)
                                || (validated && !lastValidated)
                            if (changed) {
                                currentNetHandle = handle
                                lastTransport = transport
                                lastValidated = validated
                                nativeOnNetworkChanged(transport, hasNet, handle)
                            }
                        } catch (_: Throwable) {
                        }
                    }

                    override fun onLost(network: Network) {
                        try {
                            val active = cm.activeNetwork
                            if (active != null && active.networkHandle != network.networkHandle) {
                                val caps = cm.getNetworkCapabilities(active)
                                val transport = describeTransport(caps)
                                val handle = active.networkHandle
                                currentNetHandle = handle
                                lastTransport = transport
                                lastValidated = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
                                nativeOnNetworkChanged(transport, true, handle)
                            } else {
                                currentNetHandle = 0L
                                lastTransport = "Sem rede"
                                lastValidated = false
                                nativeOnNetworkChanged("Sem rede", false, 0L)
                            }
                        } catch (_: Throwable) {
                        }
                    }
                }
                cm.registerDefaultNetworkCallback(cb)
                netMonitorRegistered = true
                // Push initial network state right away
                probeCurrentNetwork(ctx)
            } catch (t: Throwable) {
                Log.e(TAG, "registerDefaultNetworkCallback failed", t)
            }
        }
    }

    /** Called on Activity resume to immediately re-verify or recover connectivity after Doze/screen-off. */
    fun probeCurrentNetwork(ctx: Context) {
        if (!initialized) return
        try {
            val cm = ctx.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager ?: return
            val active = cm.activeNetwork
            if (active == null) {
                currentNetHandle = 0L
                lastTransport = "Sem rede"
                lastValidated = false
                nativeOnNetworkChanged("Sem rede", false, 0L)
            } else {
                val caps = cm.getNetworkCapabilities(active)
                val hasNet = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
                val transport = describeTransport(caps)
                val handle = active.networkHandle
                currentNetHandle = handle
                lastTransport = transport
                lastValidated = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
                nativeOnNetworkChanged(transport, hasNet, handle)
            }
        } catch (_: Throwable) {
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
    external fun nativeOnNetworkChanged(transport: String, hasInternet: Boolean, netHandle: Long)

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
