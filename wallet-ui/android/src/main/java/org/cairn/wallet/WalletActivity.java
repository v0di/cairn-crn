package org.cairn.wallet;

import static org.cairn.wallet.WalletPane.Screen.*;
import android.Manifest;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.net.InetAddresses;
import android.net.Uri;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.View;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.LinearLayout;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.appcompat.app.AppCompatActivity;
import androidx.appcompat.app.AppCompatDelegate;
import androidx.camera.view.PreviewView;
import java.io.IOException;
import java.io.InputStream;
import java.net.Inet6Address;
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import java.util.function.IntConsumer;
import org.json.JSONException;
import org.json.JSONObject;

public final class WalletActivity extends AppCompatActivity implements WalletPane.Input {
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private String walletRevision;
    private final Handler cycle=new Handler(Looper.getMainLooper());
    private final Controls controls=new Controls(this);
    private RustBridge core;
    private WalletPane pane;
    private Ink ink;
    private WalletDialog dialog;
    private WalletDialog syncDialog;
    private QrReader camera;
    private long version;
    private boolean foreground, refreshed, showingSnapshot, requestingRefresh, nativeUnlocked;
    private ActivityResultLauncher<String[]> chooseWallet, imageFile;
    private ActivityResultLauncher<String> saveWallet, cameraAccess, localNetworkAccess;
    private ActivityResultLauncher<String> notificationAccess;
    private byte[] pendingBackup;
    private String feedback="";
    private String lastProblem="";
    private WalletPane.NoticeTone feedbackTone=WalletPane.NoticeTone.SUCCESS;
    private final Runnable clearFeedbackJob=this::clearFeedback;
    private boolean testingNode;
    private String renderedNetwork="";
    private WalletPane.Screen renderedPage;
    private long refreshedAt;
    private long fileContext=-1;
    private ImagePick imagePick;
    private String recipientAfterUnlock="";
    private Runnable localNetworkRetry,localNetworkResume;

    private long localNetworkScope;

    private record ImagePick(long scope,boolean needsUnlock) {}

    JSONObject profile=new JSONObject(),node=new JSONObject(),view=new JSONObject(),review=new JSONObject();
    JSONObject outcome=new JSONObject(),selected=new JSONObject();
    WalletPane.Screen screen=HOME;
    private WalletPane.Screen unlockBackground=HOME;
    private WalletPane.Screen setupReturn=HOME;
    private String setupNetwork="";
    private String setupNode="";
    String network="testnet",problem="",setupMode="",walletName="",imported="",nodeName="",nodeAddress="",nodeFingerprint="";
    String nodeMode="public";
    String scannedNodeNetwork="";
    boolean nodeTrustReview;
    String recipient="",amount="",scanned="",query="";
    final java.util.ArrayList<String[]> additional=new java.util.ArrayList<>();
    String feePriority="standard",feeRate="";
    private JSONObject feePreview=new JSONObject();
    private String feePreviewKey="";
    private boolean feePreviewBusy;
    private android.widget.TextView feeCaption,maximumCaption;
    private LinearLayout feeButton;
    private static final List<String> FEE_OPTIONS=List.of("economy","standard","priority","custom");
    private final ArrayList<LinearLayout> feeButtons=new ArrayList<>();
    private WalletDialog feePicker;
    private final Runnable feePreviewJob=this::fetchFees;
    boolean sendMaximum;
    boolean busy,hidden,loadingProfile,storageFailed;
    int historyMode;
    private WalletPane.ActivityPosition activityScroll=new WalletPane.ActivityPosition(0,0);
    private JSONObject parsedHistory;
    private List<WalletPane.Entry> parsedActivity=List.of();
    private boolean pagedHistory,loadingOlder,olderFailed;
    private long nextStatus;
    private long retryStatusAfter;
    private int consecutiveStatusFailures;
    private final Runnable activitySearchJob=this::applyActivitySearch;
    private String appliedQuery="";


    @Override protected void onCreate(Bundle state){
        String appearance=theme();
        getDelegate().setLocalNightMode(themeMode(appearance));
        super.onCreate(state);
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
        network=getPreferences(MODE_PRIVATE).getString("network","testnet");
        hidden=getPreferences(MODE_PRIVATE).getBoolean("balances-hidden",false);
        chooseWallet=registerForActivityResult(new ActivityResultContracts.OpenDocument(),this::importWallet);
        saveWallet=registerForActivityResult(new ActivityResultContracts.CreateDocument("application/octet-stream"),this::writeBackup);
        imageFile=registerForActivityResult(new ActivityResultContracts.OpenDocument(),this::readImage);
        notificationAccess=registerForActivityResult(new ActivityResultContracts.RequestPermission(),granted->{
            WalletSyncJob.setAlerts(this,granted);
            if(!granted)showFeedback("Allow notifications in Android settings to receive transaction alerts.",WalletPane.NoticeTone.ERROR);
            render();
        });
        cameraAccess=registerForActivityResult(new ActivityResultContracts.RequestPermission(),granted->{
            if(screen==SCANNER||screen==SCAN_NODE){
                if(!granted)problem=screen==SCAN_NODE?"Allow camera access in Settings or enter the node address manually.":"Allow camera access in Settings, open a QR image, or paste the address.";
                render();
            }
        });
        localNetworkAccess=registerForActivityResult(new ActivityResultContracts.RequestPermission(),granted->{
            Runnable retry=localNetworkRetry;
            localNetworkRetry=null;
            if(stale(localNetworkScope))return;
            if(granted){
                if(retry!=null){if(foreground)retry.run();else localNetworkResume=retry;}
            }
            else if(screen==NETWORK)showFeedback(message("android-local-permission"),WalletPane.NoticeTone.ERROR);
            else{problem=message("android-local-permission");render();}
        });
        getOnBackPressedDispatcher().addCallback(this,new OnBackPressedCallback(true){
            @Override public void handleOnBackPressed(){if(screen==HOME)finish();else back();}
        });
        openNetwork(network);
    }

    @Override public void onConfigurationChanged(Configuration configuration) {
        super.onConfigurationChanged(configuration);
        if(pane!=null)render();
    }

    @Override protected void onResume(){
        super.onResume();foreground=true;
        WalletSyncJob.resume(this);
        if(screen==SETTINGS&&pane!=null)render();
        worker.execute(()->{
            var retained=WalletSyncJob.take(network);
            if(retained!=null&&retained!=core)retained.close();
        });
        Runnable resume=localNetworkResume;
        localNetworkResume=null;
        if(resume!=null&&!stale(localNetworkScope))resume.run();
        requestStatus(false);
        cycle.removeCallbacks(refreshTimer);cycle.postDelayed(refreshTimer,7000);
        cycle.removeCallbacks(walletScanTimer);cycle.postDelayed(walletScanTimer,350);
    }

    private final Runnable refreshTimer=new Runnable(){
        @Override public void run(){
            if(!foreground)return;
            if(screen==RESULT)refreshPayment();else requestStatus(false);
            boolean active=screen==RESULT||screen==HOME||screen==NETWORK||screen==ACTIVITY;
            cycle.postDelayed(this,active?7000:20000);
        }
    };
    private final Runnable walletFollow=()->requestStatus(false);

    @Override protected void onStop(){
        super.onStop();foreground=false;cycle.removeCallbacks(refreshTimer);cycle.removeCallbacks(walletScanTimer);
        cycle.removeCallbacks(walletFollow);
        cycle.removeCallbacks(activitySearchJob);cycle.removeCallbacks(feePreviewJob);
        clearFeedback();closeDialog();stopCamera();
        if(screen==LOCKED){screen=unlockBackground;render();}
        if(profile.optBoolean("hasWallet")&&(nativeUnlocked || !isLocked()))lock();
        long stamp=WalletSyncJob.suspend(this,profile);
        String target=network;
        if(stamp>=0)worker.execute(()->WalletSyncJob.retain(getApplicationContext(),core,target,stamp));
    }

    @Override protected void onDestroy(){
        closeDialog();stopCamera();cycle.removeCallbacksAndMessages(null);
        if(pendingBackup!=null)Arrays.fill(pendingBackup,(byte)0);
        super.onDestroy();
        worker.execute(()->{if(core!=null&&!WalletSyncJob.retained(core))core.close();});worker.shutdown();
    }

    static JSONObject command(String operation,Object... fields){
        try{
            JSONObject request=new JSONObject().put("op",operation);
            for(int i=0;i<fields.length;i+=2)request.put((String)fields[i],fields[i+1]);
            return request;
        }catch(JSONException impossible){throw new IllegalArgumentException("workspace-command");}
    }

    static byte[] takeSecret(EditText source){
        var input=source.getText();char[] chars=new char[input.length()];
        input.getChars(0,input.length(),chars,0);input.clear();
        var encoded=StandardCharsets.UTF_8.encode(CharBuffer.wrap(chars));
        byte[] bytes=new byte[encoded.remaining()];encoded.get(bytes);
        Arrays.fill(chars,'\0');if(encoded.hasArray())Arrays.fill(encoded.array(),(byte)0);
        return bytes;
    }

    void openNetwork(String next){openNetwork(next,"");}

    private void openNetwork(String next,String selectedNode) {
        String previousNetwork=network;
        WalletPane.Screen destination=switch(screen){
            case ACTIVITY,WALLETS,NETWORK,SETTINGS->screen;
            case CONNECT_NODE,SCAN_NODE->NETWORK;
            default->HOME;
        };
        long scope=++version;
        closeDialog();stopCamera();
        storageFailed=false;loadingProfile=true;requestingRefresh=false;busy=true;problem="";
        render();
        worker.execute(()->{
            RustBridge candidate=null;
            try{
                candidate=WalletSyncJob.take(next);
                if(candidate==null)candidate=new RustBridge(getNoBackupFilesDir().getAbsolutePath(),next);
                JSONObject current=candidate.request(command("workspace"),new byte[0]);
                if(!selectedNode.isEmpty()){
                    boolean exists=false;
                    var saved=current.optJSONArray("nodes");
                    if(saved!=null)for(int i=0;i<saved.length();i++){
                        var row=saved.optJSONObject(i);
                        if(row!=null&&selectedNode.equals(row.optString("id"))){exists=true;break;}
                    }
                    if(!exists)throw new IllegalStateException("node-selection");
                }
                boolean needsWallet=requiresNetworkWallet(previousNetwork,next,current.optBoolean("hasWallet"));
                JSONObject loaded=selectedNode.isEmpty()||needsWallet?current:
                    candidate.request(command("use-node","id",selectedNode),new byte[0]);
                RustBridge ready=candidate;
                runOnUiThread(()->{
                    if(stale(scope)){ready.close();return;}
                    if(requiresNetworkWallet(network,next,loaded.optBoolean("hasWallet"))){
                        ready.close();busy=false;loadingProfile=false;
                        offerNetworkWallet(next);
                        setupNode=selectedNode;
                        render();
                        return;
                    }
                    worker.execute(()->{
                        if(core!=null)core.close();
                        core=ready;
                    });
                    network=next;node=new JSONObject();
                    getPreferences(MODE_PRIVATE).edit().putString("network",next).apply();
                    busy=false;loadingProfile=false;adopt(loaded,destination);
                    if(!selectedNode.isEmpty())confirm("Wallet endpoint selected");
                });
            }catch(Exception error){
                if(candidate!=null)candidate.close();
                runOnUiThread(()->{
                    if(stale(scope))return;
                    loadingProfile=false;storageFailed=profile.length()==0;
                    failure(error);
                });
            }
        });
    }


