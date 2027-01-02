package com.atlify.heim

internal fun capacity(bytes: Long): String {
    if (bytes < 1024) return "$bytes B"
    val (scale, label) = when {
        bytes >= (1L shl 30) -> (1L shl 30) to "GiB"
        bytes >= (1L shl 20) -> (1L shl 20) to "MiB"
        else -> 1024L to "KiB"
    }
    return "${bytes / scale}.${(bytes % scale) * 10 / scale} $label"
}
