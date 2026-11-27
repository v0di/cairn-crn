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
    private final Handler cycle=new Handler(Looper.getMainLooper());
    private final Controls controls=new Controls(this);
    private RustBridge core;
    private WalletPane pane;
    private Ink ink;
    private WalletDialog dialog;
    private QrReader camera;
    private long version;
    private boolean foreground, refreshed, showingSnapshot, requestingRefresh, nativeUnlocked;
    private ActivityResultLauncher<String[]> chooseWallet, imageFile;
    private ActivityResultLauncher<String> saveWallet, cameraAccess, localNetworkAccess;
    private byte[] pendingBackup;
    private String feedback="";
    private long refreshedAt;
    private long fileContext=-1;
    private ImagePick imagePick;
    private String recipientAfterUnlock="";
    private Runnable localNetworkRetry,localNetworkResume;

    private long localNetworkScope;

    private record ImagePick(long scope,boolean pairing,boolean needsUnlock) {}

    JSONObject profile=new JSONObject(),node=new JSONObject(),view=new JSONObject(),review=new JSONObject();
    JSONObject outcome=new JSONObject(),inspected=new JSONObject(),selected=new JSONObject();
    WalletPane.Screen screen=HOME;
    private WalletPane.Screen unlockBackground=HOME;
    private WalletPane.Screen setupReturn=HOME;
    String network="testnet",problem="",setupMode="",walletName="",imported="",nodeName="",invitation="";
    String recipient="",amount="",scanned="",query="";
    boolean busy,hidden,loadingProfile,storageFailed,pairingScan;
    int historyMode;
    private int activityScroll;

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
        cameraAccess=registerForActivityResult(new ActivityResultContracts.RequestPermission(),granted->{
            if(screen==SCANNER){if(!granted)problem="Allow camera access in Settings, open a QR image, or paste the code.";render();}
        });
        localNetworkAccess=registerForActivityResult(new ActivityResultContracts.RequestPermission(),granted->{
            Runnable retry=localNetworkRetry;
            localNetworkRetry=null;
            if(stale(localNetworkScope))return;
            if(granted){
                if(retry!=null){if(foreground)retry.run();else localNetworkResume=retry;}
            }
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
        Runnable resume=localNetworkResume;
        localNetworkResume=null;
        if(resume!=null&&!stale(localNetworkScope))resume.run();
        requestStatus(false);
        cycle.removeCallbacks(refreshTimer);cycle.postDelayed(refreshTimer,7000);
    }

    private final Runnable refreshTimer=new Runnable(){
        @Override public void run(){if(!foreground)return;if(screen==HOME||screen==ACTIVITY||screen==NETWORK)requestStatus(false);cycle.postDelayed(this,7000);}
    };

    @Override protected void onStop(){
        super.onStop();foreground=false;cycle.removeCallbacks(refreshTimer);closeDialog();stopCamera();
        if(profile.optBoolean("hasWallet")&&(nativeUnlocked || !isLocked()))lock();
    }

    @Override protected void onDestroy(){
        closeDialog();stopCamera();cycle.removeCallbacksAndMessages(null);
        if(pendingBackup!=null)Arrays.fill(pendingBackup,(byte)0);
        super.onDestroy();
        worker.execute(()->{if(core!=null)core.close();});worker.shutdown();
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

    void openNetwork(String next){openNetwork(next,false);}

    private void openNetwork(String next,boolean paired) {
        WalletPane.Screen destination=switch(screen){
            case ACTIVITY,WALLETS,NETWORK,SETTINGS->screen;
            case PAIR_NODE->NETWORK;
            default->HOME;
        };
        long scope=++version;
        closeDialog();stopCamera();wipePrivate();
        profile=new JSONObject();node=new JSONObject();network=next;screen=destination;
        nativeUnlocked=false;storageFailed=false;loadingProfile=true;busy=true;problem="";
        render();
        worker.execute(()->{
            try{
                if(core!=null)core.close();
                core=new RustBridge(getNoBackupFilesDir().getAbsolutePath(),next);
                JSONObject loaded=core.request(command("workspace"),new byte[0]);
                runOnUiThread(()->{
                    if(stale(scope))return;
                    busy=false;loadingProfile=false;adopt(loaded,destination);
                    if(paired)confirm("Node paired");
                });
            }catch(Exception error){runOnUiThread(()->{if(!stale(scope)){loadingProfile=false;storageFailed=true;failure(error);}});}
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
            }catch(Exception error){runOnUiThread(()->{if(!stale(scope))failure(error);});}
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
        var snapshot=state.optJSONObject("cachedView");
        state.remove("cachedView");
        if(snapshot!=null){
            view=snapshot;refreshed=true;showingSnapshot=true;
            refreshedAt=snapshot.optLong("cachedAt")*1000;
        }
        profile=state;screen=unlockBackground;
        if(recipientAfterUnlock.isEmpty())render();
        else{recipient=recipientAfterUnlock;recipientAfterUnlock="";navigate(SEND);}
        requestStatus(false);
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

    private void renderStatus(){
        boolean keepPosition=pane!=null&&(screen==HOME||screen==NETWORK||screen==ACTIVITY);
        int position=keepPosition?pane.scrollPosition():0;
        render();
        if(keepPosition)pane.restoreScrollPosition(position);
    }

    void requestStatus(boolean reconnect){
        if(busy||requestingRefresh||loadingProfile||storageFailed||!foreground)return;
        if(needsLocalNetworkPermission()&&localEndpoint(profile.optString("endpoint"))){
            if(reconnect)allowLocalNetwork(()->requestStatus(true));
            else if(!node.optString("problem").equals("android-local-permission")){
                put(node,"state","disconnected");put(node,"problem","android-local-permission");
                if(screen==HOME||screen==NETWORK)renderStatus();
            }
            return;
        }
        long scope=version;
        boolean walletOpen=!isLocked()&&profile.optBoolean("hasWallet");
        requestingRefresh=true;
        worker.execute(()->{
            try{
                JSONObject status=core.request(command(reconnect?"reconnect":"node-status"),new byte[0]);
                JSONObject latestData=null;
                if(walletOpen&&status.optString("state").equals("connected")){
                    try{latestData=core.request(command("wallet-view","history",true),new byte[0]);}
                    catch(Exception ignored){/* The authenticated node status is still available. */}
                }
                JSONObject data=latestData;
                runOnUiThread(()->{
                    if(stale(scope))return;
                    if(status.optString("state").equals("disconnected")){
                        if(!status.has("chain")&&node.has("chain"))put(status,"chain",node.opt("chain"));
                        if(status.optLong("lastContact")==0&&node.optLong("lastContact")!=0)
                            put(status,"lastContact",node.optLong("lastContact"));
                    }
                    String state=reportedNodeState(node.optString("state"),status.optString("state"),status.optString("problem"),reconnect);
                    put(status,"state",state);
                    requestingRefresh=false;node=status;
                    if(data!=null){
                        JSONObject latest=data.optJSONObject("history"),prior=view.optJSONObject("history");
                        if(!showingSnapshot&&latest!=null&&prior!=null&&latest.optString("tip").equals(prior.optString("tip"))&&
                            latest.optJSONArray("entries")!=null&&prior.optJSONArray("entries")!=null&&prior.optJSONArray("entries").length()>latest.optJSONArray("entries").length())put(data,"history",prior);
                        view=data;refreshed=true;showingSnapshot=false;refreshedAt=System.currentTimeMillis();
                    }
                    if(!busy&&(screen==HOME||screen==NETWORK||screen==ACTIVITY&&!(getCurrentFocus() instanceof EditText)))renderStatus();
                });
            }catch(Exception error){runOnUiThread(()->{
                if(stale(scope))return;
                requestingRefresh=false;put(node,"state","disconnected");
                if(!busy&&(screen==HOME||screen==ACTIVITY||screen==NETWORK))renderStatus();
            });}
        });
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
        wipePrivate();profile=next;nativeUnlocked=!isLocked()&&hasWallet();
        screen=walletDestination(destination,hasWallet(),isLocked());
        render();requestStatus(false);
    }

    private void clearSetup(){
        setupMode="";imported="";walletName="";fileContext=-1;
    }

    private void wipePrivate(){
        historyMode=0;
        view=new JSONObject();review=new JSONObject();outcome=new JSONObject();selected=new JSONObject();
        inspected=new JSONObject();invitation="";scanned="";recipient="";amount="";query="";
        imagePick=null;recipientAfterUnlock="";localNetworkRetry=null;localNetworkResume=null;
        activityScroll=0;
        clearSetup();feedback="";refreshed=false;showingSnapshot=false;requestingRefresh=false;
    }

    void lockFromMenu(){
        lock();
        if(foreground&&hasWallet())showLockedPrompt();
    }

    void lock(){
        if(!profile.optBoolean("hasWallet"))return;
        closeDialog();stopCamera();++version;
        profile.remove("address");profile.remove("uncertain");put(profile,"locked",true);
        wipePrivate();busy=false;nativeUnlocked=false;problem="";
        screen=switch(screen){
            case HOME,ACTIVITY,WALLETS,NETWORK,SETTINGS,LOCKED->screen;
            case SCANNER->pairingScan?NETWORK:LOCKED;
            default->HOME;
        };
        render();
        worker.execute(()->{try{if(core!=null)core.request(command("lock"),new byte[0]);}catch(Exception ignored){}});
    }

    void navigate(WalletPane.Screen next){
        if(busy)return;
        problem="";
        next=walletDestination(next,hasWallet(),isLocked());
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
        if((next==HOME||next==ACTIVITY||next==WALLETS||next==NETWORK||next==SETTINGS)&&next!=screen){
            invitation="";inspected=new JSONObject();
            if(screen==REVIEW||screen==AUTHORIZE){
                final var destination=next;
                review=new JSONObject();
                call(ignored->{screen=destination;if(screen==HOME||screen==NETWORK)requestStatus(false);},"cancel");
                return;
            }
        }
        if(next==SEND){
            if(!profile.isNull("uncertain")){
                outcome=new JSONObject();
                put(outcome,"txid",profile.optString("uncertain"));put(outcome,"uncertain",true);
                screen=RESULT;render();return;
            }
            if(screen==REVIEW||screen==AUTHORIZE){
                review=new JSONObject();call(ignored->{screen=SEND;},"cancel");return;
            }
        }
        if(screen==ACTIVITY&&next!=ACTIVITY&&pane!=null)activityScroll=pane.scrollPosition();
        screen=next;render();
        if(next==ACTIVITY&&pane!=null)pane.restoreScrollPosition(activityScroll);
        if(next==NETWORK||next==HOME)requestStatus(false);
    }

    private void back(){
        switch(screen){
            case REVIEW->navigate(SEND);case AUTHORIZE->navigate(REVIEW);case TRANSACTION->navigate(ACTIVITY);
            case SCANNER->navigate(pairingScan?NETWORK:SEND);case PAIR_NODE->navigate(NETWORK);
            case SETUP->cancelSetup();default->navigate(HOME);
        }
    }

    void setup(String operation){
        if(busy||storageFailed)return;
        if(screen!=SETUP)setupReturn=screen;
        clearSetup();
        setupMode=operation;screen=SETUP;problem="";render();
    }

    void cancelSetup(){navigate(setupReturn);}
    void finishSetup(EditText password){
        if(busy)return;
        if(walletName.trim().isEmpty()){problem="Enter a wallet name.";render();return;}
        if(setupMode.equals("restore-wallet")&&imported.isEmpty()){problem="Choose an encrypted wallet file.";render();return;}
        String op=setupMode;
        JSONObject request=op.equals("restore-wallet")?command(op,"name",walletName.trim(),"envelope",imported):command(op,"name",walletName.trim());
        work(request,takeSecret(password),next->{adopt(next,HOME);confirm(op.equals("restore-wallet")?"Wallet restored":"Wallet created");});
    }

    void chooseBackup(){
        if(nativeUnlocked){
            String savedName=walletName;
            lock();
            setupMode="restore-wallet";walletName=savedName;screen=SETUP;render();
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
        ++version;wipePrivate();profile.remove("address");put(profile,"locked",true);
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
            if(!stale(scope))call(next->{profile=next;confirm("Name saved");},wallet?"rename-wallet":"rename-node","id",row.optString("id"),"name",name);
        };
        field.setOnEditorActionListener((view,id,event)->{if(id!=EditorInfo.IME_ACTION_DONE)return false;save.run();return true;});
        prompt.action("Save",true,save);
        prompt.action("Cancel",false,this::closeDialog);
        showDialog(prompt,field);
    }

    void removeWallet(JSONObject row){
        askPassword("Remove "+row.optString("name"),"The encrypted wallet file stays on this device. Keep its backup and password.",password->
            work(command("remove-wallet","id",row.optString("id")),password,next->{adopt(next,WALLETS);confirm("Wallet removed from list");}));
    }

    private void askPassword(String title,String description,Consumer<byte[]> authorized){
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
        input.setOnEditorActionListener((view,id,event)->{if(id!=EditorInfo.IME_ACTION_GO)return false;submit.run();return true;});
        prompt.action("Continue",true,submit);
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
                dialog=null;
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
        WalletDialog current=dialog;
        dialog=null;
        current.clearBackdrop();
        current.window.dismiss();
        if(current.unlockStatus!=null&&screen==LOCKED)screen=unlockBackground;
    }

    private void choice(String title,List<String> names,IntConsumer selected){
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

    void backup(){
        askPassword("Export encrypted backup","You will need this password to restore the backup.",password->
            work(command("backup"),password,next->{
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
        call(next->{
            if(operation.equals("test-node"))confirm("Saved node verified");
            else{adoptNode(next);}
        },operation,"id",row.optString("id"));
    }

    private void reviewNode(String code){
        if(busy)return;
        inspected=new JSONObject();nodeName="";
        if(code.length()>2400){
            invitation="";screen=PAIR_NODE;problem=message("phone-invitation-size");render();return;
        }
        invitation=code.trim();
        screen=PAIR_NODE;
        call(next->{inspected=next;},"preview-invitation","invitation",invitation);
    }

    void pastePairing(){
        if(busy)return;
        var clip=getSystemService(ClipboardManager.class).getPrimaryClip();
        if(clip==null||clip.getItemCount()==0||clip.getItemAt(0).getText()==null){
            problem="Copy a pairing invitation from Cairn, then tap Paste invitation.";render();return;
        }
        reviewNode(clip.getItemAt(0).getText().toString());
    }

    void pairNode(){
        if(busy||invitation.isEmpty()||!inspected.has("fingerprint"))return;
        if(needsLocalNetworkPermission()&&localEndpoint(inspected.optString("address"))){
            allowLocalNetwork(this::pairNode);
            return;
        }
        String name=nodeName.trim().isEmpty()?"Paired node":nodeName.trim();
        String target=inspected.optString("network");
        var request=command("pair-node","name",name,"invitation",invitation);
        workOnNetwork(target,request,new byte[0],next->{
            if(target.equals(network)){
                adoptNode(next);confirm("Node paired");
            }else{
                getPreferences(MODE_PRIVATE).edit().putString("network",target).apply();
                openNetwork(target,true);
            }
        });
    }

    private void adoptNode(JSONObject next){
        ++version;wipePrivate();profile=next;node=new JSONObject();screen=NETWORK;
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

    void startScan(boolean nodeMode){
        if(busy)return;
        if(!nodeMode&&!walletOpen()){navigate(hasWallet()?LOCKED:HOME);return;}
        pairingScan=nodeMode;scanned="";navigate(SCANNER);
        if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)askCamera();
    }
    @Override public boolean pairingScanner(){return pairingScan;}

    void openAppSettings(){
        startActivity(new Intent(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
            Uri.fromParts("package",getPackageName(),null)));
    }

    void askCamera(){cameraAccess.launch(Manifest.permission.CAMERA);}
    void chooseImage(){
        if(busy||screen!=SCANNER)return;
        boolean pairing=pairingScan;
        boolean open=profile.optBoolean("hasWallet")&&!isLocked();
        if(open)lock();
        if(pairing&&open){pairingScan=true;screen=SCANNER;render();}
        imagePick=new ImagePick(version,pairing,open&&!pairing);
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
                    }else if(screen==SCANNER&&pairingScan==pick.pairing())acceptCode(found);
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
        capture.bind(this,this,preview,this::acceptCode,()->{if(capture.canTorch())torch.setVisibility(View.VISIBLE);},
            ()->{preview.setContentDescription("Camera is unavailable. Open a QR image or paste the code.");});
    }
    private void stopCamera(){if(camera!=null){camera.close();camera=null;}}
    void torch(){if(camera!=null)camera.toggleTorch();}
    void acceptCode(String value){
        if(busy||value.isBlank())return;
        if(pairingScan)reviewNode(value);
        else call(next->{recipient=next.optString("address");review=new JSONObject();screen=SEND;},"validate-address","address",value);
    }

    void prepare(){
        call(next->{
            JSONObject funding=next.optJSONObject("funding");
            if(funding!=null){problem=funding.isNull("singlePayment")?"The available outputs cannot cover the amount and fee.":"One transaction cannot use that many outputs. Try a smaller amount.";}
            else{review=next;screen=REVIEW;}
        },"prepare","address",recipient.trim(),"amount",amount.trim());
    }
    void submitPayment(EditText password){
        if(busy||review.isNull("approval"))return;
        work(command("send","approval",review.optString("approval")),takeSecret(password),next->{outcome=next;review=new JSONObject();screen=RESULT;requestStatus(false);});
    }
    void paymentStatus(boolean retry){
        String id=outcome.optString("txid");
        call(next->{
            String state=retry?"mempool":next.optString("state");
            put(outcome,"state",state);
            if(state.equals("mempool")||state.startsWith("confirmed")){put(outcome,"uncertain",false);profile.remove("uncertain");}
        },retry?"rebroadcast":"payment-status","txid",id);
    }

    void older(){
        JSONObject history=view.optJSONObject("history");
        if(history==null||history.isNull("cursor"))return;
        call(next->put(view,"history",next),"history","cursor",history.optString("cursor"),"tip",history.optString("tip"));
    }
    private void showTransaction(String id){
        var history=view.optJSONObject("history");
        var rows=history==null?null:history.optJSONArray("entries");
        if(rows!=null)for(int i=0;i<rows.length();i++){
            var row=rows.optJSONObject(i);
            if(row!=null&&id.equals(row.optString("txid"))){selected=row;navigate(TRANSACTION);return;}
        }
    }

    void copy(String value,String label){getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("CAIRN",value));confirm(label);}
    void share(String value){
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT,value),"Share address"));
    }

    void confirm(String message){
        if(isFinishing()||isDestroyed())return;
        feedback=message;
        if(pane!=null)pane.notice(message);
        cycle.postDelayed(()->{if(feedback.equals(message)){feedback="";if(pane!=null)pane.clearNotice();}},2600);
    }

    private void failure(Exception error){
        busy=false;nativeUnlocked=profile.optBoolean("hasWallet")&&!isLocked();
        problem=message(error.getMessage());
        if(dialog!=null&&dialog.unlockStatus!=null){
            dialog.unlockStatus.setText(problem);
            dialog.window.setCancelable(true);
            dialog.window.setCanceledOnTouchOutside(true);
            return;
        }
        render();
    }

    static String message(String reason){
        return switch(reason==null?"":reason){
            case "password-length-12-to-1024"->"Use a password between 12 and 1,024 bytes.";
            case "wallet-authentication-failed"->"That password didn’t unlock this wallet.";
            case "wallet-file-missing"->"Choose the wallet’s encrypted file or restore a backup.";
            case "wallet-size"->"Choose an encrypted Cairn wallet file smaller than 4 KiB.";
            case "wallet-backup-write"->"The backup couldn’t be saved. Choose a writable destination and try again.";
            case "phone-route-unreachable"->"Your phone has no network route to this address. Check that it can reach the computer on your network.";
            case "phone-port-refused"->"The address refused the wallet connection. Start phone access on the node and scan a fresh QR.";
            case "phone-resolve"->"The node address couldn’t be found. Check its hostname or use a fresh QR.";
            case "phone-connect","phone-connect-timeout","phone-timeout","rpc-connect","rpc-timeout"->"The node did not respond. Check its address and wallet port, then try again.";
            case "phone-invitation-invalid"->"This invitation was replaced or already used. Open a fresh pairing QR on the desktop.";
            case "phone-invitation-version","phone-invitation-size"->"Use a fresh Cairn node pairing QR from the desktop app.";
            case "phone-invitation-unsupported-network"->"This invitation uses a retired or unsupported network. Open the current desktop app and create a fresh invitation.";
            case "rpc-profile-not-running"->"Start the node, then select Reconnect.";
            case "android-local-permission"->"Allow local network access to connect to your Wi-Fi node. You can also grant it in Android Settings.";
            case "phone-invitation-expired-or-clock"->"The invitation expired. Request a fresh code from the node.";
            case "phone-authentication","phone-session-expired","phone-session-expired-or-network"->"Pair again with a fresh invitation from this node.";
            case "phone-invitation-network","phone-network","address-network","node-network","rpc-network-version"->"Choose the network that matches this address or node.";
            case "amount-precision","amount-range"->"Enter a positive amount with no more than eight decimal places.";
            case "payment-review-expired","payment-review-changed"->"Return to your payment and review it again.";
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
    private static String elapsed(long time){
        if(time<=0)return "No successful contact";
        long minutes=Math.max(0,(System.currentTimeMillis()-time)/60_000);
        return minutes==0?"Just now":minutes+" min ago";
    }

    void render(){
        if(isFinishing()||isDestroyed())return;
        stopCamera();
        boolean dark=(getResources().getConfiguration().uiMode&Configuration.UI_MODE_NIGHT_MASK)==Configuration.UI_MODE_NIGHT_YES;
        if(!theme().equals("system"))dark=theme().equals("dark");
        JSONObject funds=view.optJSONObject("balance");
        String state=node.optString("state");
        String connection=switch(state){case "connected"->"Connected";case "disconnected"->"Connection lost";case "retrying"->"Reconnecting";default->"Node not configured";};
        String label="No active node";
        var nodes=profile.optJSONArray("nodes");
        if(nodes!=null)for(int i=0;i<nodes.length();i++){var candidate=nodes.optJSONObject(i);if(candidate!=null&&candidate.optBoolean("active"))label=candidate.optString("name");}
        JSONObject chain=node.optJSONObject("chain");
        var entries=new ArrayList<>(WalletPane.parseActivity(view.optJSONObject("history")));
        if(screen==ACTIVITY)entries.removeIf(entry->(historyMode!=0&&(historyMode==2)!=entry.received())||
            !query.isBlank()&&!entry.txid().toLowerCase(Locale.ROOT).contains(query.trim().toLowerCase(Locale.ROOT)));
        var account=new WalletPane.Account(profile.optString("name","CAIRN Wallet"),networkTitle(),label,
            chain==null?"—":"Height "+String.format(Locale.US,"%,d",chain.optLong("height")),
            elapsed(node.optLong("lastContact")*1000),connection,number(funds,"spendable"),number(funds,"confirmed"),number(funds,"unconfirmed"),number(funds,"immature"),number(funds,"reserved"),
            !refreshed?(requestingRefresh?"Loading wallet data":"Balance unavailable"):
                (state.equals("connected")&&!showingSnapshot?"Updated ":"Cached balance · ")+elapsed(refreshedAt),
            entries,review.optString("amount"),review.optString("fee"),review.optString("total"),review.optString("address"),problem);
        if(ink==null||ink.dark!=dark)ink=new Ink(this,dark);
        pane=new WalletPane(this,ink,account,this,hidden,busy,0);
        setContentView(pane.build(screen==LOCKED?unlockBackground:screen));
        if(dialog!=null&&dialog.privacyBackdrop)dialog.protectBackdrop();
        if(!feedback.isEmpty())pane.notice(feedback);
    }

    @Override public void mount(WalletPane.Screen page,WalletPane pane,LinearLayout body){controls.mount(page,pane,body);}

    @Override public void action(String operation){
        if(operation.startsWith("transaction:")){showTransaction(operation.substring(12));return;}
        switch(operation){
            case "visibility"->{hidden=!hidden;getPreferences(MODE_PRIVATE).edit().putBoolean("balances-hidden",hidden).apply();render();}
            case "copy-recipient"->copy(review.optString("address"),"Address copied");
            case "network-picker"->choice("Choose network",List.of("Mainnet","Testnet","Regtest"),index->{
                    String next=new String[]{"mainnet","testnet","regtest"}[index];
                    if(!busy&&!network.equals(next)){getPreferences(MODE_PRIVATE).edit().putString("network",next).apply();openNetwork(next);}
                });
            case "wallet-picker"->walletPicker();
            case "back"->back();
            case "SCANNER"->startScan(false);
            default->{try{navigate(WalletPane.Screen.valueOf(operation));}catch(IllegalArgumentException ignored){}}
        }
    }

    private void walletPicker(){
        var names=new ArrayList<String>();
        var ids=new ArrayList<String>();
        var rows=profile.optJSONArray("wallets");
        if(rows!=null)for(int i=0;i<rows.length();i++){
            JSONObject row=rows.optJSONObject(i);
            if(row!=null){names.add(row.optString("name")+(row.optBoolean("active")?" · Current wallet":""));ids.add(row.optString("id"));}
        }
        names.add("Manage wallets");names.add("Create wallet");names.add("Restore wallet");if(!isLocked())names.add("Lock wallet");
        choice("Choose wallet",names,index->{
            if(index<ids.size())selectWallet(ids.get(index));
            else switch(index-ids.size()){
                case 0->navigate(WALLETS);case 1->setup("create-wallet");case 2->setup("restore-wallet");case 3->lockFromMenu();default->{}
            }
        });
    }
}