    private boolean stale(long scope){return scope!=version||isFinishing()||isDestroyed();}

    private void work(JSONObject action,byte[] password,Consumer<JSONObject> response) {
        workOnNetwork(network,action,password,response);
    }

    private void workOnNetwork(String target,JSONObject action,byte[] password,Consumer<JSONObject> response) {
        if(busy){Arrays.fill(password,(byte)0);return;}
        boolean current=target.equals(network);
        long scope=version;
        busy=true;problem="";render();
        worker.execute(()->{
            try{
                JSONObject value;
                if(current){
                    if(core==null)throw new IllegalStateException("workspace-unavailable");
                    value=core.request(action,password);
                }else{
                    try(var candidate=new RustBridge(getNoBackupFilesDir().getAbsolutePath(),target)){
                        value=candidate.request(action,password);
                    }
                }
                runOnUiThread(()->{
                    if(stale(scope))return;
                    busy=false;response.accept(value);render();
                });
            }catch(Exception error){runOnUiThread(()->{
                if(stale(scope))return;
                if("transaction-sender".equals(action.optString("op"))){
                    busy=false;
                    response.accept(new JSONObject());
                    render();
                }else failure(error);
            });}
            finally{Arrays.fill(password,(byte)0);}
        });
    }

    private void call(Consumer<JSONObject> response,String operation,Object...fields){work(command(operation,fields),new byte[0],response);}

    @Override public void unlock(EditText entry){
        if(busy||entry.length()==0)return;
        if(dialog!=null&&dialog.unlockStatus!=null){
            dialog.unlockStatus.setText(R.string.wallet_unlock_verifying);
            dialog.window.setCancelable(false);
            dialog.window.setCanceledOnTouchOutside(false);
        }
        nativeUnlocked=true;
        work(command("unlock"),takeSecret(entry),state->{
            if(!foreground){lock();return;}
            closeDialog();
            present(state);
        });
    }

    private void present(JSONObject state){
        showCachedBalance(state);
        profile=state;screen=unlockBackground;
        if(recipientAfterUnlock.isEmpty())render();
        else{recipient=recipientAfterUnlock;recipientAfterUnlock="";navigate(SEND);}
        requestStatus(false);
    }

    private void showCachedBalance(JSONObject state){
        var snapshot=state.optJSONObject("cachedView");
        state.remove("cachedView");
        if(snapshot!=null&&!state.optBoolean("locked",true)){
            view=snapshot;refreshed=true;showingSnapshot=true;
            refreshedAt=java.util.concurrent.TimeUnit.SECONDS.toMillis(snapshot.optLong("cachedAt"));
        }
    }

    static String reportedNodeState(String previous,String state,String issue,boolean manual){
        if(!manual&&previous.equals("connected")&&state.equals("disconnected")){
            return switch(issue){
                case "phone-connect","phone-connect-timeout","phone-route-unreachable","phone-port-refused",
                     "phone-resolve","phone-timeout","frame-timeout","peer-closed"->"retrying";
                default->state;
            };
        }
        return state;
    }

    private void refreshVisibleStatus(boolean walletDataChanged){
        if(dialog!=null&&dialog==syncDialog)dialog.updateDetails(syncDetails());
        if(pane==null)return;
        String state=node.optString("state");
        String label=connectionLabel(state);
        pane.updateNetworkHeader(node);
        pane.updateTransfers(node);
        if(screen==NETWORK||screen==HOME){
            var chain=node.optJSONObject("chain");
            String issue=node.optString("problem");
            pane.updateConnectionSummary(label,activeNodeName(),screen==NETWORK?WalletPane.homeSync(node):heightLabel(chain),elapsed(node.optLong("lastContact")*1000),
                state.equals("disconnected")&&!issue.isEmpty()?message(issue):"");
        }
        if(screen==NETWORK)controls.updateNodeStatus();
        if(screen==HOME){
            pane.updateWallet(view.optJSONObject("balance"),balanceFreshness(),balanceCached());
            if(walletDataChanged&&!busy)pane.updateRecent(activityEntries(false));
        }else if(screen==ACTIVITY&&walletDataChanged&&!busy){
            pane.updateHistory(activityEntries(true));
        }
    }

    void requestStatus(boolean reconnect){
        if(busy||requestingRefresh||loadingOlder||loadingProfile||storageFailed||!foreground)return;
        if(!reconnect&&profile.isNull("endpoint"))return;
        if(!reconnect&&android.os.SystemClock.elapsedRealtime()<retryStatusAfter)return;
        if(needsLocalNetworkPermission()&&localEndpoint(profile.optString("endpoint"))){
            if(reconnect)allowLocalNetwork(()->requestStatus(true));
            else if(!node.optString("problem").equals("android-local-permission")){
                put(node,"state","disconnected");put(node,"problem","android-local-permission");
                refreshVisibleStatus(false);
            }
            return;
        }
        long scope=version;
        String mode=profile.optString("mode",node.optString("mode"));
        boolean publicWallet=mode.equals("trusted")||mode.equals("public");
        boolean opened=walletOpen();
        var saved=profile.optJSONArray("wallets");
        boolean scanSaved=profile.optBoolean("syncAllWallets",true)&&saved!=null&&saved.length()>0;
        boolean includeWallet=publicWallet&&(hasWallet()||scanSaved)
            ||opened&&(screen==HOME||screen==ACTIVITY);
        nextStatus=android.os.SystemClock.elapsedRealtime()+4000;
        requestingRefresh=true;
        JSONObject request=command("refresh","wallet",includeWallet,"follow",includeWallet&&!reconnect,
            "notify",WalletSyncJob.alerts(this),
            "lockedScan",!opened,
            "known",opened&&includeWallet&&!reconnect&&walletRevision!=null?walletRevision:JSONObject.NULL);
        worker.execute(()->{
            try{
                JSONObject reply=core.request(request,new byte[0]);
                JSONObject status=reply.getJSONObject("node");
                JSONObject data=reply.optJSONObject("view");
                runOnUiThread(()->{
                    if(stale(scope))return;
                    requestingRefresh=false;
                    if(!foreground)return;
                    if(reply.optBoolean("transactionNotice"))WalletSyncJob.notifyTransaction(this);
                    if(status.optString("state").equals("disconnected")){
                        if(!status.has("chain")&&node.has("chain"))put(status,"chain",node.opt("chain"));
                        if(status.optLong("lastContact")==0&&node.optLong("lastContact")!=0)
                            put(status,"lastContact",node.optLong("lastContact"));
                    }
                    String oldState=node.optString("state");
                    recordStatusAttempt(status.optString("state").equals("connected"));
                    String state=reportedNodeState(oldState,status.optString("state"),status.optString("problem"),reconnect);
                    put(status,"state",state);
                    node=status;
                    if(data!=null&&opened&&walletOpen()){
                        applyWalletView(data);
                        walletRevision=reply.optString("revision",null);
                    }else if(includeWallet&&reply.optBoolean("unchanged")&&walletRevision!=null){
                        refreshed=true;refreshedAt=System.currentTimeMillis();
                    }else if(includeWallet){
                        walletRevision=null;
                        if(reply.optBoolean("syncing")&&view.has("balance"))showingSnapshot=true;
                    }
                    cycle.removeCallbacks(walletFollow);
                    if(includeWallet&&state.equals("connected")){
                        var sync=status.optJSONObject("walletSync");
                        if(reply.optBoolean("catchingUp"))cycle.postDelayed(walletFollow,40);
                        else if(sync!=null&&sync.optBoolean("complete")&&sync.optBoolean("liveUpdates"))
                            cycle.postDelayed(walletFollow,300);
                    }
                    refreshVisibleStatus(data!=null&&opened&&walletOpen());
                });
            }catch(Exception error){runOnUiThread(()->{
                if(stale(scope))return;
                requestingRefresh=false;
                if(!foreground)return;
                walletRevision=null;
                recordStatusAttempt(false);
                put(node,"state","disconnected");
                refreshVisibleStatus(false);
            });}
        });
    }


    private void applyWalletView(JSONObject data){
        applyActivityRefresh(data);
        view=data;refreshed=true;showingSnapshot=false;refreshedAt=System.currentTimeMillis();
        if(screen==SEND)editFeeDraft();
    }

    @Override public boolean pendingSupported(){
        var history=view.optJSONObject("history");
        return history==null||history.optBoolean("pendingSupported",true);
    }

    private void recordStatusAttempt(boolean connected){
        if(connected){
            consecutiveStatusFailures=0;
            retryStatusAfter=0;
        }else{
            retryStatusAfter=android.os.SystemClock.elapsedRealtime()
                +retryDelayMillis(consecutiveStatusFailures);
            consecutiveStatusFailures=Math.min(consecutiveStatusFailures+1,3);
        }
    }

    static long retryDelayMillis(int failures){return 7000L<<Math.min(3,Math.max(0,failures));}

    private void applyActivityRefresh(JSONObject data){
        var latest=data.optJSONObject("history");
        var prior=view.optJSONObject("history");
        if(latest==null||prior==null||showingSnapshot||
            !latest.optString("tip").equals(prior.optString("tip"))){
            pagedHistory=false;olderFailed=false;
            return;
        }
        if(pagedHistory){
            var head=latest.optJSONArray("entries");
            var old=prior.optJSONArray("entries");
            if(head==null||old==null)return;
            var rows=new org.json.JSONArray();
            boolean samePending=true;
            for(int i=0;i<head.length();i++){
                var row=head.optJSONObject(i);
                if(row!=null&&row.optLong("confirmations")==0){
                    var previous=old.optJSONObject(rows.length());
                    samePending&=previous!=null&&previous.toString().equals(row.toString());
                    rows.put(row);
                }
            }
            var nextOld=old.optJSONObject(rows.length());
            if(samePending&&(nextOld==null||nextOld.optLong("confirmations")>0)&&
                latest.optBoolean("pendingSupported",true)==prior.optBoolean("pendingSupported",true)){
                put(data,"history",prior);
                return;
            }
            for(int i=0;i<old.length();i++){
                var row=old.optJSONObject(i);
                if(row!=null&&row.optLong("confirmations")>0)rows.put(row);
            }
            var combined=command("history","tip",prior.opt("tip"),"cursor",prior.opt("cursor"),
                "entries",rows,"pendingSupported",latest.optBoolean("pendingSupported",true));
            combined.remove("op");
            latest=combined;
        }
        put(data,"history",latest.toString().equals(prior.toString())?prior:latest);
    }


