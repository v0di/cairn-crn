package org.cairn.wallet;

import java.net.URI;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.Set;

final class EndpointPolicy {
  static final Set<String> METHODS =
      Collections.unmodifiableSet(
          new HashSet<>(
              Arrays.asList("status", "balance", "utxos", "history", "transaction", "submit-tx")));

  static String normalize(String input) throws Exception {
    if (input == null || input.length() > 2048)
      throw new IllegalArgumentException("Enter your HTTPS gateway URL");
    URI uri = new URI(input.trim());
    if (!"https".equals(uri.getScheme())
        || uri.getHost() == null
        || uri.getRawUserInfo() != null
        || uri.getRawQuery() != null
        || uri.getRawFragment() != null
        || !(uri.getPath().isEmpty() || "/".equals(uri.getPath()))
        || uri.getPort() == 0
        || uri.getPort() > 65535)
      throw new IllegalArgumentException(
          "Use an HTTPS gateway root URL without credentials, path or query");
    return new URI("https", null, uri.getHost(), uri.getPort(), null, null, null).toASCIIString();
  }

  static void publicText(String value) {
    if (value == null || !value.matches("(?:[0-9a-f]{64}|(?:crn|tcrn|rcrn)1[0-9a-f]{72})"))
      throw new IllegalArgumentException(
          "Only a public Cairn address or transaction ID is supported");
  }
}
