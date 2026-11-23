package org.cairn.wallet;

import static org.junit.Assert.assertEquals;
import org.junit.Test;

public final class WalletLogicTest {
    @Test public void balanceUsesExactGrainsAndDistinguishesMissingFromZero() {
        assertEquals("—",WalletPane.money(""));
        assertEquals("0.00",WalletPane.money("0"));
        assertEquals("−0.00000001",WalletPane.money("-1"));
        assertEquals("425,073.18649275",WalletPane.money("42507318649275"));
    }

    @Test public void credentialsAndPairingErrorsKeepTheirRecoveryActions() {
        assertEquals("That password didn’t unlock this wallet.",WalletActivity.message("wallet-authentication-failed"));
        assertEquals("Pair again with a fresh invitation from this node.",WalletActivity.message("phone-session-expired"));
        assertEquals("Choose the network that matches this address or node.",WalletActivity.message("phone-invitation-network"));
    }
}
