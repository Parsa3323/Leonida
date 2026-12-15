package com.leonida.app

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import java.io.File

/**
 * Hears how an update installed through Android's package installer went.
 * Android asks the person first, then shows its own Updating screen and
 * restarts Leonida as the new version.
 */
class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                val confirm = if (Build.VERSION.SDK_INT >= 33) {
                    intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
                } else {
                    @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_INTENT)
                }
                confirm?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
            }
            PackageInstaller.STATUS_SUCCESS, PackageInstaller.STATUS_FAILURE_ABORTED -> {}
            // The first install of a sideloaded app often fails after Play
            // Protect's "Install anyway", which only lets the next try
            // through. So try once more by itself. A failure after that
            // passes quietly: the pill offers it again.
            else -> {
                val path = intent.getStringExtra(PATH) ?: return
                if (!intent.getBooleanExtra(RETRY, false) && File(path).exists()) {
                    Thread { runCatching { install(context, path, retry = true) } }.start()
                }
            }
        }
    }

    companion object {
        private const val PATH = "path"
        private const val RETRY = "retry"

        /** Hands the APK at `path` to Android's package installer. */
        fun install(context: Context, path: String, retry: Boolean = false) {
            val installer = context.packageManager.packageInstaller
            val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
            params.setAppPackageName(context.packageName)
            if (Build.VERSION.SDK_INT >= 31) {
                params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
            }
            if (Build.VERSION.SDK_INT >= 33) {
                params.setPackageSource(PackageInstaller.PACKAGE_SOURCE_DOWNLOADED_FILE)
            }
            val file = File(path)
            val id = installer.createSession(params)
            installer.openSession(id).use { session ->
                file.inputStream().use { input ->
                    session.openWrite("leonida.apk", 0, file.length()).use { out ->
                        input.copyTo(out)
                        session.fsync(out)
                    }
                }
                val done = PendingIntent.getBroadcast(
                    context, id,
                    Intent(context, UpdateReceiver::class.java).putExtra(PATH, path).putExtra(RETRY, retry),
                    PendingIntent.FLAG_UPDATE_CURRENT or (if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0)
                )
                session.commit(done.intentSender)
            }
        }
    }
}
