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

    @Test public void emptyWalletStorageLeavesSetupOptionalAndLockedWalletsStayProtected() {
        var home=WalletPane.Screen.HOME;
        var activity=WalletPane.Screen.ACTIVITY;
        var settings=WalletPane.Screen.SETTINGS;
        var locked=WalletPane.Screen.LOCKED;

        assertEquals(home,WalletActivity.walletDestination(home,false,true));
        assertEquals(activity,WalletActivity.walletDestination(activity,false,true));
        assertEquals(settings,WalletActivity.walletDestination(settings,false,true));
        assertEquals(settings,WalletActivity.walletDestination(settings,true,true));
        assertEquals(locked,WalletActivity.walletDestination(home,true,true));
        assertEquals(locked,WalletActivity.walletDestination(activity,true,true));
        assertEquals(home,WalletActivity.walletDestination(home,true,false));
    }

    @Test public void credentialsAndPairingErrorsKeepTheirRecoveryActions() {
        assertEquals("That password didn’t unlock this wallet.",WalletActivity.message("wallet-authentication-failed"));
        assertEquals("Pair again with a fresh invitation from this node.",WalletActivity.message("phone-session-expired"));
        assertEquals("Choose the network that matches this address or node.",WalletActivity.message("phone-invitation-network"));
    }
}
