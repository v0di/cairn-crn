package org.cairn.wallet;

import static org.cairn.wallet.WalletPane.Screen.*;
import android.Manifest;
import android.animation.ValueAnimator;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.InputType;
import android.view.View;
import android.view.WindowManager;
import android.widget.EditText;
import android.widget.LinearLayout;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.result.ActivityResultLauncher;
import androidx.activity.result.contract.ActivityResultContracts;
import androidx.appcompat.app.AlertDialog;
import androidx.appcompat.app.AppCompatActivity;
import androidx.appcompat.app.AppCompatDelegate;
import androidx.camera.view.PreviewView;
import java.io.IOException;
import java.io.InputStream;
import java.nio.CharBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Locale;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.function.Consumer;
import org.json.JSONException;
import org.json.JSONObject;

public final class WalletActivity extends AppCompatActivity implements WalletPane.Input {
    private final ExecutorService worker=Executors.newSingleThreadExecutor();
    private final Handler cycle=new Handler(Looper.getMainLooper());
    private final Controls controls=new Controls(this);
    private RustBridge core;
    private WalletPane pane;
    private QrReader camera;
    private ValueAnimator animation;
    private long version;
    private boolean foreground, refreshed, requestingRefresh, nativeUnlocked;
    private ActivityResultLauncher<String[]> chooseWallet, imageFile;
    private ActivityResultLauncher<String> saveWallet, cameraAccess;
    private byte[] pendingBackup;
    private String feedback="";
    private long refreshedAt;
    private long fileContext;

