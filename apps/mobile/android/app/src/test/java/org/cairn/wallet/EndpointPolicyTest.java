package org.cairn.wallet;

import static org.junit.Assert.*;

import org.junit.Test;

public class EndpointPolicyTest {
  @Test
  public void acceptsOnlyHttpsRoots() throws Exception {
    assertEquals(
        "https://node.example:39380", EndpointPolicy.normalize("https://node.example:39380/"));
    assertEquals("https://127.0.0.1:443", EndpointPolicy.normalize("https://127.0.0.1:443"));
    for (String value :
        new String[] {
          "http://node.example",
          "https://user:password@node.example",
          "https://node.example/api",
          "https://node.example?token=abc",
          "https://node.example/#key",
          "javascript:alert(1)",
          "file:///tmp/wallet",
          "https://node.example:0"
        }) {
      try {
        EndpointPolicy.normalize(value);
        fail("Accepted " + value);
      } catch (IllegalArgumentException expected) {
      }
    }
  }

  @Test
  public void adminMethodsAreNotAccessible() {
    assertTrue(EndpointPolicy.METHODS.contains("submit-tx"));
    assertFalse(EndpointPolicy.METHODS.contains("mine"));
    assertFalse(EndpointPolicy.METHODS.contains("shutdown"));
    assertFalse(EndpointPolicy.METHODS.contains("sign"));
  }

  @Test
  public void clipboardOnlyPermitsPublicData() {
    EndpointPolicy.publicText("ab".repeat(32));
    try {
      EndpointPolicy.publicText("wallet password");
      fail();
    } catch (IllegalArgumentException expected) {
    }
  }
}
