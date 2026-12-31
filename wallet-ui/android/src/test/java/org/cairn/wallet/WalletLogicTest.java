package org.cairn.wallet;

import static org.junit.Assert.assertEquals;
import org.junit.Test;

public final class WalletLogicTest {
    @Test public void progressRequiresConsistentHeightsAndCompletion(){
        assertEquals("10 blocks to verify · 38 to scan",WalletPane.progressLabel(90,80,52,false));
        assertEquals("1 block to scan",WalletPane.progressLabel(90,90,89,false));
        assertEquals("Checking wallet status",WalletPane.progressLabel(90,91,90,true));
        assertEquals("Checking wallet status",WalletPane.progressLabel(90,90,90,false));
        assertEquals("Wallet synced",WalletPane.progressLabel(90,90,90,true));
    }

    @Test public void syncDetailsReportEachCursorIndependently(){
        assertEquals("Wallet verified height · 17\nWallet scanned height · 8",WalletActivity.scanHeights(17,8));
        assertEquals("Wallet verified height · 17\nWallet scanned height · 17",WalletActivity.scanHeights(17,17));
    }

    @Test public void continuousSyncBacksOffAndStopsWithoutSchedulingAnotherScan(){
        assertEquals(350L,WalletSyncService.delay(WalletSyncJob.Result.MORE,0));
        assertEquals(15000L,WalletSyncService.delay(WalletSyncJob.Result.CURRENT,3));
        assertEquals(15000L,WalletSyncService.delay(WalletSyncJob.Result.OFFLINE,0));
        assertEquals(30000L,WalletSyncService.delay(WalletSyncJob.Result.OFFLINE,1));
        assertEquals(300000L,WalletSyncService.delay(WalletSyncJob.Result.OFFLINE,30));
        assertEquals(-1L,WalletSyncService.delay(WalletSyncJob.Result.STOP,0));
    }

    @Test public void pendingRowsUseClockTimeAndNeverShowGenesisAsTheirDate() {
        assertEquals("—",WalletPane.activityDate(0,0));
        assertEquals("Block 12",WalletPane.activityDate(0,12));
        assertEquals("—",WalletPane.activityDate(Long.MAX_VALUE,0));
        var expected=java.time.format.DateTimeFormatter.ofPattern("MMM d · HH:mm",java.util.Locale.getDefault())
            .withZone(java.time.ZoneId.systemDefault()).format(java.time.Instant.ofEpochSecond(1795342080L));
        assertEquals(expected,WalletPane.activityDate(1795342080L,0));
    }

    @Test public void walletCreationErrorsGiveStorageRecoverySteps() {
        assertEquals("There’s no space to save the wallet. Free up some storage and try again.",
                WalletActivity.message("wallet-storage-full"));
        assertEquals("Cairn couldn’t save the wallet. Try the default wallet folder in Settings.",
                WalletActivity.message("wallet-save-failed"));
        assertEquals("Cairn kept the existing file. Tap Continue to try saving again.",
                WalletActivity.message("wallet-save-conflict"));
    }