    JSONObject profile=new JSONObject(),node=new JSONObject(),view=new JSONObject(),review=new JSONObject();
    JSONObject outcome=new JSONObject(),inspected=new JSONObject(),selected=new JSONObject(),notices=new JSONObject();
    WalletPane.Screen screen=SETUP;
    String network="testnet",problem="",setupMode="",walletName="",imported="",nodeName="",invitation="",inspectedCode="";
    String recipient="",amount="",scanned="",query="";
    boolean busy,hidden,loadingProfile,storageFailed,pairingScan;
    int historyMode;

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
        getOnBackPressedDispatcher().addCallback(this,new OnBackPressedCallback(true){
            @Override public void handleOnBackPressed(){if(screen==HOME || screen==LOCKED || screen==SETUP)finish();else back();}
        });
        openNetwork(network);
    }

    @Override protected void onResume(){
        super.onResume();foreground=true;
        if(!isLocked() && profile.optBoolean("hasWallet"))requestStatus(false);
        cycle.removeCallbacks(refreshTimer);cycle.postDelayed(refreshTimer,7000);
    }

    private final Runnable refreshTimer=new Runnable(){
        @Override public void run(){if(!foreground)return;if(screen==HOME || screen==ACTIVITY)requestStatus(false);cycle.postDelayed(this,7000);}
    };

    @Override protected void onStop(){
        super.onStop();foreground=false;cycle.removeCallbacks(refreshTimer);stopCamera();
        if(profile.optBoolean("hasWallet")&&(nativeUnlocked || !isLocked() || animation!=null))lock(false);
    }

    @Override protected void onDestroy(){
        stopAnimation();stopCamera();cycle.removeCallbacksAndMessages(null);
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

    void openNetwork(String next) {
        long scope=++version;
        stopAnimation();stopCamera();wipePrivate();
        profile=new JSONObject();node=new JSONObject();network=next;screen=SETUP;
        nativeUnlocked=false;storageFailed=false;loadingProfile=true;busy=true;problem="";
        render();
        worker.execute(()->{
            try{
                if(core!=null)core.close();
                core=new RustBridge(getNoBackupFilesDir().getAbsolutePath(),next);
                JSONObject loaded=core.request(command("workspace"),new byte[0]);
                runOnUiThread(()->{
                    if(stale(scope))return;
                    busy=false;loadingProfile=false;adopt(loaded);
                });
            }catch(Exception error){runOnUiThread(()->{if(!stale(scope)){loadingProfile=false;storageFailed=true;failure(error);}});}
        });
    }

    private boolean stale(long scope){return scope!=version||isFinishing()||isDestroyed();}

    private void work(JSONObject action,byte[] password,Consumer<JSONObject> response) {
        if(busy){Arrays.fill(password,(byte)0);return;}
        long scope=version;
        busy=true;problem="";render();
        worker.execute(()->{
            try{
                if(core==null)throw new IllegalStateException("workspace-unavailable");
                JSONObject value=core.request(action,password);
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
        if(busy || animation!=null)return;
        nativeUnlocked=true;
        work(command("unlock"),takeSecret(entry),state->{
            if(!foreground){lock(false);return;}
            if(ValueAnimator.areAnimatorsEnabled())animate(true,()->present(state));
            else present(state);
        });
    }

    private void present(JSONObject state){profile=state;screen=HOME;render();requestStatus(false);}

    void requestStatus(boolean reconnect){
        if(busy||requestingRefresh||loadingProfile||storageFailed||!foreground)return;
        long scope=version;
        boolean walletOpen=!isLocked()&&profile.optBoolean("hasWallet");
        requestingRefresh=true;
        worker.execute(()->{
            try{
                JSONObject status=core.request(command(reconnect?"reconnect":"node-status"),new byte[0]);
                JSONObject data=walletOpen&&status.optString("state").equals("connected")?
                    core.request(command("wallet-view","history",true),new byte[0]):null;
                runOnUiThread(()->{
                    if(stale(scope))return;
                    requestingRefresh=false;node=status;
                    if(data!=null){
                        JSONObject latest=data.optJSONObject("history"),prior=view.optJSONObject("history");
                        if(latest!=null&&prior!=null&&latest.optString("tip").equals(prior.optString("tip"))&&
                            latest.optJSONArray("entries")!=null&&prior.optJSONArray("entries")!=null&&prior.optJSONArray("entries").length()>latest.optJSONArray("entries").length())put(data,"history",prior);
                        view=data;refreshed=true;refreshedAt=System.currentTimeMillis();
                    }
                    if(!busy&&(screen==HOME||screen==ACTIVITY||screen==NETWORK))render();
                });
            }catch(Exception error){runOnUiThread(()->{
                if(stale(scope))return;
                requestingRefresh=false;put(node,"state","disconnected");
                if(!busy&&(screen==HOME||screen==ACTIVITY||screen==NETWORK))render();
            });}
        });
    }

    boolean isLocked(){return profile.optBoolean("locked",true);}
    private void adopt(JSONObject next){
        wipePrivate();profile=next;nativeUnlocked=!isLocked()&&next.optBoolean("hasWallet");
        screen=!next.optBoolean("hasWallet")?SETUP:isLocked()?LOCKED:HOME;
        render();requestStatus(false);
    }

    private void wipePrivate(){
        view=new JSONObject();review=new JSONObject();outcome=new JSONObject();selected=new JSONObject();notices=new JSONObject();
        inspected=new JSONObject();inspectedCode="";invitation="";scanned="";recipient="";amount="";query="";
        setupMode="";imported="";walletName="";feedback="";refreshed=false;requestingRefresh=false;
    }

    void lock(boolean moving){
        if(!profile.optBoolean("hasWallet"))return;
        stopAnimation();stopCamera();++version;
        profile.remove("address");profile.remove("uncertain");put(profile,"locked",true);
        wipePrivate();busy=false;nativeUnlocked=false;problem="";
        screen=LOCKED;render();
        worker.execute(()->{try{if(core!=null)core.request(command("lock"),new byte[0]);}catch(Exception ignored){}});
        if(moving&&ValueAnimator.areAnimatorsEnabled())animate(false,()->{});
    }

    private void stopAnimation(){if(animation!=null){animation.removeAllListeners();animation.cancel();animation=null;}}
    private void animate(boolean opening,Runnable end){
        var animator=ValueAnimator.ofFloat(opening?0:1,opening?1:0);
        animation=animator;animator.setDuration(780);
        animator.setInterpolator(new android.view.animation.LinearInterpolator());
        animator.addUpdateListener(frame->{if(pane!=null)pane.progress((float)frame.getAnimatedValue());});
        animator.addListener(new android.animation.AnimatorListenerAdapter(){
            @Override public void onAnimationEnd(android.animation.Animator value){if(animation==animator){animation=null;end.run();}}
        });
        animator.start();
    }

    void navigate(WalletPane.Screen next){
        if(busy)return;
        problem="";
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
        screen=next;render();
        if(next==NETWORK||next==HOME)requestStatus(false);
    }

    private void back(){
        switch(screen){
            case REVIEW->navigate(SEND);case AUTHORIZE->navigate(REVIEW);case TRANSACTION->navigate(ACTIVITY);
            case SCANNER->navigate(pairingScan?NETWORK:SEND);default->navigate(isLocked()?(profile.optBoolean("hasWallet")?LOCKED:SETUP):HOME);
        }
    }

    void setup(String operation){setupMode=operation;walletName="";imported="";screen=SETUP;problem="";render();}
    void finishSetup(EditText password){
        if(busy)return;
        if(walletName.trim().isEmpty()){problem="Enter a wallet name.";render();return;}
        if(setupMode.equals("restore-wallet")&&imported.isEmpty()){problem="Choose an encrypted wallet file.";render();return;}
        String op=setupMode;
        JSONObject request=op.equals("restore-wallet")?command(op,"name",walletName.trim(),"envelope",imported):command(op,"name",walletName.trim());
        work(request,takeSecret(password),next->{imported="";adopt(next);confirm(op.equals("restore-wallet")?"Wallet restored":"Wallet created");});
    }

    void chooseBackup(){
        if(nativeUnlocked){
            String savedName=walletName;
            lock(false);
            setupMode="restore-wallet";walletName=savedName;screen=SETUP;render();
        }
        fileContext=version;chooseWallet.launch(new String[]{"application/octet-stream","*/*"});
    }
    private void importWallet(Uri uri){
        if(uri==null||fileContext!=version)return;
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
                runOnUiThread(()->{if(!stale(scope)){imported=envelope;screen=SETUP;render();}});
            }catch(Exception error){runOnUiThread(()->{if(!stale(scope))failure(error);});}
        });
    }

    void selectWallet(String id){
        if(busy)return;
        ++version;stopAnimation();wipePrivate();profile.remove("address");put(profile,"locked",true);
        call(this::adopt,"select-wallet","id",id);
    }

    void rename(JSONObject row,boolean wallet){
        var field=new EditText(this);field.setText(row.optString("name"));field.setSingleLine(true);
        new AlertDialog.Builder(this).setTitle(wallet?"Rename wallet":"Edit node name").setView(field)
            .setNegativeButton("Cancel",null).setPositiveButton("Save",(dialog,which)->{
                call(next->{profile=next;confirm("Name saved");},wallet?"rename-wallet":"rename-node","id",row.optString("id"),"name",field.getText().toString().trim());
            }).show();
    }

    void removeWallet(JSONObject row){
        askPassword("Remove "+row.optString("name"),"The encrypted wallet file stays on this device. Keep its backup and password.",password->
            work(command("remove-wallet","id",row.optString("id")),password,next->{adopt(next);confirm("Wallet removed from list");}));
    }

    private void askPassword(String title,String description,Consumer<byte[]> authorized){
        var input=new EditText(this);input.setInputType(InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_PASSWORD);
        input.setHint("Wallet password");input.setSaveEnabled(false);
        new AlertDialog.Builder(this).setTitle(title).setMessage(description).setView(input)
            .setNegativeButton("Cancel",(d,i)->input.setText(""))
            .setPositiveButton("Continue",(d,i)->authorized.accept(takeSecret(input))).show();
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
        worker.execute(()->{
            try(var output=getContentResolver().openOutputStream(uri,"w")){
                if(output==null)throw new IOException("wallet-backup-write");
                output.write(envelope);runOnUiThread(()->confirm("Encrypted backup saved"));
            }catch(IOException error){runOnUiThread(()->failure(error));}
            finally{Arrays.fill(envelope,(byte)0);}
        });
    }

    void nodeAction(String operation,JSONObject row){
        call(next->{
            if(operation.equals("test-node"))confirm("Saved node verified");
            else{profile=next;view=new JSONObject();review=new JSONObject();node=new JSONObject();outcome=new JSONObject();refreshed=false;requestStatus(false);}
        },operation,"id",row.optString("id"));
    }

    void reviewNode(){
        inspected=new JSONObject();inspectedCode=invitation.trim();
        call(next->{inspected=next;screen=NETWORK;},"inspect-invitation","invitation",inspectedCode);
    }
    void pairNode(){
        if(inspectedCode.isEmpty()||!inspectedCode.equals(invitation.trim())||!inspected.has("fingerprint"))return;
        String name=nodeName.trim().isEmpty()?"Paired node":nodeName.trim();
        call(next->{
            profile=next;view=new JSONObject();review=new JSONObject();outcome=new JSONObject();node=new JSONObject();
            inspected=new JSONObject();inspectedCode="";invitation="";scanned="";refreshed=false;
            screen=NETWORK;confirm("Node paired");requestStatus(false);
        },"pair-node","name",name,"invitation",inspectedCode);
    }

    void startScan(boolean nodeMode){pairingScan=nodeMode;scanned="";navigate(SCANNER);if(checkSelfPermission(Manifest.permission.CAMERA)!=PackageManager.PERMISSION_GRANTED)askCamera();}
    void askCamera(){cameraAccess.launch(Manifest.permission.CAMERA);}
    void chooseImage(){fileContext=version;imageFile.launch(new String[]{"image/png","image/jpeg"});}
    private void readImage(Uri uri){
        if(uri==null||fileContext!=version)return;
        long scope=version;
        worker.execute(()->{
            try{
                String found=QrReader.image(this,uri);
                runOnUiThread(()->{if(!stale(scope)&&screen==SCANNER)acceptCode(found);});
            }catch(Exception error){runOnUiThread(()->{if(!stale(scope))failure(error);});}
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
        scanned=value;
        if(pairingScan){invitation=value;reviewNode();}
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

    void notifications(){readNotices(false);}
    void readNotices(boolean mark){call(next->{notices=next;screen=NOTIFICATIONS;},mark?"read-notifications":"notifications");}
    void copy(String value,String label){getSystemService(ClipboardManager.class).setPrimaryClip(ClipData.newPlainText("CAIRN",value));confirm(label);}
    void share(String value){
        startActivity(Intent.createChooser(new Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT,value),"Share address"));
    }

    void confirm(String message){
        if(isFinishing()||isDestroyed())return;
        feedback=message;render();
        cycle.postDelayed(()->{if(feedback.equals(message)){feedback="";if(!isFinishing()&&!isDestroyed()&&foreground)render();}},2600);
    }

    private void failure(Exception error){
        busy=false;nativeUnlocked=profile.optBoolean("hasWallet")&&!isLocked();
        String reason=error.getMessage();
        problem=switch(reason==null?"":reason){
            case "password-length-12-to-1024"->"Use a password between 12 and 1,024 bytes.";
            case "wallet-authentication-failed"->"That password didn’t unlock this wallet.";
            case "wallet-file-missing"->"Choose the wallet’s encrypted file or restore a backup.";
            case "wallet-size"->"Choose an encrypted Cairn wallet file smaller than 4 KiB.";
            case "phone-connect","rpc-timeout"->"The node didn’t answer. Check its endpoint and try again.";
            case "phone-invitation-expired-or-clock"->"The invitation expired. Request a fresh code from the node.";
            case "phone-invitation-network","address-network","node-network"->"Choose the network that matches this address or node.";
            case "amount-precision","amount-range"->"Enter a positive amount with no more than eight decimal places.";
            case "payment-review-expired","payment-review-changed"->"Return to your payment and review it again.";
            case "qr-empty","qr-image","qr-payload","qr-size"->"Choose a readable QR image under 2,048 pixels on both sides.";
            default->"Cairn couldn’t finish this action. Check the wallet and network, then retry.";
        };
        render();
    }

    private static void put(JSONObject object,String key,Object value){
        try{object.put(key,value);}catch(JSONException impossible){throw new IllegalStateException("wallet UI state",impossible);}
    }
    String theme(){return getPreferences(MODE_PRIVATE).getString("appearance","system");}
    private static int themeMode(String theme){
        return "dark".equals(theme)?AppCompatDelegate.MODE_NIGHT_YES:"light".equals(theme)?AppCompatDelegate.MODE_NIGHT_NO:AppCompatDelegate.MODE_NIGHT_FOLLOW_SYSTEM;
    }
    void theme(String next){
        getPreferences(MODE_PRIVATE).edit().putString("appearance",next).apply();getDelegate().setLocalNightMode(themeMode(next));render();
    }
    String networkTitle(){return switch(network){case "mainnet"->"Mainnet";case "regtest"->"Regtest";default->"Testnet";};}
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
        String connection=switch(state){case "connected"->"Connected";case "disconnected"->"Connection lost";default->"Node not configured";};
        String label="No active node";
        var nodes=profile.optJSONArray("nodes");
        if(nodes!=null)for(int i=0;i<nodes.length();i++){var candidate=nodes.optJSONObject(i);if(candidate!=null&&candidate.optBoolean("active"))label=candidate.optString("name");}
        JSONObject chain=node.optJSONObject("chain");
        var entries=new ArrayList<>(WalletPane.parseActivity(view.optJSONObject("history")));
        if(screen==ACTIVITY)entries.removeIf(entry->(historyMode!=0&&(historyMode==2)!=entry.received())||
            !query.isBlank()&&!entry.txid().toLowerCase(Locale.ROOT).contains(query.trim().toLowerCase(Locale.ROOT)));
        var account=new WalletPane.Account(profile.optString("name","CAIRN Wallet"),networkTitle(),label,
            chain==null?"—":"Height "+String.format(Locale.US,"%,d",chain.optLong("height")),
            elapsed(node.optLong("lastContact")*1000),connection,number(funds,"spendable"),number(funds,"confirmed"),number(funds,"unconfirmed"),number(funds,"reserved"),
            !refreshed?(requestingRefresh?"Loading wallet data":"Balance unavailable"):
                (state.equals("disconnected")?"Cached balance · ":"Updated ")+elapsed(refreshedAt),
            entries,review.optString("amount"),review.optString("fee"),review.optString("total"),review.optString("address"),problem);
        pane=new WalletPane(this,dark,account,this,hidden,busy,0);
        setContentView(pane.build(screen));
        if(!feedback.isEmpty())pane.notice(feedback);
    }

    @Override public void mount(WalletPane.Screen page,WalletPane pane,LinearLayout body){controls.mount(page,pane,body);}

    @Override public void action(String operation){
        if(operation.startsWith("transaction:")){showTransaction(operation.substring(12));return;}
        switch(operation){
            case "visibility"->{hidden=!hidden;getPreferences(MODE_PRIVATE).edit().putBoolean("balances-hidden",hidden).apply();render();}
            case "copy-recipient"->copy(review.optString("address"),"Address copied");
            case "network-picker"->new AlertDialog.Builder(this).setTitle("Choose network")
                .setItems(new String[]{"Mainnet","Testnet","Regtest"},(dialog,index)->{
                    String next=new String[]{"mainnet","testnet","regtest"}[index];
                    if(!busy&&!network.equals(next)){getPreferences(MODE_PRIVATE).edit().putString("network",next).apply();openNetwork(next);}
                }).show();
            case "wallet-picker"->walletPicker();
            case "notifications"->notifications();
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
            if(row!=null){names.add((row.optBoolean("active")?"✓  ":"")+row.optString("name")+" · Encrypted");ids.add(row.optString("id"));}
        }
        names.add("Manage wallets");names.add("Create wallet");names.add("Restore wallet");if(!isLocked())names.add("Lock wallet");
        new AlertDialog.Builder(this).setTitle("Choose wallet").setItems(names.toArray(new String[0]),(dialog,index)->{
            if(index<ids.size())selectWallet(ids.get(index));
            else switch(index-ids.size()){
                case 0->navigate(WALLETS);case 1->setup("create-wallet");case 2->setup("restore-wallet");case 3->lock(true);default->{}
            }
        }).show();
    }
}
