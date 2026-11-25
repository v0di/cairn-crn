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

    @Test public void lockedAndEmptyWalletsAllowNavigationWithoutDisclosingWalletData() {
        var home=WalletPane.Screen.HOME;
        var activity=WalletPane.Screen.ACTIVITY;
        var settings=WalletPane.Screen.SETTINGS;
        var locked=WalletPane.Screen.LOCKED;

        assertEquals(home,WalletActivity.walletDestination(home,false,true));
        assertEquals(activity,WalletActivity.walletDestination(activity,false,true));
        assertEquals(settings,WalletActivity.walletDestination(settings,false,true));
        assertEquals(settings,WalletActivity.walletDestination(settings,true,true));
        assertEquals(home,WalletActivity.walletDestination(home,true,true));
        assertEquals(activity,WalletActivity.walletDestination(activity,true,true));
        assertEquals(WalletPane.Screen.NETWORK,WalletActivity.walletDestination(WalletPane.Screen.NETWORK,true,true));
        assertEquals(locked,WalletActivity.walletDestination(WalletPane.Screen.SEND,true,true));
        assertEquals(locked,WalletActivity.walletDestination(WalletPane.Screen.RECEIVE,true,true));
        assertEquals(home,WalletActivity.walletDestination(WalletPane.Screen.SEND,false,true));
        assertEquals(WalletPane.Screen.SEND,WalletActivity.walletDestination(WalletPane.Screen.SEND,true,false));
    }

    @Test public void transientDisconnectIsRecheckedAndAuthenticationFailuresStayVisible() {
        assertEquals("retrying",WalletActivity.reportedNodeState("connected","disconnected","phone-timeout",false));
        assertEquals("disconnected",WalletActivity.reportedNodeState("retrying","disconnected","phone-timeout",false));
        assertEquals("connected",WalletActivity.reportedNodeState("retrying","connected","",false));
        assertEquals("disconnected",WalletActivity.reportedNodeState("connected","disconnected","phone-authentication",false));
        assertEquals("disconnected",WalletActivity.reportedNodeState("connected","disconnected","phone-timeout",true));
    }

    @Test public void nodeErrorsDistinguishTheRouteFromTheWalletListener() {
        assertEquals("Your phone has no network route to this address. Check that it can reach the computer on your network.",
            WalletActivity.message("phone-route-unreachable"));
        assertEquals("The address refused the wallet connection. Start phone access on the node and scan a fresh QR.",
            WalletActivity.message("phone-port-refused"));
    }

    @Test public void credentialsAndPairingErrorsKeepTheirRecoveryActions() {
        assertEquals("That password didn’t unlock this wallet.",WalletActivity.message("wallet-authentication-failed"));
        assertEquals("Pair again with a fresh invitation from this node.",WalletActivity.message("phone-session-expired"));
        assertEquals("Choose the network that matches this address or node.",WalletActivity.message("phone-invitation-network"));
    }
}
