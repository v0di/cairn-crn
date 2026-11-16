package org.cairn.wallet;

import static org.junit.Assert.*;
import android.net.http.X509TrustManagerExtensions;
import androidx.test.ext.junit.runners.AndroidJUnit4;
import androidx.test.platform.app.InstrumentationRegistry;
import java.net.URL;
import java.security.KeyStore;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
import java.util.Arrays;
import javax.net.ssl.HttpsURLConnection;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;
import org.junit.Assume;
import org.junit.Test;
import org.junit.runner.RunWith;

@RunWith(AndroidJUnit4.class)
public class LocalGatewayTrustTest {
  @Test public void localCaIsTrustedOnlyForConfiguredHosts() throws Exception {
    Assume.assumeTrue("Requires explicit app-only local CA debug build", BuildConfig.LOCAL_GATEWAY_TRUST);
    String port=InstrumentationRegistry.getArguments().getString("gatewayPort","39491");
    String host=InstrumentationRegistry.getArguments().getString("gatewayHost","localhost");
    assertTrue(port.matches("[0-9]{4,5}"));
    assertTrue(Arrays.asList(BuildConfig.LOCAL_GATEWAY_HOSTS.split(",")).contains(host));
    String endpoint=EndpointPolicy.normalize("https://"+host+":"+port);
    HttpsURLConnection connection=(HttpsURLConnection)new URL(endpoint+"/api/session").openConnection();
    connection.setConnectTimeout(5000);connection.setReadTimeout(5000);connection.setInstanceFollowRedirects(false);
    try {
      assertEquals(200,connection.getResponseCode());
      connection.getInputStream().close();
      X509Certificate[] chain=Arrays.stream(connection.getServerCertificates()).map(certificate -> (X509Certificate)certificate).toArray(X509Certificate[]::new);
      TrustManagerFactory factory=TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
      factory.init((KeyStore)null);
      X509TrustManager manager=(X509TrustManager)Arrays.stream(factory.getTrustManagers()).filter(value -> value instanceof X509TrustManager).findFirst().get();
      X509TrustManagerExtensions extensions=new X509TrustManagerExtensions(manager);
      assertFalse(extensions.checkServerTrusted(chain,"ECDHE_ECDSA",host).isEmpty());
      // Platform hostname-scoped anchors must reject this same chain for an unrelated host.
      assertThrows(CertificateException.class,()->extensions.checkServerTrusted(chain,"ECDHE_ECDSA","untrusted.invalid"));
    } finally {connection.disconnect();}
  }
}