    @Test public void repeatedConnectionFailuresHaveBoundedBackoff(){
        assertEquals(7000,WalletActivity.retryDelayMillis(0));
        assertEquals(14000,WalletActivity.retryDelayMillis(1));
        assertEquals(28000,WalletActivity.retryDelayMillis(2));
        assertEquals(56000,WalletActivity.retryDelayMillis(3));
        assertEquals(56000,WalletActivity.retryDelayMillis(Integer.MAX_VALUE));
    }
    @Test public void nodeFiltersCombineNetworkTypeAndObservedStatus(){
        assertEquals(true,Controls.matchesNode("mainnet","wallet","reachable",1,1,2));
        assertEquals(false,Controls.matchesNode("regtest","wallet","reachable",1,1,2));
        assertEquals(false,Controls.matchesNode("mainnet","wallet","untested",1,1,2));
        assertEquals("1.5 KB",WalletPane.bytes(1500));
        assertEquals("0 B",WalletPane.bytes(0));
    }
    @Test public void nativeBackKeepsWorkflowContext(){
        var home=WalletPane.Screen.HOME;
        var wallets=WalletPane.Screen.WALLETS;
        var network=WalletPane.Screen.NETWORK;
        assertEquals(wallets,WalletActivity.backDestination(WalletPane.Screen.SETUP,wallets,home));
        assertEquals(network,WalletActivity.backDestination(WalletPane.Screen.LOCKED,home,network));
        assertEquals(network,WalletActivity.backDestination(WalletPane.Screen.CONNECT_NODE,home,home));
        assertEquals(WalletPane.Screen.SEND,WalletActivity.backDestination(WalletPane.Screen.SCANNER,home,home));
        assertEquals(WalletPane.Screen.REVIEW,WalletActivity.backDestination(WalletPane.Screen.AUTHORIZE,home,home));
        assertEquals(WalletPane.Screen.ACTIVITY,WalletActivity.backDestination(WalletPane.Screen.TRANSACTION,home,home));
    }
    @Test public void balanceUsesExactGrainsAndDistinguishesMissingFromZero() {
        assertEquals("—",WalletPane.money(""));
        assertEquals("0.00",WalletPane.money("0"));
        assertEquals("0.00000015",WalletPane.money("15"));
        assertEquals("12,480.99499985",WalletPane.money("1248099499985"));
        assertEquals("12,480.995",WalletPane.money("1248099500000"));
        assertEquals("−0.00000001",WalletPane.money("-1"));
        assertEquals("425,073.18649275",WalletPane.money("42507318649275"));
        assertEquals("37,000,000.00",WalletPane.money("3700000000000000"));
        assertEquals("−37,000,000.00",WalletPane.money("-3700000000000000"));
        assertEquals("—",WalletPane.money("9".repeat(1000)));
    }

    @Test public void syncLabelsDistinguishProgressAndUnknownEvidence(){
        assertEquals("Waiting for peers",WalletPane.syncLabel("waiting-peers"));
        assertEquals("Syncing",WalletPane.syncLabel("downloading"));
        assertEquals("Sync stalled",WalletPane.syncLabel("stalled"));
        assertEquals("Peers checked",WalletPane.syncLabel("caught-up"));
        assertEquals("Sync unavailable",WalletPane.syncLabel(""));
    }

    @Test public void networkHeaderDistinguishesSyncWarningsFromTransportFailures(){
        assertEquals(WalletPane.HeaderState.SYNCING,WalletPane.networkHeaderState("connected","downloading",true));
        assertEquals(WalletPane.HeaderState.WAITING,WalletPane.networkHeaderState("connected","waiting-peers",true));
        assertEquals(WalletPane.HeaderState.STALLED,WalletPane.networkHeaderState("connected","stalled",true));
        assertEquals(WalletPane.HeaderState.CHECKING_CHAIN,WalletPane.networkHeaderState("connected","checking",true));
        assertEquals(WalletPane.HeaderState.CHAIN_OFFLINE,WalletPane.networkHeaderState("connected","offline",true));
        assertEquals(WalletPane.HeaderState.CONNECTED,WalletPane.networkHeaderState("connected","caught-up",true));
        assertEquals(WalletPane.HeaderState.CONNECTED,WalletPane.networkHeaderState("connected","",true));
        assertEquals(WalletPane.HeaderState.OFFLINE,WalletPane.networkHeaderState("disconnected","downloading",true));
        assertEquals(WalletPane.HeaderState.RETRYING,WalletPane.networkHeaderState("retrying","caught-up",true));
        assertEquals(WalletPane.HeaderState.CHECKING,WalletPane.networkHeaderState("","",true));
        assertEquals(WalletPane.HeaderState.NO_NODE,WalletPane.networkHeaderState("","",false));
    }

