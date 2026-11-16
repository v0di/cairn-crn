package org.cairn.wallet;

import static org.junit.Assert.*;

import org.junit.Test;

public class BoundaryPolicyTest {
  @Test
  public void oversizedEndpointIsRejectedBeforeParsing() throws Exception {
    try {
      EndpointPolicy.normalize("https://" + "a".repeat(2048));
      fail("Oversized endpoint accepted");
    } catch (IllegalArgumentException expected) {
      assertEquals("Enter your HTTPS gateway URL", expected.getMessage());
    }
  }

  @Test
  public void rendererCannotExpandTheRpcAllowlist() {
    try {
      EndpointPolicy.METHODS.add("shutdown");
      fail("Allowlist was mutable");
    } catch (UnsupportedOperationException expected) {
      assertFalse(EndpointPolicy.METHODS.contains("shutdown"));
    }
  }
}
