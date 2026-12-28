package org.cairn.wallet;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;
import java.util.concurrent.atomic.AtomicBoolean;
import org.json.JSONObject;

/** One locked workspace per background session. Never retain an Activity or password. */
public final class WalletSyncJob extends JobService {
    private static final int JOB = 731;
    private static final String CHANNEL = "transactions";
    private static final String BACKGROUND = "background-sync";
    private static final String ALERTS = "transaction-notifications";
    private static final AtomicBoolean running = new AtomicBoolean();
    private static volatile boolean visible;
    private static volatile long generation;
    private static RustBridge retained;
    private static String retainedNetwork;
    private final Handler main = new Handler(Looper.getMainLooper());
    private volatile JobParameters current;

    private static SharedPreferences settings(Context context) {
        return context.getSharedPreferences(WalletActivity.class.getSimpleName(), Context.MODE_PRIVATE);
    }

    static boolean enabled(Context context) {
        return settings(context).getBoolean(BACKGROUND, true);
    }

    static void enable(Context context, boolean enabled) {
        settings(context).edit().putBoolean(BACKGROUND, enabled).apply();
    }

    static boolean alerts(Context context) {
        return settings(context).getBoolean(ALERTS, false)
            && (Build.VERSION.SDK_INT < 33 ||
                context.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)
            && context.getSystemService(NotificationManager.class).areNotificationsEnabled();
    }

    static void setAlerts(Context context, boolean enabled) {
        settings(context).edit().putBoolean(ALERTS, enabled).apply();
        if (!enabled) context.getSystemService(NotificationManager.class).cancel(JOB);
    }

    static void notifyTransaction(Context context) {
        if (!alerts(context)) return;
        var manager = context.getSystemService(NotificationManager.class);
        var channel = new NotificationChannel(CHANNEL, context.getString(R.string.transaction_notifications),
            NotificationManager.IMPORTANCE_DEFAULT);
        manager.createNotificationChannel(channel);
        var open = new Intent(context, WalletActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        var tap = PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE);
        var notification = new Notification.Builder(context, CHANNEL)
            .setSmallIcon(R.drawable.cairn_wallet_monochrome)
            .setContentTitle(context.getString(R.string.wallet_title))
            .setContentText(context.getString(R.string.transaction_notice))
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setAutoCancel(true).setContentIntent(tap).build();
        try { manager.notify(JOB, notification); }
        catch (SecurityException ignored) { /* Permission was revoked during delivery. */ }
    }

    static void resume(Context context) {
        visible = true;
        ++generation;
        context.getSystemService(JobScheduler.class).cancel(JOB);
    }

    static long suspend(Context context, JSONObject profile) {
        visible = false;
        long stamp = ++generation;
        String mode = profile.optString("mode");
        if (!enabled(context) || profile.isNull("endpoint")
                || !(mode.equals("trusted") || mode.equals("public"))) return -1;
        var job = new JobInfo.Builder(JOB, new ComponentName(context, WalletSyncJob.class))
            .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
            .setPeriodic(15 * 60_000L).build();
        context.getSystemService(JobScheduler.class).schedule(job);
        return stamp;
    }

    // Only called by worker threads. A cold background launch opens a locked
    // workspace which the next foreground launch can take over without rescanning.
    static synchronized RustBridge take(String network) {
        if (!network.equals(retainedNetwork)) return null;
        RustBridge bridge = retained;
        retained = null;
        retainedNetwork = null;
        return bridge;
    }

    static void retain(Context context, RustBridge bridge, String network, long stamp) {
        synchronized (WalletSyncJob.class) {
            if (visible || generation != stamp || bridge == null) return;
            if (retained != null && retained != bridge) retained.close();
            retained = bridge;
            retainedNetwork = network;
        }
        // Check once at handoff, before the OS starts periodic work.
        try {
            if (!visible && generation == stamp && enabled(context)) {
                var result = bridge.request(WalletActivity.command("background-sync",
                    "notify", alerts(context)), new byte[0]);
                if (!visible && generation == stamp && result.optBoolean("transactionNotice"))
                    notifyTransaction(context);
            }
        } catch (Exception ignored) {
            // The scheduled job can retry a transient failure.
        }
    }

    static synchronized boolean retained(RustBridge bridge) {
        return retained == bridge && bridge != null;
    }

    private boolean active(JobParameters params, long stamp) {
        return current == params && !visible && generation == stamp && enabled(this);
    }

    @Override public boolean onStartJob(JobParameters params) {
        if (visible || !enabled(this) || !running.compareAndSet(false, true)) return false;
        current = params;
        long stamp = generation;
        new Thread(() -> {
            try {
                String network = settings(this).getString("network", "testnet");
                if (!active(params, stamp)) return;
                RustBridge bridge;
                synchronized (WalletSyncJob.class) {
                    if (!active(params, stamp)) return;
                    if (retained == null || !network.equals(retainedNetwork)) {
                        if (retained != null) retained.close();
                        retained = new RustBridge(getNoBackupFilesDir().getAbsolutePath(), network);
                        retainedNetwork = network;
                    }
                    bridge = retained;
                }
                long deadline = SystemClock.elapsedRealtime() + 20_000;
                for (int round = 0; round < 8 && active(params, stamp); ++round) {
                    JSONObject result = bridge.request(WalletActivity.command("background-sync",
                        "notify", alerts(this)), new byte[0]);
                    if (result.optBoolean("transactionNotice") && active(params, stamp))
                        notifyTransaction(this);
                    if (!result.optBoolean("more") || SystemClock.elapsedRealtime() >= deadline) break;
                }
            } catch (Exception ignored) {
                // A later scheduled run or foreground refresh can retry an offline node.
            } finally {
                running.set(false);
                main.post(() -> {
                    if (current == params) {
                        current = null;
                        jobFinished(params, false);
                    }
                });
            }
        }, "cairn-wallet-sync").start();
        return true;
    }

    @Override public boolean onStopJob(JobParameters params) {
        if (params == current) current = null;
        return false;
    }
}
