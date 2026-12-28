package com.dorham.chat

import org.json.JSONObject

/**
 * Pure validator for Dorham Android release manifests (schema v1).
 */
internal object UpdateManifestPolicy {
    private val SEMVER = Regex("(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)")
    private val SHA256 = Regex("[a-f0-9]{64}")
    private const val MIN_APK_BYTES = 1024L
    private const val MAX_APK_BYTES = 157286400L
    private const val MAX_VERSION_CODE = 2100000000L

    data class ReleaseArtifact(
        val version: String,
        val appId: String,
        val versionCode: Long,
        val url: String,
        val sha256: String,
        val size: Long,
    )

    fun validateAndSelect(
        schema: Int,
        version: String,
        universal: ReleaseArtifact,
        arm64: ReleaseArtifact?,
        origin: String,
        packageName: String,
        primaryAbi: String?,
    ): ReleaseArtifact {
        require(schema == 1 && version.matches(SEMVER)) {
            "Unsupported update manifest"
        }
        require(
            universal.version == version &&
                universal.appId == packageName &&
                universal.url == "$origin/downloads/$version/Dorham-$version-Android.apk" &&
                universal.sha256.matches(SHA256) &&
                universal.size in MIN_APK_BYTES..MAX_APK_BYTES &&
                universal.versionCode in 1L..MAX_VERSION_CODE
        ) { "Invalid Android release entry" }

        if (
            primaryAbi == "arm64-v8a" &&
            arm64 != null &&
            arm64.version == version &&
            arm64.appId == packageName &&
            arm64.versionCode == universal.versionCode &&
            arm64.url == "$origin/downloads/$version/Dorham-$version-Android-arm64-v8a.apk" &&
            arm64.size in MIN_APK_BYTES..MAX_APK_BYTES &&
            arm64.sha256.matches(SHA256)
        ) {
            return arm64
        }
        return universal
    }

    fun parseAndSelect(
        rawJson: String,
        origin: String,
        packageName: String,
        primaryAbi: String?,
    ): ReleaseArtifact {
        val manifest = JSONObject(rawJson)
        val universal = manifest.getJSONObject("android").toArtifact()
        val arm64 = manifest.optJSONObject("androidArm64")?.let {
            ReleaseArtifact(
                version = it.optString("version"),
                appId = it.optString("appId"),
                versionCode = it.optLong("versionCode"),
                url = it.optString("url"),
                sha256 = it.optString("sha256"),
                size = it.optLong("size"),
            )
        }
        return validateAndSelect(
            schema = manifest.getInt("schema"),
            version = manifest.getString("version"),
            universal = universal,
            arm64 = arm64,
            origin = origin,
            packageName = packageName,
            primaryAbi = primaryAbi,
        )
    }

    private fun JSONObject.toArtifact() = ReleaseArtifact(
        version = getString("version"),
        appId = getString("appId"),
        versionCode = getLong("versionCode"),
        url = getString("url"),
        sha256 = getString("sha256"),
        size = getLong("size"),
    )
}
