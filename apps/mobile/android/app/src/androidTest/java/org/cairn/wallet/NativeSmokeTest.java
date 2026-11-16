package org.cairn.wallet;

import static org.junit.Assert.*;

import android.os.Handler;
import android.os.Looper;
import androidx.test.core.app.ActivityScenario;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public class NativeSmokeTest {
  @Test
  public void bundledNativeWebViewRunsRealEncryptionWorker() throws Exception {
    CountDownLatch completed = new CountDownLatch(1);
    AtomicBoolean passed = new AtomicBoolean();
    try (ActivityScenario<MainActivity> scenario = ActivityScenario.launch(MainActivity.class)) {
      scenario.onActivity(activity -> {
        Handler handler = new Handler(Looper.getMainLooper());
        Runnable poll =
            new Runnable() {
              int attempts = 0;

              public void run() {
                String script =
                    "(function(){if(!window.Capacitor||!document.querySelector('h1'))return"
                        + " false;if(!window.cairnNativeProof){window.cairnNativeProof={done:false,native:false};window.Capacitor.nativePromise('CairnWallet','secure',{unlocked:false}).then(function(){window.cairnNativeProof.native=true;});const"
                        + " worker=new"
                        + " Worker('./crypto-worker.js',{type:'module'});worker.onmessage=function(event){const"
                        + " value=event.data.result;window.cairnNativeProof.done=Boolean(value&&value.envelope&&value.envelope.ciphertext.length===64&&!value.seed);worker.terminate();};worker.postMessage({id:1,method:'create',params:{network:'regtest',password:Array.from(crypto.getRandomValues(new"
                        + " Uint8Array(24))).map(x=>x.toString(16).padStart(2,'0')).join('')}});}return"
                        + " window.Capacitor.isNativePlatform()&&window.cairnNativeProof.native&&window.cairnNativeProof.done;})()";
                activity
                    .getBridge()
                    .getWebView()
                    .evaluateJavascript(
                        script,
                        result -> {
                          if ("true".equals(result)) {
                            passed.set(true);
                            completed.countDown();
                          } else if (++attempts < 160) handler.postDelayed(this, 250);
                          else completed.countDown();
                        });
              }
            };
        handler.post(poll);
      });
      assertTrue("Native worker did not complete", completed.await(45, TimeUnit.SECONDS));
      assertTrue("Native bridge/WebCrypto worker failed", passed.get());
    }
  }
}
