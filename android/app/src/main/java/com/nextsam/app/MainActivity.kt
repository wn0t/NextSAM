package com.nextsam.app

import android.Manifest
import android.annotation.SuppressLint
import android.content.pm.PackageManager
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.webkit.JavascriptInterface
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.webkit.WebViewAssetLoader
import org.json.JSONObject

class MainActivity : AppCompatActivity() {

    private lateinit var webView: WebView

    private val notifPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { /* User choice respected */ }

    @SuppressLint("SetJavaScriptEnabled")
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Pure OLED black system bars matching NextSAM's OLED theme
        WindowCompat.setDecorFitsSystemWindows(window, true)
        window.statusBarColor = Color.BLACK
        window.navigationBarColor = Color.BLACK

        RustBridge.ensureInitialized(this)

        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            if (ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED
            ) {
                notifPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
            }
        }

        val assetLoader = WebViewAssetLoader.Builder()
            .addPathHandler("/", WebViewAssetLoader.AssetsPathHandler(this))
            .build()

        webView = WebView(this).apply {
            setBackgroundColor(Color.BLACK)
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.mediaPlaybackRequiresUserGesture = false

            webViewClient = object : WebViewClient() {
                override fun shouldInterceptRequest(
                    view: WebView,
                    request: WebResourceRequest
                ): WebResourceResponse? {
                    val uri = request.url
                    // Map root paths (`/style.css`, `/app.js`, `/logo.png`) cleanly into `assets/www/`
                    if (uri.host == "appassets.androidplatform.net") {
                        val path = uri.path ?: "/"
                        val mapped = if (path.startsWith("/www/")) {
                            uri
                        } else {
                            uri.buildUpon().path("/www$path").build()
                        }
                        return assetLoader.shouldInterceptRequest(mapped)
                    }
                    return super.shouldInterceptRequest(view, request)
                }
            }

            addJavascriptInterface(AndroidJsBridge(), "NextSAMAndroid")
        }

        setContentView(webView)

        RustBridge.onResponse = { id, ok, payloadJson ->
            val wrapper = JSONObject().apply {
                put("id", id)
                put("ok", ok)
                if (ok) {
                    put("data", parseJsonOrString(payloadJson))
                } else {
                    put("error", parseJsonOrString(payloadJson))
                }
            }
            evalJs("window.__nextsamResolve && window.__nextsamResolve($wrapper);")
        }

        RustBridge.onEvent = { event, payloadJson ->
            val ev = JSONObject.quote(event)
            evalJs("window.__nextsamEvent && window.__nextsamEvent($ev, $payloadJson);")
        }

        webView.loadUrl("https://appassets.androidplatform.net/www/index.html")
    }

    private fun parseJsonOrString(raw: String): Any {
        val trimmed = raw.trim()
        return try {
            when {
                trimmed.startsWith("{") -> JSONObject(trimmed)
                trimmed.startsWith("[") -> org.json.JSONArray(trimmed)
                trimmed.startsWith("\"") -> JSONObject("{\"v\":$trimmed}").get("v")
                else -> trimmed
            }
        } catch (_: Exception) {
            trimmed
        }
    }

    private fun evalJs(script: String) {
        if (!isFinishing && !isDestroyed) {
            webView.post { webView.evaluateJavascript(script, null) }
        }
    }

    override fun onDestroy() {
        RustBridge.onResponse = null
        RustBridge.onEvent = null
        super.onDestroy()
    }

    inner class AndroidJsBridge {
        @JavascriptInterface
        fun postMessage(rawJson: String) {
            try {
                val msg = JSONObject(rawJson)
                val id = msg.optLong("id", -1L)
                val method = msg.optString("method", "")
                val params = msg.optJSONObject("params") ?: JSONObject()

                // Handle Android-native Keystore Multi-Account Vault & Battery APIs directly
                when (method) {
                    "getAccounts" -> {
                        val arr = AccountVault.listAccountsForUi(this@MainActivity)
                        respond(id, true, arr.toString())
                        return
                    }
                    "switchAccount" -> {
                        val sid = params.optString("steamId64", "")
                        val session = AccountVault.getSession(this@MainActivity, sid)
                        if (session == null) {
                            respond(id, false, JSONObject.quote("Sessão não encontrada no cofre."))
                            return
                        }
                        AccountVault.setActiveSteamId(this@MainActivity, sid)
                        val wrapped = JSONObject().put("session", session)
                        RustBridge.nativeRpc(id, "connectVaultAccount", wrapped.toString())
                        return
                    }
                    "removeVaultAccount" -> {
                        val sid = params.optString("steamId64", "")
                        AccountVault.removeAccount(this@MainActivity, sid)
                        val arr = AccountVault.listAccountsForUi(this@MainActivity)
                        respond(id, true, arr.toString())
                        return
                    }
                    "autoConnectVault" -> {
                        val session = AccountVault.getActiveSession(this@MainActivity)
                        if (session == null) {
                            respond(id, true, JSONObject().put("connected", false).toString())
                            return
                        }
                        val wrapped = JSONObject().put("session", session)
                        RustBridge.nativeRpc(id, "connectVaultAccount", wrapped.toString())
                        return
                    }
                    "getBatteryStatus" -> {
                        val res = JSONObject().put(
                            "exempt",
                            BatteryCompat.isIgnoringBatteryOptimizations(this@MainActivity)
                        )
                        respond(id, true, res.toString())
                        return
                    }
                    "requestBatteryExemption" -> {
                        runOnUiThread {
                            BatteryCompat.requestIgnoreBatteryOptimizations(this@MainActivity)
                        }
                        respond(id, true, JSONObject().put("ok", true).toString())
                        return
                    }
                }

                // Forward everything else directly into Rust Tokio Engine via JNI!
                RustBridge.nativeRpc(id, method, params.toString())
            } catch (e: Exception) {
                e.printStackTrace()
            }
        }

        private fun respond(id: Long, ok: Boolean, json: String) {
            if (id <= 0) return
            RustBridge.onNativeResponse(id, ok, json)
        }
    }
}