    @Override public boolean hasWallet(){return profile.optBoolean("hasWallet");}
    @Override public boolean walletOpen(){return hasWallet()&&!isLocked();}
    boolean isLocked(){return profile.optBoolean("locked",true);}

    static WalletPane.Screen walletDestination(WalletPane.Screen destination,boolean hasWallet,boolean locked){
        return switch(destination){
            case SEND,RECEIVE,REVIEW,AUTHORIZE,RESULT,TRANSACTION->hasWallet?(locked?LOCKED:destination):HOME;
            case LOCKED->hasWallet?LOCKED:HOME;
            default->destination;
        };
    }

    private void adopt(JSONObject next,WalletPane.Screen destination){
        wipePrivate();showCachedBalance(next);profile=next;nativeUnlocked=!isLocked()&&hasWallet();
        screen=walletDestination(destination,hasWallet(),isLocked());
        render();requestStatus(false);
    }

    private void clearSetup(){
        setupMode="";imported="";walletName="";fileContext=-1;
        setupNetwork="";
        setupNode="";
    }

    private void wipePrivate(){
        controls.clearReceivingCode();
        historyMode=0;
        appliedQuery="";cycle.removeCallbacks(activitySearchJob);

        view=new JSONObject();review=new JSONObject();outcome=new JSONObject();selected=new JSONObject();
        clearNodeForm();scanned="";recipient="";amount="";query="";
        additional.clear();
        feePriority="standard";feeRate="";sendMaximum=false;
        feePreview=new JSONObject();feePreviewKey="";feeCaption=null;maximumCaption=null;feeButton=null;
        cycle.removeCallbacks(feePreviewJob);
        imagePick=null;recipientAfterUnlock="";localNetworkRetry=null;localNetworkResume=null;
        activityScroll=new WalletPane.ActivityPosition(0,0);
        parsedHistory=null;parsedActivity=List.of();
        pagedHistory=false;loadingOlder=false;olderFailed=false;nextStatus=0;walletRevision=null;
        retryStatusAfter=0;consecutiveStatusFailures=0;
        clearSetup();clearFeedback();refreshed=false;showingSnapshot=false;requestingRefresh=false;
    }

    void lockFromMenu(){
        lock();
        if(foreground&&hasWallet())showLockedPrompt();
    }

    void lock(){
        if(!profile.optBoolean("hasWallet"))return;
        closeDialog();stopCamera();++version;
        profile.remove("address");profile.remove("recipients");profile.remove("uncertain");put(profile,"locked",true);
        wipePrivate();busy=false;loadingProfile=false;nativeUnlocked=false;problem="";
        screen=switch(screen){
            case HOME,ACTIVITY,WALLETS,NETWORK,SETTINGS,LOCKED->screen;
            case SCANNER->LOCKED;
            default->HOME;
        };
        render();
        worker.execute(()->{
            try{if(core!=null)core.request(command("lock"),new byte[0]);}catch(Exception ignored){}
            runOnUiThread(()->requestStatus(false));
        });
    }

    void navigate(WalletPane.Screen next){
        if(busy)return;
        problem="";
        next=walletDestination(next,hasWallet(),isLocked());
        if(screen==NETWORK&&next!=NETWORK&&feedbackTone==WalletPane.NoticeTone.PROGRESS)clearFeedback();
        if(next==LOCKED){
            if(screen!=LOCKED)unlockBackground=switch(screen){
                case HOME,ACTIVITY,WALLETS,NETWORK,SETTINGS->screen;
                default->HOME;
            };
            screen=LOCKED;
            render();
            showUnlockPrompt();
            return;
        }
        if(screen==SETUP&&next!=SETUP)clearSetup();
        if(screen==ACTIVITY&&next!=ACTIVITY){
            cycle.removeCallbacks(activitySearchJob);
            appliedQuery=query;
        }
        if((next==HOME||next==ACTIVITY||next==WALLETS||next==NETWORK||next==SETTINGS)&&next!=screen){
            clearNodeForm();
            if(screen==REVIEW||screen==AUTHORIZE){
                final var destination=next;
                review=new JSONObject();
                call(ignored->{screen=destination;if(screen==HOME||screen==NETWORK||screen==ACTIVITY)requestStatus(false);},"cancel");
                return;
            }
        }
        if(next==SEND){
            if(screen==RESULT){recipient="";amount="";additional.clear();sendMaximum=false;outcome=new JSONObject();}
            if(screen==REVIEW||screen==AUTHORIZE){
                review=new JSONObject();call(ignored->{screen=SEND;},"cancel");return;
            }
        }
        if(next==ACTIVITY&&next==screen)return;
        if(screen==ACTIVITY&&pane!=null)activityScroll=pane.activityPosition();
        screen=next;render();
        if(next==ACTIVITY&&pane!=null)pane.restoreActivity(activityScroll);
        if(next==NETWORK||(next==HOME||next==ACTIVITY)&&
            (android.os.SystemClock.elapsedRealtime()>=nextStatus||walletOpen()&&!historyAvailable()))requestStatus(false);
    }

    static WalletPane.Screen backDestination(WalletPane.Screen from,
                                                  WalletPane.Screen setupOrigin,WalletPane.Screen unlockOrigin){
        return switch(from){
            case REVIEW->SEND;
            case AUTHORIZE->REVIEW;
            case TRANSACTION->ACTIVITY;
            case SCANNER->SEND;
            case SCAN_NODE->CONNECT_NODE;
            case CONNECT_NODE->NETWORK;
            case SETUP->setupOrigin;
            case LOCKED->unlockOrigin;
            default->HOME;
        };
    }

    private void back(){
        if(busy)return;
        if(screen==SETUP&&!setupMode.isEmpty()&&!setupNetwork.isEmpty()){
            setupMode="";walletName="";imported="";fileContext=-1;problem="";render();
            return;
        }
        navigate(backDestination(screen,setupReturn,unlockBackground));
    }

    String setupNetworkTitle(){return networkTitle(setupNetwork.isEmpty()?network:setupNetwork);}
    boolean awaitingNetworkWallet(){return !setupNetwork.isEmpty()&&setupMode.isEmpty();}

    static boolean requiresNetworkWallet(String current,String target,boolean hasWallet){
        return !current.equals(target)&&!hasWallet;
    }

    private void offerNetworkWallet(String target){
        if(screen!=SETUP)setupReturn=screen;
        clearSetup();
        setupNetwork=target;screen=SETUP;
    }

    private void requestNetwork(String target){
        workOnNetwork(target,command("workspace"),new byte[0],candidate->{
            if(requiresNetworkWallet(network,target,candidate.optBoolean("hasWallet"))){
                offerNetworkWallet(target);
            }else openNetwork(target);
        });
    }

    void setup(String operation){
        if(busy||storageFailed)return;
        if(screen!=SETUP)setupReturn=screen;
        if(screen!=SETUP)clearSetup();
        setupMode=operation;screen=SETUP;problem="";render();
    }


    void finishSetup(EditText password){
        if(busy)return;
        if(walletName.trim().isEmpty()){problem="Enter a wallet name.";render();return;}
        if(setupMode.equals("restore-wallet")&&imported.isEmpty()){problem="Choose an encrypted wallet file.";render();return;}
        String op=setupMode;
        JSONObject request=op.equals("restore-wallet")?command(op,"name",walletName.trim(),"envelope",imported):command(op,"name",walletName.trim());
        String target=setupNetwork;
        if(target.isEmpty()){
            work(request,takeSecret(password),next->{adopt(next,HOME);confirm(op.equals("restore-wallet")?"Wallet restored":"Wallet created");});
        }else{
            String selected=setupNode;
            workOnNetwork(target,request,takeSecret(password),next->openNetwork(target,selected));
        }
    }

    void chooseBackup(){
        if(nativeUnlocked){
            String savedName=walletName,target=setupNetwork,selected=setupNode;
            lock();
            setupMode="restore-wallet";walletName=savedName;setupNetwork=target;setupNode=selected;
            screen=SETUP;render();
        }
        fileContext=version;chooseWallet.launch(new String[]{"application/octet-stream","*/*"});
    }
    private void importWallet(Uri uri){
        if(uri==null||fileContext!=version||screen!=SETUP||!setupMode.equals("restore-wallet"))return;
        long scope=version;
        worker.execute(()->{
            try(InputStream input=getContentResolver().openInputStream(uri)){
                if(input==null)throw new IOException("wallet-size");
                byte[] bytes=new byte[4097];int used=0;
                while(used<bytes.length){
                    int more=input.read(bytes,used,bytes.length-used);
                    if(more<0)break;
                    if(more==0)throw new IOException("wallet-size");
                    used+=more;
                }
                if(used==0||used>4096)throw new IOException("wallet-size");
                String envelope=android.util.Base64.encodeToString(bytes,0,used,android.util.Base64.NO_WRAP);
                Arrays.fill(bytes,(byte)0);
                runOnUiThread(()->{
                    if(!stale(scope)&&screen==SETUP&&setupMode.equals("restore-wallet")){
                        imported=envelope;render();
                    }
                });
            }catch(Exception error){runOnUiThread(()->{if(!stale(scope)&&screen==SETUP)failure(error);});}
        });
    }

    void selectWallet(String id){
        if(busy)return;
        if(id.equals(profile.optString("walletId"))){
            if(isLocked())navigate(LOCKED);
            return;
        }
        ++version;wipePrivate();profile.remove("address");profile.remove("recipients");put(profile,"locked",true);
        // Selection serializes a native lock followed by the switch.
        nativeUnlocked=false;
        call(next->adopt(next,HOME),"select-wallet","id",id);
    }

    void rename(JSONObject row,boolean wallet){
        if(busy)return;
        var prompt=new WalletDialog(this,ink,wallet?"Rename wallet":"Edit node name","");
        var field=ink.field("Name","Enter a name",InputType.TYPE_CLASS_TEXT);
        field.setSingleLine(true);
        field.setText(row.optString("name"));
        ink.add(prompt.content,field,13);
        field.setImeOptions(EditorInfo.IME_ACTION_DONE);
        long scope=version;
        Runnable save=()->{
            String name=field.getText().toString().trim();
            if(name.isEmpty()){field.setError("Enter a name.");return;}
            closeDialog();
            if(!stale(scope)){
                String target=wallet?network:row.optString("network",network);
                var request=command(wallet?"rename-wallet":"rename-node","id",row.optString("id"),"name",name);
                workOnNetwork(target,request,new byte[0],next->{
                    if(target.equals(network)){profile=next;confirm("Name saved");}
                    else refreshNodeCatalog("Name saved");
                });
            }
        };
        field.setOnEditorActionListener((view,id,event)->{if(id!=EditorInfo.IME_ACTION_DONE)return false;save.run();return true;});
        prompt.action("Save",true,save);
        prompt.action("Cancel",false,this::closeDialog);
        showDialog(prompt,field);
    }

