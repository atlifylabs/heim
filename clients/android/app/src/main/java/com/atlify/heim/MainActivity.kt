package com.atlify.heim

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.net.Uri
import android.os.Bundle
import android.provider.Settings
import android.view.WindowInsetsController
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.atlify.core.AtlifyAppearance
import com.atlify.core.AtlifyAppearancePrefs
import com.atlify.eink.ui.*
import com.atlify.heim.ffi.manageHome
import com.atlify.scanner.QrScanner
import com.google.zxing.*
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.mudita.mmd.components.text.TextMMD
import java.io.File
import kotlinx.coroutines.*
import org.json.JSONObject

private fun Context.operation(action: String, input: String = "") =
    manageHome(File(filesDir, "manager").absolutePath, action, input)

class HomeAccess : HomeAccessActivity() {
    override fun phone(action: String, input: String) = operation(action, input)
    override fun dark(systemDark: Boolean) = AtlifyAppearancePrefs.load(this).resolveDark(systemDark)
}

class MainActivity : ComponentActivity() {
    private var themeOverride by mutableStateOf<AtlifyAppearance?>(null)
    private var foreground by mutableIntStateOf(0)

    override fun onResume() {
        super.onResume()
        foreground++
    }
    private fun readTheme(source: Intent) {
        themeOverride = when {
            source.hasExtra("theme") -> AtlifyAppearance.fromKey(source.getStringExtra("theme"))
            source.hasExtra("dark") -> if (source.getBooleanExtra("dark", false)) AtlifyAppearance.DARK else AtlifyAppearance.LIGHT
            else -> null
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        readTheme(intent)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.setHideOverlayWindows(true)
        window.decorView.filterTouchesWhenObscured = true
        readTheme(intent)
        setContent {
            var saved by remember { mutableStateOf(AtlifyAppearancePrefs.load(this)) }
            val mode = themeOverride ?: saved
            val dark = mode.resolveDark(isSystemInDarkTheme())
            SideEffect {
                val color = if (dark) android.graphics.Color.BLACK else android.graphics.Color.WHITE
                window.statusBarColor = color
                window.navigationBarColor = color
                val mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                    WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
                window.insetsController?.setSystemBarsAppearance(if (dark) 0 else mask, mask)
            }
            AtlifyEinkTheme(darkOverride = dark) {
                Manager(mode, foreground) {
                    saved = mode.next()
                    AtlifyAppearancePrefs.save(this, saved)
                    themeOverride = null
                }
            }
        }
    }
}

private enum class Screen(val heading: String) {
    HOME("Heim"), SETUP("Set up home"), ADD("Add computer"), CAMERA("Scan code"),
    REVIEW("Check access"), DEVICES("Connected devices"), REMOVE("Remove access?"), APPS("Phone apps")
}

private data class Device(val id: String, val name: String, val apps: String)
private data class Dashboard(val node: String, val usage: String, val kit: Boolean, val devices: List<Device>)

private fun dashboard(raw: String): Dashboard {
    val info = JSONObject(raw)
    val groups = info.getJSONArray("devices")
    val devices = buildList {
        for (i in 0 until groups.length()) {
            val row = groups.getJSONArray(i)
            val id = row.getString(0)
            if (id == info.getString("here")) continue
            val name = row.getString(1).substringBefore('\n')
            val apps = row.getString(1).substringAfter('\n', "").split(",").joinToString(", ") {
                when (val permission = it.trim()) {
                    "lytt" -> "Lytt progress"
                    "lytt-media" -> "Lytt audio"
                    else -> permission.replaceFirstChar(Char::uppercase)
                }
            }
            add(Device(id, name, apps))
        }
    }
    return Dashboard(info.getString("home"),
        capacity(info.getLong("used")) + " of " + capacity(info.getLong("quota")),
        info.getBoolean("recovery"), devices)
}

// Decode only the image explicitly picked by the owner. No path or code is saved.
private fun Context.decode(uri: Uri): String {
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    contentResolver.openInputStream(uri)!!.use { BitmapFactory.decodeStream(it, null, options) }
    require(options.outWidth in 1..8192 && options.outHeight in 1..8192)
    options.inJustDecodeBounds = false
    while (maxOf(options.outWidth, options.outHeight) / options.inSampleSize.coerceAtLeast(1) > 1800) {
        options.inSampleSize = 2 * options.inSampleSize.coerceAtLeast(1)
    }
    val map = contentResolver.openInputStream(uri)!!.use { requireNotNull(BitmapFactory.decodeStream(it, null, options)) }
    try {
        val (w, h) = map.width to map.height
        val pixels = IntArray(w * h)
        map.getPixels(pixels, 0, w, 0, 0, w, h)
        val source = RGBLuminanceSource(w, h, pixels)
        return QRCodeReader().decode(BinaryBitmap(HybridBinarizer(source))).text
    } finally {
        map.recycle()
    }
}

@Composable
private fun Copy(text: String, strong: Boolean = false) {
    TextMMD(text, modifier = Modifier.padding(horizontal = 16.dp, vertical = 12.dp),
        color = LocalEinkPalette.current.ink,
        style = if (strong) MaterialTheme.typography.titleMedium else MaterialTheme.typography.bodyMedium)
}

@Composable
private fun Manager(mode: AtlifyAppearance, foreground: Int, cycle: () -> Unit) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var screen by remember { mutableStateOf(Screen.HOME) }
    var ready by remember { mutableStateOf(false) }
    var status by remember { mutableStateOf<Dashboard?>(null) }
    var selected by remember { mutableStateOf<Device?>(null) }
    var notice by remember { mutableStateOf("") }
    var busy by remember { mutableStateOf(false) }
    var pending by remember { mutableStateOf("") }
    var review by remember { mutableStateOf("") }
    fun go(page: Screen) {
        if (page != Screen.REVIEW) pending = ""
        notice = ""
        screen = page
    }
    fun task(failure: String, body: suspend () -> Unit) {
        if (busy) return
        busy = true
        notice = ""
        scope.launch {
            try { body() }
            catch (e: CancellationException) { throw e }
            catch (_: Exception) { notice = failure }
            finally { busy = false }
        }
    }
    suspend fun refresh() {
        ready = withContext(Dispatchers.IO) { context.operation("ready") == "true" }
        status = null
        if (ready) status = withContext(Dispatchers.IO) { dashboard(context.operation("status")) }
    }
    fun reload() = task("Home is offline. Connect to home Wi-Fi and try again.") { refresh() }
    // A client may have received approval while this activity was in the background.
    LaunchedEffect(foreground) {
        if (screen == Screen.HOME || screen == Screen.DEVICES) reload()
    }
    val access = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {}
    fun kit() = access.launch(Intent(context, HomeAccess::class.java).setAction(if (ready) "backup" else "recover"))
    val wifi = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) {
        notice = "When your home joins Wi-Fi, scan its setup code."
    }
    fun scan(read: () -> String) {
        go(if (ready) Screen.ADD else Screen.SETUP)
        task("This code is invalid, expired or for a different home. Try a fresh code.") {
            val code = withContext(Dispatchers.IO) { read() }
            if (!ready && code.startsWith("DPP:") && code.length <= 2048) {
                val intent = Intent(Settings.ACTION_PROCESS_WIFI_EASY_CONNECT_URI, Uri.parse(code))
                runCatching { wifi.launch(intent) }.onFailure { notice = "Wi-Fi Easy Connect is unavailable on this phone." }
            } else {
                require(code.startsWith(if (ready) "aj1:" else "ah1:"))
                review = withContext(Dispatchers.IO) { context.operation("review", code) }
                pending = code
                go(Screen.REVIEW)
            }
        }
    }
    val image = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) scan { context.decode(uri) }
    }
    val camera = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { allowed ->
        if (allowed) go(Screen.CAMERA) else notice = "Camera permission is off. You can open a QR image instead."
    }
    fun back() = go(if (screen == Screen.REMOVE) Screen.DEVICES else Screen.HOME)
    BackHandler(enabled = screen != Screen.HOME || busy) { if (!busy) back() }
    EinkScreen(title = screen.heading, onBack = if (screen == Screen.HOME || busy) null else ::back) {
        if (busy) {
            Copy("Checking Heim…")
        } else if (screen == Screen.CAMERA) {
            QrScanner("Starting camera…", onRead = {
                scan { it }
                true
            }, onUnavailable = {
                go(if (ready) Screen.ADD else Screen.SETUP)
                notice = "Camera unavailable. Open a QR image instead."
            }, modifier = Modifier.fillMaxSize())
        } else key(screen) {
            Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState())) {
                if (notice.isNotEmpty()) Copy(notice, true)
                val data = status
                when (screen) {
                    Screen.HOME -> {
                        if (!ready) {
                            Copy("Heim stays awake so your other devices don’t have to.", true)
                            Copy("Your apps can sync directly. Heim holds encrypted changes at home so devices can catch up later.")
                            NavRow("Set up home", "Scan a code on your home or PC", { go(Screen.SETUP) })
                            NavRow("Restore access", "Use a recovery kit", ::kit)
                        } else {
                            if (data != null) {
                                Copy("Home online  ·  " + data.node, true)
                                Copy(data.usage + " used")
                            }
                            NavRow("Connected devices", data?.let { if (it.devices.size == 1) "1 approval · View or remove" else "${it.devices.size} approvals · View or remove" } ?: "Retry connection",
                                { if (data == null) reload() else go(Screen.DEVICES) })
                            NavRow("Add computer", "Scan a request from Windows", { go(Screen.ADD) })
                            NavRow("Phone apps", "Connect Lytt and Skriv", { go(Screen.APPS) })
                            NavRow("Recovery kit", if (data?.kit == true) "Active · Replace kit" else "Save a file and code", ::kit)
                            NavRow("Refresh", onClick = ::reload)
                        }
                        NavRow("Appearance", mode.label, cycle, showDivider = false)
                    }
                    Screen.SETUP, Screen.ADD -> {
                        Copy(if (ready) "Open Heim on your computer. Choose Connect apps and select what to share. Compare the codes before approving."
                            else "Join your home Wi-Fi. Scan the code on Atlify Home. For a Pi, open Heim on Windows and choose Show setup code.")
                        NavRow("Scan code", onClick = {
                            if (context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) go(Screen.CAMERA)
                            else camera.launch(Manifest.permission.CAMERA)
                        })
                        NavRow("Open QR image", "From a trusted source only", {
                            runCatching { image.launch(arrayOf("image/*")) }.onFailure { notice = "No document picker available." }
                        })
                    }
                    Screen.REVIEW -> {
                        Copy(review, true)
                        Copy("Continue only if the code matches the one on your own device.")
                        NavRow(if (ready) "Approve access" else "Make this phone owner", onClick = {
                            task("Could not confirm. Check home Wi-Fi and scan a fresh code.") {
                                withContext(Dispatchers.IO) { context.operation("approve", pending) }
                                go(Screen.HOME)
                                refresh()
                            }
                        })
                        NavRow("Cancel", onClick = ::back)
                    }
                    Screen.DEVICES -> {
                        Copy("Each approval can be removed separately. Lytt progress saves your place. Lytt audio lets you stream and back up files.")
                        if (data?.devices.isNullOrEmpty()) Copy("No other devices yet.")
                        data?.devices?.forEach { device ->
                            NavRow(device.name + " · " + device.id.take(8), device.apps, {
                                selected = device
                                go(Screen.REMOVE)
                            })
                        }
                        NavRow("Refresh", onClick = ::reload)
                    }
                    Screen.REMOVE -> selected?.let { device ->
                        Copy(device.name + " · " + device.id.take(8) + "\n" + device.apps, true)
                        Copy("These apps will lose access to your home. Copies already on the device will stay there.")
                        NavRow("Remove access", onClick = {
                            task("Could not refresh access. Check the connection and retry.") {
                                withContext(Dispatchers.IO) { context.operation("revoke", device.id) }
                                go(Screen.HOME)
                                refresh()
                            }
                        })
                        NavRow("Cancel", onClick = ::back)
                    }
                    Screen.APPS -> {
                        Copy("Open Settings → Heim in the app. Choose what to connect, approve it here, then enable sync in the app.")
                        Copy("Lytt progress saves your place in podcasts and audiobooks. Lytt audio lets you stream, download and back up tracks. Choose either or both.")
                        Copy("Skriv saves drafts. Direct links still work when home is offline.")
                    }
                    Screen.CAMERA -> Unit
                }
            }
        }
    }
}
