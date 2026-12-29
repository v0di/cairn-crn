package org.cairn.wallet;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.Intent;
import android.content.pm.ServiceInfo;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** Explicit, visible session. Only the locked workspace can scan in the background. */
public final class WalletSyncService extends Service {
    private static final String CHANNEL = "wallet-sync";
    private static final int ID = 732;
    private static volatile WalletSyncService session;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private volatile long generation = -1;
    private int failures;
    private boolean offline;
    private final Runnable next = this::scan;

    static boolean running() { return session != null; }

    static boolean wake(long stamp) {
        var service = session;
        if (service == null) return false;
        service.main.post(() -> service.begin(stamp));
        return true;
    }

    @Override public IBinder onBind(Intent intent) { return null; }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent == null || !"start".equals(intent.getAction()) || !WalletSyncJob.enabled(this)) {
            stopSelf();
            return START_NOT_STICKY;
        }
        getSystemService(NotificationManager.class).createNotificationChannel(
            new NotificationChannel(CHANNEL, getString(R.string.sync_channel), NotificationManager.IMPORTANCE_LOW));
        try {
            startForeground(ID, notification(), ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC);
        } catch (IllegalStateException | SecurityException unavailable) {
            stopSelf();
            return START_NOT_STICKY;
        }
        session = this;
        begin(WalletSyncJob.pausedGeneration());
        return START_NOT_STICKY;
    }

    private Notification notification() {
        var open = new Intent(this, WalletActivity.class)
            .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        var stop = new Intent(this, WalletSyncService.class).setAction("stop");
        return new Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.cairn_wallet_monochrome)
            .setContentTitle(getString(R.string.wallet_title))
            .setContentText(getString(offline ? R.string.sync_paused : R.string.sync_active))
            .setVisibility(Notification.VISIBILITY_PRIVATE)
            .setOngoing(true).setOnlyAlertOnce(true)
            .setContentIntent(PendingIntent.getActivity(this, ID, open, PendingIntent.FLAG_IMMUTABLE))
            .addAction(new Notification.Action.Builder((android.graphics.drawable.Icon)null, getString(R.string.sync_stop),
                PendingIntent.getService(this, ID, stop, PendingIntent.FLAG_IMMUTABLE)).build())
            .build();
    }

    private void begin(long stamp) {
        if (session != this || stamp != WalletSyncJob.pausedGeneration()) return;
        main.removeCallbacks(next);
        generation = stamp;
        failures = 0;
        if (stamp >= 0) scan();
    }

    private boolean active(long stamp) {
        return session == this && stamp >= 0 && stamp == generation
            && stamp == WalletSyncJob.pausedGeneration();
    }

    private void scan() {
        long stamp = generation;
        if (!active(stamp)) return;
        worker.execute(() -> {
            var result = WalletSyncJob.scan(this, stamp, () -> active(stamp));
            main.post(() -> complete(stamp, result));
        });
    }

    static long delay(WalletSyncJob.Result result, int failures) {
        return switch (result) {
            case MORE -> 350;
            case CURRENT -> 15_000;
            case OFFLINE -> Math.min(300_000, 15_000L << Math.min(failures, 5));
            case STOP -> -1;
        };
    }

    private void complete(long stamp, WalletSyncJob.Result result) {
        if (!active(stamp)) return;
        if (result == WalletSyncJob.Result.STOP) {
            stopSelf();
            return;
        }
        boolean disconnected = result == WalletSyncJob.Result.OFFLINE;
        if (offline != disconnected) {
            offline = disconnected;
            try { getSystemService(NotificationManager.class).notify(ID, notification()); }
            catch (SecurityException ignored) { /* Notification permission changed. */ }
        }
        main.postDelayed(next, delay(result, failures));
        failures = disconnected ? Math.min(5, failures + 1) : 0;
    }

    @Override public void onTimeout(int startId, int type) {
        stopSelf();
    }

    @Override public void onDestroy() {
        if (session == this) session = null;
        main.removeCallbacksAndMessages(null);
        worker.shutdownNow();
        stopForeground(STOP_FOREGROUND_REMOVE);
        super.onDestroy();
    }
}
