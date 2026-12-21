package com.borodutch.plaintext

import android.Manifest
import android.app.Application
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.os.Build
import uniffi.plaintext_ffi.AgentApproval

class App : Application() {
    lateinit var model: Model
        private set

    override fun onCreate() {
        super.onCreate()
        L10n.update(this)
        model = Model(this)
        // Left over from a run that ended unlocked: this one starts locked, with nothing waiting yet.
        Approvals.clear(this)
        // Lock when the screen turns off. Screen-on too: Android 14 and later hold these back from a cached process
        // (see [Model.lockIfIdle]) and may deliver only the last, and the screen came on only after it was off.
        registerReceiver(object : BroadcastReceiver() {
            override fun onReceive(c: Context, i: Intent) = model.lock()
        }, IntentFilter(Intent.ACTION_SCREEN_OFF).apply { addAction(Intent.ACTION_SCREEN_ON) })
    }

    override fun onConfigurationChanged(newConfig: android.content.res.Configuration) {
        super.onConfigurationChanged(newConfig)
        L10n.update(this)
    }
}

val Context.model: Model get() = (applicationContext as App).model

/**
 * Your agents' sessions waiting in the Inbox (UI.md "Inbox"), one notification each, which opens the Inbox and which
 * launchers count on the icon. They go when answered, gone, or the app locks: Plaintext posts nothing else.
 */
object Approvals {
    private const val CHANNEL = "approvals"
    /** MainActivity's extra: open the Inbox. */
    const val OPEN_INBOX = "openInbox"

    private fun manager(c: Context) = c.getSystemService(NotificationManager::class.java)

    fun allowed(c: Context) = Build.VERSION.SDK_INT < 33 || c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED

    fun post(c: Context, a: AgentApproval) {
        if (!allowed(c)) return
        val m = manager(c)
        m.createNotificationChannel(NotificationChannel(CHANNEL, t("Ask me first"), NotificationManager.IMPORTANCE_HIGH))
        val open = Intent(c, MainActivity::class.java).putExtra(OPEN_INBOX, true).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val title = if (a.vaultName.isEmpty()) t("{name} asks to open a vault", "name" to a.agent) else t("{name} asks to open {vault}", "name" to a.agent, "vault" to vaultName(a.vaultName))
        // On a lock screen (a frozen app may miss the screen going off, so it isn't always taken away), no names.
        val redacted = Notification.Builder(c, CHANNEL).setSmallIcon(R.drawable.ic_chip).setContentTitle(t("Ask me first"))
            .setContentText(t("Allow or turn down this session in Plaintext's Inbox.")).build()
        val n = Notification.Builder(c, CHANNEL)
            .setSmallIcon(R.drawable.ic_chip)
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setPublicVersion(redacted)
            // A request the agent left unanswered expires on the server after an hour.
            .setTimeoutAfter(3_600_000)
            .setContentTitle(title)
            .setContentText(t("Allow or turn down this session in Plaintext's Inbox."))
            .setContentIntent(PendingIntent.getActivity(c, 0, open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
            .setAutoCancel(true)
            .setWhen(a.asked.toLong() * 1000)
            .setShowWhen(true)
            .build()
        m.notify(a.id, 0, n)
    }

    fun withdraw(c: Context, id: String) = manager(c).cancel(id, 0)

    fun clear(c: Context) = manager(c).cancelAll()
}
