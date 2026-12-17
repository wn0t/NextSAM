package com.nextsam.app

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Multi-Account Vault backed by Android Keystore (AES-256-GCM).
 * Stores multiple Steam Web/CM sessions securely so the user can switch accounts with 1 tap.
 */
object AccountVault {
    private const val PREFS = "nextsam_vault_v1"
    private const val KEY_ACCOUNTS = "accounts_cipher"
    private const val KEY_ACTIVE = "active_steam_id"
    private const val KEYSTORE = "AndroidKeyStore"
    private const val KEY_ALIAS = "nextsam_vault_aes_key"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val NONCE_BYTES = 12
    private const val TAG_BITS = 128

    private fun getOrCreateKey(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (ks.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }

        val spec = KeyGenParameterSpec.Builder(
            KEY_ALIAS,
            KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        )
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setKeySize(256)
            .build()

        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
            .apply { init(spec) }
            .generateKey()
    }

    private fun encrypt(plain: String): String {
        val cipher = Cipher.getInstance(TRANSFORMATION)
        cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
        val sealed = cipher.iv + cipher.doFinal(plain.toByteArray(Charsets.UTF_8))
        return Base64.encodeToString(sealed, Base64.NO_WRAP)
    }

    private fun decrypt(encoded: String): String? {
        return try {
            val sealed = Base64.decode(encoded, Base64.NO_WRAP)
            if (sealed.size <= NONCE_BYTES) return null
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(
                Cipher.DECRYPT_MODE,
                getOrCreateKey(),
                GCMParameterSpec(TAG_BITS, sealed, 0, NONCE_BYTES)
            )
            String(cipher.doFinal(sealed, NONCE_BYTES, sealed.size - NONCE_BYTES), Charsets.UTF_8)
        } catch (_: Exception) {
            null
        }
    }

    private fun readRawMap(ctx: Context): JSONObject {
        val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val enc = prefs.getString(KEY_ACCOUNTS, null) ?: return JSONObject()
        val dec = decrypt(enc) ?: return JSONObject()
        return try {
            JSONObject(dec)
        } catch (_: Exception) {
            JSONObject()
        }
    }

    private fun writeRawMap(ctx: Context, map: JSONObject) {
        val prefs = ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        prefs.edit().putString(KEY_ACCOUNTS, encrypt(map.toString())).apply()
    }

    fun getActiveSteamId(ctx: Context): String? {
        return ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getString(KEY_ACTIVE, null)
    }

    fun setActiveSteamId(ctx: Context, steamId64: String?) {
        ctx.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_ACTIVE, steamId64)
            .apply()
    }

    @Synchronized
    fun saveSessionJson(ctx: Context, sessionJson: String) {
        val obj = JSONObject(sessionJson)
        val sid = obj.opt("steamId64")?.toString() ?: return
        if (sid == "0" || sid.isEmpty()) return
        obj.put("timestamp", System.currentTimeMillis() / 1000L)

        val map = readRawMap(ctx)
        map.put(sid, obj)
        writeRawMap(ctx, map)
        setActiveSteamId(ctx, sid)
    }

    @Synchronized
    fun getSession(ctx: Context, steamId64: String): JSONObject? {
        val map = readRawMap(ctx)
        return map.optJSONObject(steamId64)
    }

    @Synchronized
    fun getActiveSession(ctx: Context): JSONObject? {
        val active = getActiveSteamId(ctx)
        val map = readRawMap(ctx)
        if (!active.isNullOrEmpty()) {
            map.optJSONObject(active)?.let { return it }
        }
        val keys = map.keys()
        return if (keys.hasNext()) map.optJSONObject(keys.next()) else null
    }

    @Synchronized
    fun removeAccount(ctx: Context, steamId64: String) {
        val map = readRawMap(ctx)
        map.remove(steamId64)
        writeRawMap(ctx, map)
        if (getActiveSteamId(ctx) == steamId64) {
            val next = if (map.keys().hasNext()) map.keys().next() else null
            setActiveSteamId(ctx, next)
        }
    }

    private fun loadCachedAvatarDataUrl(ctx: Context, steamId64: String): String? {
        return try {
            val file = File(File(ctx.filesDir, "avatars"), "$steamId64.jpg")
            if (!file.exists() || file.length() == 0L) return null
            val b64 = Base64.encodeToString(file.readBytes(), Base64.NO_WRAP)
            "data:image/jpeg;base64,$b64"
        } catch (_: Exception) {
            null
        }
    }

    /** Returns a UI-safe list of saved accounts (never exposing raw refreshToken to WebView). */
    @Synchronized
    fun listAccountsForUi(ctx: Context): JSONArray {
        val map = readRawMap(ctx)
        val activeId = getActiveSteamId(ctx)
        val list = mutableListOf<JSONObject>()

        val keys = map.keys()
        while (keys.hasNext()) {
            val sid = keys.next()
            val item = map.optJSONObject(sid) ?: continue
            val accName = item.optString("accountName", sid)
            val persona = item.optString("personaName", "").ifBlank { accName }
            val initials = persona.trim().take(2).uppercase().ifEmpty { "?" }
            val avatarDataUrl = loadCachedAvatarDataUrl(ctx, sid)
            list.add(
                JSONObject().apply {
                    put("steamId64", sid)
                    put("accountName", accName)
                    put("personaName", persona)
                    put("displayName", persona)
                    put("initials", initials)
                    if (avatarDataUrl != null) {
                        put("avatarDataUrl", avatarDataUrl)
                    }
                    put("isActive", sid == activeId)
                    put("timestamp", item.optLong("timestamp", 0L))
                    put("hasRefreshToken", item.optString("refreshToken", "").isNotEmpty())
                }
            )
        }

        list.sortWith(
            compareByDescending<JSONObject> { it.optBoolean("isActive", false) }
                .thenByDescending { it.optLong("timestamp", 0L) }
        )

        return JSONArray().apply { list.forEach { put(it) } }
    }
}