    @Test public void networkHeaderDotTracksConnectionAcrossSyncPhases(){
        for(boolean dark:new boolean[]{false,true}){
            Ink.Palette palette=Ink.palette(dark);
            for(String phase:new String[]{"downloading","waiting-peers","stalled","checking","caught-up","offline",""}){
                assertEquals(phase,palette.green(),WalletPane.networkHeaderState("connected",phase,true).dotColor(palette));
            }
            assertEquals(palette.green(),WalletPane.networkHeaderState("behind","",true).dotColor(palette));
            assertEquals(palette.red(),WalletPane.networkHeaderState("disconnected","downloading",true).dotColor(palette));
            assertEquals(palette.amber(),WalletPane.networkHeaderState("retrying","caught-up",true).dotColor(palette));
            assertEquals(palette.quiet(),WalletPane.networkHeaderState("","",false).dotColor(palette));
        }
    }

    @Test public void walletScanHeaderSeparatesCatchUpFromNodeSyncAndConnectionLoss(){
        assertEquals(WalletPane.HeaderState.WALLET_SYNCING,WalletPane.walletHeaderState("connected","caught-up",true,true,""));
        assertEquals(WalletPane.HeaderState.WALLET_WAITING,WalletPane.walletHeaderState("connected","caught-up",true,true,"wallet-filter-quorum-unavailable"));
        assertEquals(WalletPane.HeaderState.WALLET_PAUSED,WalletPane.walletHeaderState("connected","",true,true,"wallet-filter-scan-unavailable"));
        assertEquals(WalletPane.HeaderState.UNLOCK_TO_RESUME,WalletPane.walletHeaderState("connected","",true,true,"wallet-checkpoint-locked"));
        assertEquals(WalletPane.HeaderState.BEHIND,WalletPane.walletHeaderState("connected","",true,true,"wallet-node-behind"));
        assertEquals(WalletPane.HeaderState.SYNCING,WalletPane.walletHeaderState("connected","downloading",true,false,""));
        assertEquals(WalletPane.HeaderState.OFFLINE,WalletPane.walletHeaderState("disconnected","",true,true,""));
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
        assertEquals("The address refused the wallet connection. Check that the node is running and the wallet port is open.",
            WalletActivity.message("phone-port-refused"));
    }

    @Test public void endpointIconOnlySlashesEstablishedFailures() {
        for (String state : new String[]{"connected","reachable","retrying","untested"})
            assertEquals(Ink.Glyph.LIGHTNING,SavedNodeCard.statusIcon(state));
        for (String state : new String[]{"disconnected","unreachable"})
            assertEquals(Ink.Glyph.LIGHTNING_OFF,SavedNodeCard.statusIcon(state));
    }

    @Test public void credentialsAndPairingErrorsKeepTheirRecoveryActions() {
        assertEquals("That password didn’t unlock this wallet.",WalletActivity.message("wallet-authentication-failed"));
        assertEquals("Add the node again by entering its address.",WalletActivity.message("phone-connection-upgrade"));
        assertEquals("Choose the network that matches this address or node.",WalletActivity.message("phone-network"));
        assertEquals("Create or unlock your connection identity first.",WalletActivity.message("connection-identity-locked"));
        assertEquals("The largest 128 spendable inputs cannot cover this amount and fee.",WalletActivity.message("input-limit-or-insufficient-funds"));
    }
    @org.junit.Test public void onlyCrossNetworkSwitchesWithoutWalletsRequireSetup(){
        org.junit.Assert.assertTrue(WalletActivity.requiresNetworkWallet("testnet","regtest",false));
        org.junit.Assert.assertFalse(WalletActivity.requiresNetworkWallet("testnet","regtest",true));
        org.junit.Assert.assertFalse(WalletActivity.requiresNetworkWallet("testnet","testnet",false));
    }
}