    private boolean scanningWallets;
    private final Runnable walletScanTimer=new Runnable(){
        @Override public void run(){
            if(!foreground)return;
            refreshWalletCatalog();
            cycle.postDelayed(this,3000);
        }
    };

    void toggleContinuousSync(){
        if(!foreground||busy)return;
        var service=new Intent(this,WalletSyncService.class);
        if(WalletSyncService.running()){
            stopService(service);
        }else{
            try{
                startForegroundService(service.setAction("start"));
            }catch(IllegalStateException|SecurityException unavailable){
                showFeedback("Android blocked continuous sync. Check battery restrictions and try again.",WalletPane.NoticeTone.ERROR);
                return;
            }
        }
        cycle.postDelayed(()->{
            if(foreground&&screen==SETTINGS)render();
        },350);
    }

    void setTransactionNotifications(boolean enabled){
        if(enabled&&Build.VERSION.SDK_INT>=33&&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)!=PackageManager.PERMISSION_GRANTED){
            notificationAccess.launch(Manifest.permission.POST_NOTIFICATIONS);
            return;
        }
        WalletSyncJob.setAlerts(this,enabled);
        if(enabled&&!WalletSyncJob.alerts(this))
            showFeedback("Allow notifications in Android settings to receive transaction alerts.",WalletPane.NoticeTone.ERROR);
        nextStatus=0;
        requestStatus(false);
        render();
    }

    void setSyncAllWallets(boolean enabled){
        call(next->{
            put(profile,"syncAllWallets",next.optBoolean("syncAllWallets",true));
            nextStatus=0;
            confirm("Wallet sync preference saved");
        },"set-sync-all-wallets","enabled",enabled);
    }

    private void refreshWalletCatalog(){
        if(busy||scanningWallets||storageFailed||profile.optString("network").isEmpty())return;
        scanningWallets=true;
        long scope=version;
        worker.execute(()->{
            JSONObject next=null;
            try{if(core!=null)next=core.request(command("workspace"),new byte[0]);}
            catch(Exception ignored){/* Keep the current profile until the next scan. */}
            JSONObject result=next;
            runOnUiThread(()->{
                scanningWallets=false;
                if(result!=null&&!stale(scope)&&foreground&&!busy)applyWalletCatalog(result);
            });
        });
    }

    private void applyWalletCatalog(JSONObject next){
        boolean changed=!profile.optString("walletId").equals(next.optString("walletId"))
            || (nativeUnlocked&&next.optBoolean("locked",true));
        boolean listingChanged=!profile.optString("wallets").equals(next.optString("wallets"))
            || profile.optBoolean("syncAllWallets",true)!=next.optBoolean("syncAllWallets",true)
            || !profile.optString("walletDirectoryIssue").equals(next.optString("walletDirectoryIssue"))
            || !profile.optString("walletDirectory").equals(next.optString("walletDirectory"));
        if(changed){
            ++version;
            closeDialog();
            adopt(next,screen);
        }else{
            profile=next;
            if(listingChanged&&pickerOpen){closeDialog();walletPicker();}
            else if(listingChanged&&(screen==WALLETS||screen==SETTINGS))render();
        }
    }

    private String directoryNetwork="";
    private JSONObject directoryProfile=new JSONObject();

    String directoryTarget(){
        return directoryNetwork.isEmpty()?network:directoryNetwork;
    }

    JSONObject directoryInfo(){
        String target=directoryTarget();
        if(target.equals(network))return profile;
        return target.equals(directoryProfile.optString("network"))?directoryProfile:new JSONObject();
    }

    void chooseDirectoryNetwork(){
        choice("Directory network",List.of("Mainnet","Testnet","Regtest"),index->{
            directoryNetwork=new String[]{"mainnet","testnet","regtest"}[index];
            if(directoryNetwork.equals(network))render();
            else workOnNetwork(directoryNetwork,command("workspace"),new byte[0],this::applyDirectoryReply);
        });
    }

    private void applyDirectoryReply(JSONObject next){
        if(network.equals(next.optString("network"))){
            applyWalletCatalog(next);
        }else{
            directoryProfile=command("directory","network",next.optString("network"),
                "walletDirectory",next.optString("walletDirectory"),
                "walletDirectoryIssue",next.optString("walletDirectoryIssue"));
        }
    }

    private void saveDirectory(String target,JSONObject request){
        workOnNetwork(target,request,new byte[0],next->{
            applyDirectoryReply(next);
            confirm("Wallet directory saved");
        });
    }

    void chooseWalletDirectory(){
        if(busy)return;
        String target=directoryTarget();
        var prompt=new WalletDialog(this,ink,"Wallet directory","Choose a folder Cairn can read and write. Android restricts access to other apps’ folders.");
        var field=ink.field("Folder path","Absolute Android folder path",InputType.TYPE_CLASS_TEXT);
        field.setSingleLine(true);
        field.setText(directoryInfo().optString("walletDirectory",""));
        ink.add(prompt.content,field,8);
        prompt.action("Save directory",true,()->{
            String path=field.getText().toString().trim();
            if(path.isEmpty()||!path.startsWith("/")){field.setError("Enter an absolute folder path.");return;}
            closeDialog();
            saveDirectory(target,command("wallet-directory","path",path));
        });
        prompt.action("Use default",false,()->{
            closeDialog();
            saveDirectory(target,command("default-wallet-directory"));
        });
        prompt.action("Use app folder on shared storage",false,()->{
            closeDialog();
            long scope=version;
            worker.execute(()->{
                String path=null;
                try{
                    var directory=getExternalFilesDir("wallets");
                    if(directory!=null)path=directory.getAbsolutePath();
                }catch(SecurityException ignored){/* This storage may not be available. */}
                String selectedPath=path;
                runOnUiThread(()->{
                    if(stale(scope)||!foreground||busy)return;
                    if(selectedPath==null)showFeedback(message("wallet-directory-unreadable"),WalletPane.NoticeTone.ERROR);
                    else saveDirectory(target,command("wallet-directory","path",selectedPath));
                });
            });
        });
        prompt.action("Cancel",false,this::closeDialog);
        showDialog(prompt,null);
    }

    void removeWallet(JSONObject row){
        askPassword("Delete "+row.optString("name")+"?",
            row.optString("address")+"\n\nThis permanently deletes the wallet file. Without a valid backup you may permanently lose access to its funds. Create a backup first.",true,password->
            work(command("remove-wallet","id",row.optString("id"),"address",row.optString("address"),"fileRef",row.optString("fileRef")),password,next->{
                if(!profile.optString("walletId").equals(next.optString("walletId"))||next.optBoolean("locked"))adopt(next,WALLETS);
                else profile=next;
                confirm("Wallet file deleted");
            }));
    }

    private void askPassword(String title,String description,boolean destructive,Consumer<byte[]> authorized){
        if(busy)return;
        var prompt=new WalletDialog(this,ink,title,description);
        var input=ink.password(prompt.content,"Wallet password",true);
        var hint=ink.signal("Enter your wallet password.",ink.p.red(),13);
        hint.setVisibility(View.GONE);
        ink.add(prompt.content,hint,8);
        long scope=version;
        Runnable submit=()->{
            if(stale(scope)||busy||!foreground){closeDialog();return;}
            if(input.length()==0){hint.setVisibility(View.VISIBLE);input.requestFocus();return;}
            byte[] secret=takeSecret(input);
            closeDialog();
            authorized.accept(secret);
        };
        input.setOnEditorActionListener((view,id,event)->{if(id!=EditorInfo.IME_ACTION_GO)return false;if(!destructive)submit.run();return true;});
        prompt.action(destructive?"Delete wallet file":"Continue",!destructive,submit);
        prompt.action("Cancel",false,this::closeDialog);
        showDialog(prompt,input);
    }

    private void showLockedPrompt(){
        var prompt=new WalletDialog(this,ink,"Wallet locked",profile.optString("name")+" · "+networkTitle());
        ink.add(prompt.content,ink.centered("Unlock to see your balance, activity, and payments.",14,ink.p.quiet(),false),12);
        prompt.action("Unlock wallet",true,()->navigate(LOCKED));
        prompt.action("Continue locked",false,this::closeDialog);
        showDialog(prompt,null);
        prompt.protectBackdrop();
    }

    private void showUnlockPrompt(){
        var prompt=new WalletDialog(this,ink,"Unlock wallet",profile.optString("name")+" · "+networkTitle());
        var input=ink.password(prompt.content,"Wallet password",true);
        var message=ink.centered("",13,ink.p.red(),false);
        message.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        ink.add(prompt.content,message,7);
        prompt.unlockStatus=message;
        Runnable unlock=()->unlock(input);
        input.setOnEditorActionListener((view,id,event)->{
            if(id!=EditorInfo.IME_ACTION_GO)return false;
            unlock.run();
            return true;
        });
        prompt.action("Unlock wallet",true,unlock);
        prompt.action("Cancel",false,()->{if(!busy)closeDialog();});
        showDialog(prompt,input);
        prompt.protectBackdrop();
    }

    private void showDialog(WalletDialog prompt,EditText field){
        closeDialog();
        dialog=prompt;
        prompt.window.setOnDismissListener(ignored->{
            if(field!=null)field.getText().clear();
            if(dialog==prompt){
                if(prompt==syncDialog)syncDialog=null;
                pickerOpen=false;
                dialog=null;
                if(prompt==feePicker){feePicker=null;feeButtons.clear();}
                prompt.clearBackdrop();
                if(prompt.unlockStatus!=null&&screen==LOCKED){
                    screen=unlockBackground;
                    render();
                }
            }
        });
        prompt.show(field);
    }

    private void closeDialog(){
        if(dialog==null)return;
        pickerOpen=false;
        WalletDialog current=dialog;
        if(current==syncDialog)syncDialog=null;
        dialog=null;
        if(current==feePicker){feePicker=null;feeButtons.clear();}
        current.clearBackdrop();
        current.window.dismiss();
        if(current.unlockStatus!=null&&screen==LOCKED)screen=unlockBackground;
    }

    void choice(String title,List<String> names,IntConsumer selected){
        if(busy)return;
        var prompt=new WalletDialog(this,ink,title,"");
        long scope=version;
        for(int i=0;i<names.size();i++){
            int index=i;
            prompt.action(names.get(i),false,()->{
                closeDialog();
                if(!stale(scope)&&foreground)selected.accept(index);
            });
        }
        prompt.action("Cancel",false,this::closeDialog);
        showDialog(prompt,null);
    }

    void backup(JSONObject row){
        askPassword("Export encrypted backup","You will need this password to restore the backup.",false,password->
            work(command("backup","id",row.optString("id")),password,next->{
                if(pendingBackup!=null)Arrays.fill(pendingBackup,(byte)0);
                pendingBackup=android.util.Base64.decode(next.optString("envelope"),android.util.Base64.DEFAULT);
                saveWallet.launch("cairn-backup.wallet");
            }));
    }

    private void writeBackup(Uri uri){
        byte[] envelope=pendingBackup;pendingBackup=null;
        if(envelope==null)return;
        if(uri==null){Arrays.fill(envelope,(byte)0);return;}
        long scope=version;
        worker.execute(()->{
            try(var output=getContentResolver().openOutputStream(uri,"wt")){
                if(output==null)throw new IOException("wallet-backup-write");
                output.write(envelope);
            }catch(IOException|SecurityException error){
                runOnUiThread(()->{if(!stale(scope))failure(new IOException("wallet-backup-write"));});
                return;
            }
            finally{Arrays.fill(envelope,(byte)0);}
            runOnUiThread(()->{if(!stale(scope))confirm("Encrypted backup saved");});
        });
    }

    void nodeAction(String operation,JSONObject row){
        if(!operation.equals("remove-node")&&needsLocalNetworkPermission()&&localEndpoint(row.optString("endpoint"))){
            allowLocalNetwork(()->nodeAction(operation,row));
            return;
        }
        String id=row.optString("id"),target=row.optString("network",network);
        if(operation.equals("test-node"))testNode(id,target);
        else if(target.equals(network))call(this::adoptNode,operation,"id",id);
        else if(operation.equals("use-node")){
            if(!busy)openNetwork(target,id);
        }else workOnNetwork(target,command(operation,"id",id),new byte[0],next->refreshNodeCatalog("Node removed"));
    }

    private void refreshNodeCatalog(String feedback){
        call(next->{profile=next;confirm(feedback);},"workspace");
    }

    private void testNode(String id,String target){
        if(screen!=NETWORK||busy||testingNode)return;
        testingNode=true;
        long scope=version;
        showFeedback("Testing connection…",WalletPane.NoticeTone.PROGRESS);
        boolean current=target.equals(network);
        worker.execute(()->{
            try{
                var request=command("test-node","id",id);
                JSONObject result;
                if(current){
                    if(core==null)throw new IllegalStateException("workspace-unavailable");
                    result=core.request(request,new byte[0]);
                }else try(var candidate=new RustBridge(getNoBackupFilesDir().getAbsolutePath(),target)){
                    result=candidate.request(request,new byte[0]);
                }
                runOnUiThread(()->finishNodeTest(scope,id,target,result,null));
            }catch(Exception error){
                runOnUiThread(()->finishNodeTest(scope,id,target,null,error));
            }
        });
    }

    private void finishNodeTest(long scope,String id,String target,JSONObject result,Exception error){
        testingNode=false;
        if(stale(scope)||screen!=NETWORK)return;
        controls.nodeTested(target,id,result);
        render();
        if(error==null)confirm("Node connection verified");
        else showFeedback("Connection test failed. "+message(error.getMessage()),WalletPane.NoticeTone.ERROR);
    }

    void showNodeForm(){
        if(busy)return;
        clearNodeForm();
        navigate(CONNECT_NODE);
    }

    private void clearNodeForm(){
        nodeName="";nodeAddress="";nodeFingerprint="";scannedNodeNetwork="";nodeTrustReview=false;
        nodeMode="public";
    }

    void changeNodeMode(String mode){nodeMode=mode;nodeTrustReview=false;problem="";render();}

    void clearNodeScan(){clearNodeForm();problem="";render();}

    void connectionIdentity(){
        askPassword("Wallet connection identity",
            "Use the password protecting your connection identity. A new identity has its own password.",false,password->
            work(command("connection-identity"),password,next->{profile=next;confirm("Connection identity unlocked");}));
    }

    void connectNode(){
        if(busy||screen!=CONNECT_NODE)return;
        if(!scannedNodeNetwork.isEmpty()&&!scannedNodeNetwork.equals(network))return;
        String address=nodeAddress.trim();
        if(address.isEmpty()){problem="Enter the node’s IP address and port.";render();return;}
        if(needsLocalNetworkPermission()&&localEndpoint(address)){
            allowLocalNetwork(this::connectNode);
            return;
        }
        String name=nodeName.trim().isEmpty()?"Wallet endpoint":nodeName.trim();
        String fingerprint=nodeMode.equals("authorized")?nodeFingerprint.trim().toLowerCase(Locale.ROOT):"";
        if(nodeTrustReview){
            var prompt=new WalletDialog(this,ink,"Trust this node?",
                "The node proved possession of its key. Cairn cannot verify the operator. If you have used this address before, confirm the change with the operator.");
            ink.add(prompt.content,ink.identifier(address),6);
            ink.add(prompt.content,ink.identifier(network),6);
            long scope=version;
            prompt.action("Trust and connect",true,()->{
                closeDialog();
                if(!stale(scope)&&screen==CONNECT_NODE)submitNode("replace-node-trust",name,address,fingerprint);
            });
            prompt.action("Cancel",false,this::closeDialog);
            showDialog(prompt,null);
        }else submitNode("connect-node",name,address,fingerprint);
    }

    private void submitNode(String operation,String name,String address,String fingerprint){
        nodeTrustReview=false;
        call(next->{clearNodeForm();adoptNode(next);confirm("Node connected");},
            operation,"name",name,"address",address,"fingerprint",fingerprint,"mode",nodeMode);
    }

    private void adoptNode(JSONObject next){
        ++version;wipePrivate();showCachedBalance(next);profile=next;node=next.optJSONObject("verifiedNode");
        if(node==null)node=new JSONObject();
        profile.remove("verifiedNode");screen=NETWORK;
        requestStatus(false);
    }

    boolean needsLocalNetworkPermission(){
        return Build.VERSION.SDK_INT>=37&&checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK)!=PackageManager.PERMISSION_GRANTED;
    }

    void allowLocalNetwork(Runnable retry){
        if(Build.VERSION.SDK_INT<37||!needsLocalNetworkPermission()){retry.run();return;}
        if(localNetworkRetry!=null)return;
        localNetworkScope=version;
        localNetworkRetry=retry;
        localNetworkAccess.launch(Manifest.permission.ACCESS_LOCAL_NETWORK);
    }

    private static boolean localEndpoint(String endpoint){
        String host=Uri.parse("https://"+endpoint).getHost();
        if(host==null||host.isEmpty())return false;
        if(host.startsWith("[")&&host.endsWith("]"))host=host.substring(1,host.length()-1);
        if(InetAddresses.isNumericAddress(host)){
            var address=InetAddresses.parseNumericAddress(host);
            return address.isLoopbackAddress()||address.isSiteLocalAddress()||address.isLinkLocalAddress()
                || address instanceof Inet6Address && (address.getAddress()[0]&0xfe)==0xfc;
        }
        String lower=host.toLowerCase(Locale.ROOT);
        return !lower.contains(".")||lower.endsWith(".local")||lower.endsWith(".lan");
    }

    void startScan(){
        if(busy)return;
        if(!walletOpen()){navigate(hasWallet()?LOCKED:HOME);return;}
        scanned="";navigate(SCANNER);
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)askCamera();
    }

    void startNodeScan(){
        if(busy||screen!=CONNECT_NODE)return;
        navigate(SCAN_NODE);
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)askCamera();
    }

    void openAppSettings(){
        startActivity(new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.fromParts("package",getPackageName(),null)));
    }

    void askCamera(){cameraAccess.launch(Manifest.permission.CAMERA);}
    void chooseImage(){
        if(busy||screen!=SCANNER)return;
        boolean open=profile.optBoolean("hasWallet")&&!isLocked();
        if(open)lock();
        imagePick=new ImagePick(version,open);
        imageFile.launch(new String[]{"image/png","image/jpeg"});
    }
    private void readImage(Uri uri){
        ImagePick pick=imagePick;
        imagePick=null;
        if(uri==null||pick==null||stale(pick.scope()))return;
        worker.execute(()->{
            try{
                String code=QrReader.image(this,uri);
                String found=pick.needsUnlock()
                    ?core.request(command("validate-address","address",code),new byte[0]).getString("address")
                    :code;
                runOnUiThread(()->{
                    if(stale(pick.scope()))return;
                    if(pick.needsUnlock()&&screen==LOCKED){
                        recipientAfterUnlock=found;
                        confirm("Address read. Unlock to continue.");
                    }else if(screen==SCANNER)acceptCode(found);
                });
            }catch(Exception error){runOnUiThread(()->{if(!stale(pick.scope()))failure(error);});}
        });
    }
    void camera(PreviewView preview,View torch){
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED){
            preview.setContentDescription("Camera is off. Enable it or open a QR image.");return;
        }
        camera=new QrReader();
        QrReader capture=camera;
        capture.bind(this,this,preview,value->{if(capture==camera&&foreground)acceptCode(value);},
            ()->{if(capture==camera&&capture.canTorch())torch.setVisibility(View.VISIBLE);},
            ()->{preview.setContentDescription("Camera is unavailable. Open a QR image or paste the code.");});
    }
    private void stopCamera(){if(camera!=null){camera.close();camera=null;}}
    void torch(){if(camera!=null)camera.toggleTorch();}
    void acceptCode(String value){
        if(busy||value.isBlank())return;
        if(screen==SCAN_NODE){
            call(details->{
                nodeAddress=details.optString("address");
                nodeFingerprint=details.optString("fingerprint");
                scannedNodeNetwork=details.optString("network");
                nodeTrustReview=false;
                screen=CONNECT_NODE;
            },"inspect-connection-code","code",value);
        }else if(screen==SCANNER){
            call(next->{recipient=next.optString("address");review=new JSONObject();screen=SEND;},"validate-address","address",value);
        }
    }

    private Object additionalRecipients(){
        if(additional.isEmpty())return JSONObject.NULL;
        var rows=new org.json.JSONArray();
        for(String[] item:additional){
            var row=new JSONObject();
            put(row,"address",item[0].trim());put(row,"amount",item[1].trim());
            rows.put(row);
        }
        return rows;
    }

    private JSONObject feeDraft(){
        return command("fee-preview","address",recipient.trim(),"amount",sendMaximum?"maximum":amount.trim(),
            "additional",additionalRecipients(),
            "feeRateCrn",feeRate.trim(),"endpoint",profile.optString("endpoint"),
            "spendable",number(view.optJSONObject("balance"),"spendable"));
    }

    void bindFeeButton(LinearLayout button){
        feeButton=button;
        showFeeCaption();
    }

    void bindMaximum(android.widget.TextView label){
        maximumCaption=label;
        showFeeCaption();
    }

    void bindFeeCaption(android.widget.TextView label){
        feeCaption=label;
        editFeeDraft();
    }

    void editFeeDraft(){
        if(screen!=SEND||isLocked())return;
        if(!feeDraft().toString().equals(feePreviewKey)){
            feePreview=new JSONObject();feePreviewKey="";
            cycle.removeCallbacks(feePreviewJob);
            if(!profile.isNull("endpoint"))cycle.postDelayed(feePreviewJob,320);
        }
        showFeeCaption();
    }

    private void fetchFees(){
        if(screen!=SEND||!foreground||isLocked()||profile.isNull("endpoint"))return;
        if(busy||feePreviewBusy){cycle.postDelayed(feePreviewJob,320);return;}
        JSONObject draft=feeDraft();
        String key=draft.toString();
        long scope=version;
        feePreviewBusy=true;
        worker.execute(()->{
            JSONObject reply;
            try{reply=core.request(draft,new byte[0]);}
            catch(Exception error){reply=new JSONObject();put(reply,"error",true);}
            JSONObject estimate=reply;
            runOnUiThread(()->{
                feePreviewBusy=false;
                if(stale(scope)||screen!=SEND)return;
                if(key.equals(feeDraft().toString())){
                    feePreview=estimate;feePreviewKey=key;
                    showFeeCaption();
                }
            });
        });
    }

    private JSONObject feeOption(String name){
        var options=feePreview.optJSONObject("options");
        return options==null?null:options.optJSONObject(name);
    }

    private String feeAmount(JSONObject option){
        return hidden?"•••••":WalletPane.money(option.optString("fee"))+" CRN";
    }

    private void showFeeCaption(){
        JSONObject option=feeOption(feePriority);
        if(maximumCaption!=null){
            String value;
            if(profile.isNull("endpoint"))value="Connect a node";
            else if(!feeDraft().toString().equals(feePreviewKey))value="Calculating…";
            else if(option==null||option.isNull("amount"))value="Unavailable";
            else value=hidden?"•••••":WalletPane.money(option.optString("amount"))+" CRN";
            maximumCaption.setText(getString(R.string.payment_maximum_value,value));
        }
        if(feeButton!=null){
            String title=feeTitle(feePriority);
            ((android.widget.TextView)feeButton.getChildAt(0)).setText(title);
            feeButton.setContentDescription("Network fee · "+title);
        }
        if(feeCaption==null)return;
        String label;
        if(option!=null&&!option.isNull("fee")){
            if(option.optBoolean("example"))label="Example fee for one input and two outputs.";
            else if(!option.isNull("total")){
                label="Estimated total debit · "+(hidden?"•••••":WalletPane.money(option.optString("total"))+" CRN");
                if(!option.isNull("inputs"))label+=" · "+option.optInt("inputs")+" of 256 inputs";
            }else label="Estimated network fee";
        }else if(option!=null){
            label="Estimate unavailable for this amount and fee rate.";
        }else if(feePreview.optBoolean("error")){
            label="Could not load a fee estimate.";
        }else if(feePriority.equals("custom")&&feePreview.has("options")){
            label="Enter a valid custom rate.";
        }else{
            label="Estimating network fees…";
        }
        if(option!=null&&!option.isNull("warning"))label+="\n"+option.optString("warning");
        feeCaption.setText(label);
        if(dialog==feePicker&&feePicker!=null){
            for(int i=0;i<feeButtons.size();i++){
                LinearLayout button=feeButtons.get(i);
                String title=feeTitle(FEE_OPTIONS.get(i));
                ((android.widget.TextView)button.getChildAt(0)).setText(title);
                button.setContentDescription(title);
            }
        }
    }

    private String feeTitle(String priority){
        var option=feeOption(priority);
        String title=Character.toUpperCase(priority.charAt(0))+priority.substring(1);
        return option==null||option.isNull("fee")?title:title+" · "+feeAmount(option);
    }

    void chooseFee(){
        if(busy)return;
        closeDialog();
        var prompt=new WalletDialog(this,ink,"Choose network fee","Estimates update as you edit the payment. The final fee appears on review.");
        feePicker=prompt;
        for(String priority:FEE_OPTIONS){
            var button=ink.button(feeTitle(priority),null,feePriority.equals(priority),()->{
                feePriority=priority;
                closeDialog();
                render();
            });
            feeButtons.add(button);
            ink.add(prompt.content,button,8);
        }
        prompt.action("Close",false,this::closeDialog);
        showDialog(prompt,null);
    }
    @Override public JSONObject feeReview(){return review;}

    void prepare(){
        call(next->{
            JSONObject funding=next.optJSONObject("funding");
            if(funding!=null){problem=funding.isNull("singlePayment")?"The available outputs cannot cover the amount and fee.":"One transaction cannot use that many outputs. Try a smaller amount.";}
            else{review=next;screen=REVIEW;}
        },"prepare","address",recipient.trim(),"amount",sendMaximum?"maximum":amount.trim(),
            "additional",additionalRecipients(),
            "feePriority",feePriority,"feeRateCrn",feeRate.trim());
    }
    void submitPayment(EditText password){
        if(busy||review.isNull("approval"))return;
        work(command("send","approval",review.optString("approval")),takeSecret(password),next->{
            outcome=next;review=new JSONObject();screen=RESULT;nextStatus=0;walletRevision=null;refreshPayment();
        });
    }
    void checkPayment(String id){
        outcome=command("payment-status","txid",id,"state","unknown","uncertain",true);
        navigate(RESULT);
        refreshPayment();
    }
    private boolean checkingPayment;
    private void refreshPayment(){
        String id=outcome.optString("txid");
        if(id.isEmpty()||checkingPayment||busy||!foreground||isLocked())return;
        long scope=version;
        checkingPayment=true;
        worker.execute(()->{
            JSONObject next=null;
            try{if(core!=null)next=core.request(command("payment-status","txid",id),new byte[0]);}
            catch(Exception ignored){/* Retry while the result is visible. */}
            JSONObject status=next;
            runOnUiThread(()->{
                checkingPayment=false;
                if(stale(scope)||!foreground||screen!=RESULT||!id.equals(outcome.optString("txid"))||status==null)return;
                String state=status.optString("state");
                long count=status.optLong("confirmations",0);
                boolean retryable=state.equals("unknown")&&status.optBoolean("retryable");
                if(state.equals(outcome.optString("state"))&&count==outcome.optLong("confirmations",0)
                    &&retryable==outcome.optBoolean("uncertain"))return;
                put(outcome,"state",state);put(outcome,"confirmations",count);
                if(state.equals("unknown"))put(outcome,"uncertain",retryable);
                if(state.equals("mempool")||state.startsWith("confirmed")||state.equals("replaced")){
                    put(outcome,"uncertain",false);profile.remove("uncertain");
                }
                controls.updatePaymentResult();
            });
        });
    }
    void paymentStatus(boolean retry){
        String id=outcome.optString("txid");
        Consumer<JSONObject> apply=next->{
            String state=next.optString("state");
            put(outcome,"state",state);
            if(state.equals("mempool")||state.startsWith("confirmed")){put(outcome,"uncertain",false);profile.remove("uncertain");}
        };
        if(retry)askPassword("Retry signed payment","Authorize a retry with your wallet password.",false,
            password->work(command("rebroadcast","txid",id),password,apply));
        else call(apply,"payment-status","txid",id);
    }

    @Override public boolean historyAvailable(){return view.optJSONObject("history")!=null;}
    @Override public boolean moreHistory(){
        var history=view.optJSONObject("history");
        return history!=null&&!showingSnapshot&&node.optString("state").equals("connected")&&
            !history.optString("cursor").isEmpty()&&!history.isNull("cursor");
    }
    @Override public boolean loadingHistory(){return loadingOlder;}
    @Override public boolean retryHistory(){return olderFailed;}
    @Override public boolean historyFiltered(){return historyMode!=0||!appliedQuery.isBlank();}

    private boolean pageShowsActivity(){return walletOpen()&&(screen==HOME||screen==ACTIVITY);}

    private List<WalletPane.Entry> activityEntries(boolean filtered){
        var history=view.optJSONObject("history");
        if(history!=parsedHistory){
            parsedHistory=history;
            parsedActivity=WalletPane.parseActivity(history);
        }
        if(!filtered||!historyFiltered())return parsedActivity;
        String search=appliedQuery.trim().toLowerCase(Locale.ROOT);
        var matched=new ArrayList<WalletPane.Entry>();
        for(var entry:parsedActivity){
            if((historyMode==0||(historyMode==2)==entry.received())&&
                (search.isEmpty()||entry.txid().contains(search)))matched.add(entry);
        }
        return matched;
    }

    void changeActivityQuery(String next){
        query=next;
        cycle.removeCallbacks(activitySearchJob);
        cycle.postDelayed(activitySearchJob,160);
    }

    private void applyActivitySearch(){
        appliedQuery=query;
        if(screen==ACTIVITY&&pane!=null)pane.filterHistory(activityEntries(true));
    }

    void updateActivityFilter(){
        cycle.removeCallbacks(activitySearchJob);
        appliedQuery=query;
        activityScroll=new WalletPane.ActivityPosition(0,0);
        render();
        if(pane!=null)pane.restoreActivity(activityScroll);
    }

    @Override public void loadHistory(){
        if(screen!=ACTIVITY||!walletOpen()||busy||loadingOlder||!moreHistory())return;
        var history=view.optJSONObject("history");
        String cursor=history.optString("cursor"),tip=history.optString("tip");
        long scope=version;
        loadingOlder=true;olderFailed=false;
        if(pane!=null)pane.updateHistory(activityEntries(true));
        worker.execute(()->{
            try{
                var next=core.request(command("history","cursor",cursor,"tip",tip),new byte[0]);
                runOnUiThread(()->{
                    if(stale(scope))return;
                    loadingOlder=false;
                    var current=view.optJSONObject("history");
                    if(current!=null&&ActivityPagination.samePosition(tip,cursor,current.optString("tip"),current.optString("cursor"))){
                        if(ActivityPagination.advances(tip,cursor,next.optString("tip"),next.optString("cursor"))&&
                            next.optJSONArray("entries")!=null){
                            var rows=current.optJSONArray("entries");
                            var page=next.optJSONArray("entries");
                            if(rows!=null){
                                var known=new java.util.HashSet<String>();
                                for(int i=0;i<rows.length();i++){
                                    var row=rows.optJSONObject(i);
                                    if(row!=null)known.add(row.optString("txid"));
                                }
                                var added=new org.json.JSONArray();
                                for(int i=0;i<page.length();i++){
                                    var row=page.optJSONObject(i);
                                    if(row!=null&&row.optLong("confirmations")>0&&known.add(row.optString("txid"))){
                                        rows.put(row);added.put(row);
                                    }
                                }
                                put(current,"cursor",next.opt("cursor"));pagedHistory=true;
                                if(parsedHistory==current){
                                    var expanded=new ArrayList<>(parsedActivity);
                                    expanded.addAll(WalletPane.parseActivityRows(added));
                                    parsedActivity=List.copyOf(expanded);
                                }
                            }
                        }else olderFailed=true;
                    }
                    if(screen==ACTIVITY&&pane!=null)pane.updateHistory(activityEntries(true));
                });
            }catch(Exception error){runOnUiThread(()->{
                if(stale(scope))return;
                loadingOlder=false;olderFailed=true;
                if(screen==ACTIVITY&&pane!=null)pane.updateHistory(activityEntries(true));
                if("tip-changed-retry".equals(error.getMessage()))requestStatus(false);
            });}
        });
    }


    void recipients(){
        var rows=profile.optJSONArray("recipients");
        var options=new java.util.ArrayList<String>();
        String address=recipient.trim();
        String current="";
        if(rows!=null)for(int i=0;i<rows.length();i++){
            JSONObject row=rows.optJSONObject(i);
            String value=row.optString("address");
            String name=row.optString("name");
            if(value.equals(address))current=name;
            options.add(name+" · …"+value.substring(Math.max(0,value.length()-8)));
        }
        int count=options.size();
        boolean saved=!current.isEmpty();
        String name=current;
        if(!address.isEmpty())options.add(saved?"Rename this recipient":"Save this address");
        if(saved)options.add("Remove this recipient");
        if(options.isEmpty()){confirm("Enter an address to save a recipient.");return;}
        choice("Recipients",options,index->{
            if(index<count){
                recipient=rows.optJSONObject(index).optString("address");
                editFeeDraft();
                render();
            }else if(index==count){
                var prompt=new WalletDialog(this,ink,saved?"Rename recipient":"Save recipient","");
                var field=ink.field("Name","Up to 48 characters",InputType.TYPE_CLASS_TEXT);
                field.setSingleLine(true);
                field.setText(name);
                ink.add(prompt.content,field,8);
                prompt.action("Save",true,()->{
                    String next=field.getText().toString().trim();
                    if(next.isEmpty()){field.setError("Enter a name.");return;}
                    closeDialog();
                    call(this::updateRecipients,saved?"rename-recipient":"save-recipient","address",address,"name",next);
                });
                prompt.action("Cancel",false,this::closeDialog);
                showDialog(prompt,field);
            }else call(this::updateRecipients,"remove-recipient","address",address);
        });
    }

    private void updateRecipients(JSONObject result){
        try{profile.put("recipients",result.getJSONArray("recipients"));}
        catch(org.json.JSONException invalid){showFeedback("Refresh the wallet to see saved recipients.",WalletPane.NoticeTone.ERROR);return;}
        confirm("Recipients updated");
    }

    private void showTransaction(String id){
        var history=view.optJSONObject("history");
        var rows=history==null?null:history.optJSONArray("entries");
        if(rows!=null)for(int i=0;i<rows.length();i++){
            var row=rows.optJSONObject(i);
            if(row!=null&&id.equals(row.optString("txid"))){
                selected=row;
                navigate(TRANSACTION);
                if(!row.optBoolean("coinbase")){
                    call(result->{
                        if(selected!=row||screen!=TRANSACTION)return;
                        try{row.put("sender",result.optString("sender","Unavailable"));}
                        catch(org.json.JSONException invalid){return;}
                        render();
                    },"transaction-sender","txid",id,"height",row.optLong("height"));
                }
                return;
            }
        }
    }

    void copy(String value,String label){getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("CAIRN",value));confirm(label);}
    void share(String value){
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT,value),"Share address"));
    }

    void confirm(String message){
        showFeedback(message,WalletPane.NoticeTone.SUCCESS);
    }

    private void showFeedback(String message,WalletPane.NoticeTone tone){
        if(isFinishing()||isDestroyed())return;
        cycle.removeCallbacks(clearFeedbackJob);
        feedback=message;
        feedbackTone=tone;
        if(dialog!=null&&dialog.window.isShowing())dialog.notice(message,tone);
        else if(pane!=null)pane.notice(message,tone);
        cycle.postDelayed(clearFeedbackJob,tone==WalletPane.NoticeTone.ERROR?6000:3500);
    }

    private void clearFeedback(){
        cycle.removeCallbacks(clearFeedbackJob);
        feedback="";
        if(dialog!=null)dialog.clearNotice();
        if(pane!=null)pane.clearNotice();
    }

    private void failure(Exception error){
        busy=false;nativeUnlocked=profile.optBoolean("hasWallet")&&!isLocked();
        if(screen==CONNECT_NODE)nodeTrustReview="node-trust-confirmation".equals(error.getMessage());
        problem=message(error.getMessage());
        lastProblem="";
        if(dialog!=null&&dialog.unlockStatus!=null){
            dialog.unlockStatus.setText("");
            showFeedback(problem,WalletPane.NoticeTone.ERROR);
            dialog.window.setCancelable(true);
            dialog.window.setCanceledOnTouchOutside(true);
            return;
        }
        render();
    }

    static String message(String reason){
        return switch(reason==null?"":reason){
            case "password-length-12-to-1024"->"Use a password between 12 and 1,024 bytes.";
            case "sender-unavailable"->"Sender details are unavailable from this node.";
            case "recipient-already-saved"->"This address is already saved. Rename it instead.";
            case "payment-recipients"->"Use a different address and a fixed positive amount for each recipient.";
            case "name-length-or-character"->"Use 1 to 48 characters without control characters.";
            case "wallet-authentication-failed"->"That password didn’t unlock this wallet.";
            case "wallet-authentication"->"That password didn’t unlock this wallet or identity.";
            case "wallet-file-missing"->"Put the encrypted wallet in your wallet directory or restore a backup.";
            case "wallet-directory-path"->"Choose an absolute wallet directory.";
            case "wallet-directory-unreadable"->"Cairn couldn’t read the wallet directory. Check access or choose another folder.";
            case "wallet-directory-unwritable"->"Cairn couldn’t write to the wallet directory. Check permissions or choose another folder.";
            case "wallet-storage-full"->"There’s no space to save the wallet. Free up some storage and try again.";
            case "wallet-save-conflict"->"Cairn kept the existing file. Tap Continue to try saving again.";
            case "wallet-save-failed"->"Cairn couldn’t save the wallet. Try the default wallet folder in Settings.";
            case "wallet-password-length","wallet-password-size"->"Enter a wallet password of up to 1,024 bytes.";
            case "wallet-already-listed"->"A wallet with this address is already in your wallet directory.";
            case "wallet-saved-registration-failed"->"The encrypted wallet was saved. Reopen Choose wallet to find it before trying again.";
            case "wallet-directory-unavailable"->"Check access to your wallet directory in Settings.";
            case "wallet-list-limit","wallet-directory-limit"->"The wallet directory is too large. Choose a folder with fewer files.";
            case "wallet-file-changed"->"The wallet file changed. Reopen Choose wallet and confirm the current entry.";
            case "wallet-delete-duplicate"->"More than one copy of this wallet is in the folder. Move backups to another folder before deleting.";
            case "wallet-delete-filesystem"->"Cairn couldn’t delete the wallet file. Check folder permissions and close apps using it.";
            case "wallet-delete-recovery-required"->"A deletion was interrupted. Inspect the .cairn-delete- folder in your wallet directory before retrying.";
            case "wallet-size"->"Choose an encrypted Cairn wallet file smaller than 4 KiB.";
            case "wallet-backup-write"->"The backup couldn’t be saved. Choose a writable destination and try again.";
            case "phone-route-unreachable"->"Your phone has no network route to this address. Check that it can reach the computer on your network.";
            case "phone-port-refused"->"The address refused the wallet connection. Check that the node is running and the wallet port is open.";
            case "phone-resolve"->"The node address couldn’t be found. Check its hostname or enter its IP address.";
            case "phone-connect","phone-connect-timeout","phone-timeout","rpc-connect","rpc-timeout"->"The node did not respond. Check its address and wallet port, then try again.";
            case "rpc-profile-not-running"->"Start the node, then select Reconnect.";
            case "android-local-permission"->"Allow local network access to connect to your Wi-Fi node. You can also grant it in Android Settings.";
            case "phone-connection-upgrade"->"Add the node again by entering its address.";
            case "phone-identity"->"Node identity could not be verified. Check the hostname or enter the fingerprint supplied by the node operator.";
            case "phone-fingerprint","node-fingerprint"->"Enter the 128-character node identity fingerprint from the node operator.";
            case "connection-identity-locked"->"Create or unlock your connection identity first.";
            case "wallet-scan-incomplete"->"Wait for the wallet to verify and scan the chain.";
            case "connection-pin","node-identity","identity-pin"->"The node identity did not match. Verify the fingerprint with the operator.";
            case "connection-denied","identity-denied"->"Ask the node operator to authorize your wallet connection identity.";
            case "input-limit-or-insufficient-funds"->"The largest 256 spendable inputs cannot cover this amount and fee.";
            case "node-trust-confirmation"->"Review the node’s identity before connecting.";
            case "node-trust-review-expired"->"The identity review expired or the connection changed. Try again.";
            case "connection-network","connection-genesis"->"This address belongs to a different Cairn network.";
            case "connection-server-pin"->"The node key changed. Cairn kept the saved identity.";
            case "connection-service-unavailable"->"The node does not offer wallet sync.";
            case "connection-address-version"->"This node needs an update for address-only connections.";
            case "node-trust-selection"->"The saved node changed. Review its connection details again.";
            case "node-connection-record"->"Enter the node’s current connection details.";
            case "connection-code-type","connection-code-size","connection-code-format","connection-code-details"->"This QR is not a supported Cairn node connection code.";
            case "phone-protocol"->"This address does not serve the current Cairn wallet protocol.";
            case "phone-network","address-network","node-network","rpc-network-version"->"Choose the network that matches this address or node.";
            case "amount-precision","amount-range"->"Enter a positive amount with no more than eight decimal places.";
            case "payment-review-expired","payment-review-changed"->"Return to your payment and review it again.";
            case "payment-limit"->"This wallet has 128 unresolved payments. Check Activity before sending again.";
            case "payment-storage"->"The saved payments could not be checked. Review the wallet storage.";
            case "payment-in-progress"->"Another payment is being processed. Try again shortly.";
            case "fee-rate-format","fee-rate-range"->"Enter 0.00000001 to 1 CRN per kB with up to eight decimal places.";
            case "fee-rate-below-policy"->"This fee is below the connected node’s relay minimum.";
            case "qr-empty","qr-image","qr-payload","qr-size"->"Choose a readable QR image under 2,048 pixels on both sides.";
            default->"Cairn couldn’t finish this action. Check the wallet and network, then retry.";
        };
    }

    private static void put(JSONObject object,String key,Object value){
        try{object.put(key,value);}catch(JSONException impossible){throw new IllegalStateException("wallet UI state",impossible);}
    }
    String theme(){return getPreferences(MODE_PRIVATE).getString("appearance","system");}
    private static int themeMode(String theme){
        return "dark".equals(theme)?AppCompatDelegate.MODE_NIGHT_YES:"light".equals(theme)?AppCompatDelegate.MODE_NIGHT_NO:AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM;
    }
    void theme(String next){
        if(next.equals(theme()))return;
        getPreferences(MODE_PRIVATE).edit().putString("appearance",next).apply();
        getDelegate().setLocalNightMode(themeMode(next));
        render();
    }
    String networkTitle(){return networkTitle(network);}
    static String networkTitle(String network){return switch(network){case "mainnet"->"Mainnet";case "regtest"->"Regtest";default->"Testnet";};}
    String funds(){return number(view.optJSONObject("balance"),"spendable");}
    private static String number(JSONObject data,String key){return data==null?"":data.optString(key);}
    static String elapsed(long time){
        if(time<=0)return "No successful contact";
        long minutes=Math.max(0,(System.currentTimeMillis()-time)/60_000);
        return minutes==0?"Just now":minutes+" min ago";
    }

    private static String connectionLabel(String state){
        return switch(state){
            case "connected"->"Connected";
            case "disconnected"->"Connection lost";
            case "retrying"->"Reconnecting";
            default->"Node not configured";
        };
    }

    private String activeNodeName(){
        var nodes=profile.optJSONArray("nodes");
        boolean fallback=node.optBoolean("usingFallback");
        String connected=node.optString("endpoint");
        if(nodes!=null)for(int i=0;i<nodes.length();i++){
            var candidate=nodes.optJSONObject(i);
            if(candidate==null)continue;
            if(fallback&&candidate.optString("endpoint").equals(connected))
                return candidate.optString("name")+" · Backup";
            if(!fallback&&candidate.optBoolean("active"))return candidate.optString("name");
        }
        if(fallback)return connected+" · Backup";
        return "No active node";
    }

    private static String heightLabel(JSONObject chain){
        return chain==null?"—":"Height "+heightLabelValue(chain.optLong("height"));
    }

    private static String heightLabelValue(long height){return String.format(Locale.US,"%,d",height);}

    private boolean balanceCached(){
        return refreshed&&(showingSnapshot||!node.optString("state").equals("connected"));
    }

    private String balanceFreshness(){
        if(!refreshed)return requestingRefresh?"Loading wallet data":"Balance unavailable";
        if(balanceCached()){
            String height=view.has("height")?" · "+heightLabel(view):"";
            return "Cached balance"+height+" · "+elapsed(refreshedAt);
        }
        String phase=WalletPane.syncPhase(node);
        if(!phase.isEmpty()&&!phase.equals("caught-up"))return "Local chain balance · "+WalletPane.syncLabel(phase);
        return "Updated "+elapsed(refreshedAt);
    }

    private String syncDetails(){
        String state=node.optString("state");
        if(state.equals("disconnected")||state.equals("retrying"))
            return connectionLabel(state)+"\nWaiting for a connection to refresh synchronization.";
        if(profile.optString("mode").equals("authorized")&&isLocked())
            return "Unlock the wallet to sync through this authorized connection.\n"+heightLabel(node.optJSONObject("chain"));
        return syncProgress()+(WalletSyncService.running()?"\nContinuous background sync is on.":"");
    }

    private String syncProgress(){
        if(node.optString("problem").equals("wallet-fallback-behind"))
            return "The backup node is behind. Waiting for it to catch up.";
        var chain=node.optJSONObject("chain");
        var sync=chain==null?null:chain.optJSONObject("sync");
        var walletSync=node.optJSONObject("walletSync");
        if(walletSync!=null){
            if(walletSync.optString("problem").equals("wallet-checkpoint-locked"))
                return "Node chain · "+heightLabel(chain)+"\nUnlock to resume from the encrypted checkpoint.";
            String progress=scanHeights(walletSync.optLong("verifiedHeight"),walletSync.optLong("scannedHeight"));
            if(!walletSync.isNull("previousVerifiedHeight"))
                progress+="\nPreviously verified height · "+heightLabelValue(walletSync.optLong("previousVerifiedHeight"));
            if(walletSync.optString("problem").equals("wallet-filter-quorum-unavailable"))
                progress+="\nWaiting for a second wallet-sync node";
            if(walletSync.optString("problem").equals("wallet-node-behind"))
                progress+="\nWaiting for a node with the previously verified chain work. Payments are paused.";
            if(walletSync.optString("problem").equals("wallet-history-pruned"))
                progress+="\nA historical block was pruned. Add an archival wallet-sync node to continue.";
            if(walletSync.optString("problem").equals("wallet-filter-scan-unavailable"))
                progress+="\nWaiting for the node to provide the missing filters or blocks.";
            if(walletSync.optInt("backgroundTotal")>0)
                progress+="\nOther wallets synced · "+walletSync.optInt("backgroundSynced")+" / "+walletSync.optInt("backgroundTotal");
            return "Node chain · "+heightLabel(chain)+"\n"+progress;
        }
        if(sync==null)return "Synchronization information is unavailable from this node.\n"+heightLabel(chain);
        String detail=WalletPane.syncLabel(sync.optString("phase"))+"\n"+heightLabel(chain)+
            " · "+sync.optInt("peers")+" connected peers";
        if(sync.optInt("pendingBlocks")>0)detail+="\nBlocks requested · "+sync.optInt("pendingBlocks");
        if(sync.optLong("lastProgress")>0)detail+="\nLast chain progress · "+elapsed(java.util.concurrent.TimeUnit.SECONDS.toMillis(sync.optLong("lastProgress")));
        if(sync.optString("phase").equals("caught-up"))detail+="\nConnected peers offered no further blocks.";
        return detail;
    }

    static String scanHeights(long verified,long scanned){
        return "Wallet verified height · "+heightLabelValue(verified)+
            "\nWallet scanned height · "+heightLabelValue(scanned);
    }

    void render(){
        if(isFinishing()||isDestroyed())return;
        stopCamera();
        boolean dark=(getResources().getConfiguration().uiMode&Configuration.UI_MODE_NIGHT_MASK)==Configuration.UI_MODE_NIGHT_YES;
        if(!theme().equals("system"))dark=theme().equals("dark");
        JSONObject funds=view.optJSONObject("balance");
        String state=node.optString("state");
        String connection=connectionLabel(state);
        JSONObject chain=node.optJSONObject("chain");
        var entries=pageShowsActivity()?activityEntries(screen==ACTIVITY):List.<WalletPane.Entry>of();
        var account=new WalletPane.Account(profile.optString("name","CAIRN Wallet"),networkTitle(),activeNodeName(),heightLabel(chain),
            elapsed(node.optLong("lastContact")*1000),connection,number(funds,"spendable"),number(funds,"confirmed"),number(funds,"unconfirmed"),number(funds,"immature"),number(funds,"reserved"),
            balanceFreshness(),balanceCached(),
            entries,review.optString("amount"),review.optString("fee"),review.optString("total"),review.optString("address"),problem);
        if(ink==null||ink.dark!=dark)ink=new Ink(this,dark);
        feeCaption=null;maximumCaption=null;feeButton=null;
        var page=screen==LOCKED?unlockBackground:screen;
        var historyPosition=pane!=null&&page==ACTIVITY&&renderedPage==ACTIVITY?pane.activityPosition():null;
        int scrollPosition=pane!=null&&page==renderedPage&&network.equals(renderedNetwork)
            ?pane.scrollPosition():0;
        controls.clearNodeStatusView();
        pane=new WalletPane(this,ink,account,this,hidden,busy,0);
        setContentView(pane.build(page));
        pane.setWalletEndpoint(!profile.isNull("endpoint"));
        refreshVisibleStatus(false);
        renderedPage=page;
        renderedNetwork=network;
        pane.restoreScrollPosition(scrollPosition);
        if(historyPosition!=null)pane.restoreActivity(historyPosition);
        if(dialog!=null&&dialog.privacyBackdrop)dialog.protectBackdrop();
        if(!problem.isEmpty()&&!problem.equals(lastProblem))showFeedback(problem,WalletPane.NoticeTone.ERROR);
        else if(!feedback.isEmpty())pane.notice(feedback,feedbackTone);
        lastProblem=problem;
    }

    @Override public void mount(WalletPane.Screen page,WalletPane pane,LinearLayout body){controls.mount(page,pane,body);}

    @Override public void action(String operation){
        if(operation.startsWith("transaction:")){showTransaction(operation.substring(12));return;}
        switch(operation){
            case "visibility"->{hidden=!hidden;getPreferences(MODE_PRIVATE).edit().putBoolean("balances-hidden",hidden).apply();render();}
            case "copy-recipient"->copy(review.optString("address"),"Address copied");
            case "network-picker"->choice("Choose network",List.of("Mainnet","Testnet","Regtest"),index->{
                    String next=new String[]{"mainnet","testnet","regtest"}[index];
                    if(!busy&&!network.equals(next))requestNetwork(next);
                });
            case "wallet-picker"->walletPicker();
            case "transfer-activity"->{
                var prompt=new WalletDialog(this,ink,"Transfer activity",WalletPane.transferBreakdown(node));
                prompt.action("Close",false,this::closeDialog);
                showDialog(prompt,null);
            }
            case "sync-details"->{
                var prompt=new WalletDialog(this,ink,"Chain synchronization",syncDetails());
                prompt.action("Close",false,this::closeDialog);
                showDialog(prompt,null);
                syncDialog=prompt;
                requestStatus(false);
            }
            case "SCANNER"->startScan();
            default->{try{navigate(WalletPane.Screen.valueOf(operation));}catch(IllegalArgumentException ignored){}}
        }
    }

    private boolean pickerOpen;

    void dismissWalletPicker(){if(pickerOpen)closeDialog();}

    private void walletPicker(){
        if(busy)return;
        var prompt=new WalletDialog(this,ink,"Choose wallet","");
        controls.walletRows(ink,prompt.content);
        prompt.action("Create wallet",false,()->{closeDialog();setup("create-wallet");});
        prompt.action("Restore wallet",false,()->{closeDialog();setup("restore-wallet");});
        prompt.action("Close",false,this::closeDialog);
        showDialog(prompt,null);
        pickerOpen=true;
    }
}
