package org.cairn.wallet;

import static org.cairn.wallet.Ink.Glyph.*;
import android.graphics.Bitmap;
import android.graphics.Color;
import android.text.InputType;
import android.text.TextWatcher;
import android.text.Editable;
import android.view.Gravity;
import android.view.View;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import androidx.camera.view.PreviewView;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;

final class Controls {
    private final WalletActivity owner;
    Controls(WalletActivity activity){owner=activity;}

    void mount(WalletPane.Screen page,WalletPane pane,LinearLayout body){
        Ink ui=pane.ui;
        switch(page){
            case HOME->emptyHome(ui,body);
            case SETUP->setup(ui,pane,body);
            case WALLETS->wallets(ui,pane,body);
            case NETWORK->network(ui,pane,body);
            case PAIR_NODE->pairingReview(ui,pane,body);
            case SEND->send(ui,pane,body);
            case AUTHORIZE->authorize(ui,pane,body);
            case RESULT->result(ui,body);
            case RECEIVE->receive(ui,body);
            case SCANNER->scan(ui,body);
            case SETTINGS->settings(ui,body);
            case ACTIVITY->activity(ui,body);
            case TRANSACTION->detail(ui,pane,body);
            default->throw new IllegalStateException("UI route");
        }
        if(!owner.problem.isEmpty())ui.add(body,ui.signal(owner.problem,ui.p.red(),13),10);
    }

    private LinearLayout box(Ink ui,LinearLayout body,String title){
        var panel=ui.card(15);ui.add(panel,ui.label(title,17,ui.p.text(),true),0);ui.add(body,panel,11);return panel;
    }
    private void button(Ink ui,LinearLayout parent,String title,Ink.Glyph icon,boolean primary,Runnable handler){
        ui.add(parent,ui.button(title,icon,primary,handler),8);
    }
    private void description(Ink ui,LinearLayout target,String text){ui.add(target,ui.label(text,13,ui.p.quiet(),false),8);}
    private EditText field(Ink ui,LinearLayout parent,String label,String initial,int inputType,Consumer<String> changed){
        ui.add(parent,ui.label(label,13,ui.p.text(),true),10);
        var field=ui.field(label,"",inputType);
        field.setText(initial);
        field.addTextChangedListener(new TextWatcher(){
            @Override public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            @Override public void onTextChanged(CharSequence s,int start,int before,int count){changed.accept(s.toString());}
            @Override public void afterTextChanged(Editable value){}
        });
        ui.add(parent,field,6);return field;
    }

    private boolean showStorageStatus(Ink ui,LinearLayout body){
        if(owner.loadingProfile){
            var panel=box(ui,body,"Loading wallet storage");
            ui.add(panel,new android.widget.ProgressBar(owner),8);
            return true;
        }
        if(owner.storageFailed){
            var panel=box(ui,body,"Wallet storage unavailable");
            description(ui,panel,"Cairn couldn’t read the selected network’s wallet storage.");
            button(ui,panel,"Retry",null,true,()->owner.openNetwork(owner.network));
            return true;
        }
        return false;
    }

    private void emptyHome(Ink ui,LinearLayout body){
        if(showStorageStatus(ui,body))return;
        if(owner.hasWallet()){
            lockedWallet(ui,body,"Unlock to see your balance and use payment actions.");
        }else{
            var panel=box(ui,body,"No wallet selected");
            description(ui,panel,"You can create or restore a wallet from the Wallets tab.");
            button(ui,panel,"Manage wallets",WALLET,false,()->owner.navigate(WalletPane.Screen.WALLETS));
        }
    }

    private void lockedWallet(Ink ui,LinearLayout body,String text){
        var panel=box(ui,body,"Wallet locked");
        description(ui,panel,text);
        button(ui,panel,"Unlock wallet",LOCK,true,()->owner.navigate(WalletPane.Screen.LOCKED));
    }

    private void setup(Ink ui,WalletPane pane,LinearLayout body) {
        var info=box(ui,body,owner.setupMode.equals("restore-wallet")?"Restore an encrypted wallet":"Create a new wallet");
        description(ui,info,owner.networkTitle());
        field(ui,info,"Wallet name",owner.walletName,InputType.TYPE_CLASS_TEXT,value->owner.walletName=value);
        if(owner.setupMode.equals("restore-wallet")){
            button(ui,info,"Choose encrypted wallet",WALLET,false,owner::chooseBackup);
            if(!owner.imported.isEmpty())description(ui,info,"Encrypted file selected");
        }
        var input=pane.password(info,"Wallet password");
        input.setOnEditorActionListener((view,id,event)->{
            if(id!=android.view.inputmethod.EditorInfo.IME_ACTION_GO)return false;
            owner.finishSetup(input);return true;
        });
        description(ui,info,"Use 12–1,024 bytes. Keep the password with your backup.");
        button(ui,info,owner.busy?"Working…":"Continue",null,true,()->owner.finishSetup(input));
        button(ui,info,"Cancel",null,false,owner::cancelSetup);
    }

    private void wallets(Ink ui,WalletPane pane,LinearLayout body){
        if(showStorageStatus(ui,body))return;
        var list=owner.profile.optJSONArray("wallets");
        if(list!=null)for(int i=0;i<list.length();i++){
            JSONObject row=list.optJSONObject(i);if(row==null)continue;
            var panel=box(ui,body,row.optString("name"));
            boolean active=row.optBoolean("active");
            description(ui,panel,active?(owner.isLocked()?"Encrypted · Active · Locked":"Encrypted · Active"):"Encrypted · Locked");
            if(!active||owner.isLocked())
                button(ui,panel,active?"Unlock wallet":"Switch wallet",WALLET,false,()->owner.selectWallet(row.optString("id")));
            button(ui,panel,"Rename",null,false,()->owner.rename(row,true));
            if(active && !owner.isLocked()) {
                button(ui,panel,"Lock wallet",LOCK_OPEN,false,owner::lockFromMenu);
                button(ui,panel,"Back up",null,false,owner::backup);
            }
            button(ui,panel,"Remove from list",null,false,()->owner.removeWallet(row));
        }
        var actions=box(ui,body,"Add wallet");
        button(ui,actions,"Create wallet",WALLET,true,()->owner.setup("create-wallet"));
        button(ui,actions,"Restore wallet",RECEIVE,false,()->owner.setup("restore-wallet"));
    }

    private void network(Ink ui,WalletPane pane,LinearLayout body){
        var summary=box(ui,body,"Wallet connection");
        button(ui,summary,"Change network",null,false,()->owner.action("network-picker"));
        String state=owner.node.optString("state");
        String issue=owner.node.optString("problem");
        pane.pair(summary,"Network",owner.networkTitle(),false);
        String label=switch(state){
            case "connected" -> "Connected";
            case "behind" -> "Syncing";
            case "disconnected" -> "Connection lost";
            default -> "No node selected";
        };
        ui.add(summary,ui.signal(label,switch(state){
            case "connected" -> ui.p.green();
            case "disconnected" -> ui.p.red();
            default -> ui.p.amber();
        },13),5);
        if(state.equals("unconfigured"))description(ui,summary,"Open Pair my phone on the desktop node to get its QR code.");
        if(state.equals("disconnected")&&!issue.isEmpty())description(ui,summary,WalletActivity.message(issue));
        if(owner.needsLocalNetworkPermission()){
            button(ui,summary,"Allow local network access",NETWORK,false,()->owner.allowLocalNetwork(()->owner.requestStatus(true)));
        }
        button(ui,summary,"Reconnect",NETWORK,false,()->owner.requestStatus(true));
        var nodes=owner.profile.optJSONArray("nodes");
        if(nodes!=null&&nodes.length()>0)ui.add(body,ui.sectionTitle("Saved nodes",20),14);
        if(nodes!=null)for(int i=0;i<nodes.length();i++){
            JSONObject row=nodes.optJSONObject(i);if(row==null)continue;
            var panel=box(ui,body,row.optString("name"));
            panel.setOnHoverListener((card,event)->{
                boolean highlighted=event.getActionMasked()!=android.view.MotionEvent.ACTION_HOVER_EXIT;
                card.setBackground(ui.surface(highlighted||row.optBoolean("active")?ui.p.layer():ui.p.paper(),Ink.CARD_RADIUS,ui.p.line()));
                return false;
            });
            if(row.optBoolean("active")){
                panel.setBackground(ui.surface(ui.p.layer(),Ink.CARD_RADIUS,ui.p.line()));
                description(ui,panel,"Selected for this wallet");
            }
            ui.add(panel,ui.identifier(row.optString("endpoint")),6);
            button(ui,panel,"Test connection",NETWORK,false,()->owner.nodeAction("test-node",row));
            button(ui,panel,"Use this node",null,false,()->owner.nodeAction("use-node",row));
            button(ui,panel,"Edit name",null,false,()->owner.rename(row,false));
            button(ui,panel,"Remove node",null,false,()->owner.nodeAction("remove-node",row));
        }
        var panel=box(ui,body,"Pair a node");
        button(ui,panel,"Pair by QR",SCAN,true,()->owner.startScan(true));
        button(ui,panel,"Paste invitation",null,false,owner::pastePairing);
    }

    private void pairingReview(Ink ui,WalletPane pane,LinearLayout body){
        var panel=box(ui,body,"Node details");
        if(!owner.inspected.has("fingerprint")){
            if(owner.busy)description(ui,panel,"Checking invitation…");
            else button(ui,panel,"Scan another QR",SCAN,true,()->owner.startScan(true));
            return;
        }
        String network=owner.inspected.optString("network");
        String title=WalletActivity.networkTitle(network);
        String address=owner.inspected.optString("address");
        pane.pair(panel,"Network",title,false);
        description(ui,panel,"Node address");
        ui.add(panel,ui.identifier(address),5);
        if(address.startsWith("127.")||address.startsWith("localhost:")||address.startsWith("[::1]:")){
            ui.add(panel,ui.signal("This address requires USB forwarding. For Wi-Fi, use a QR with the computer's LAN address.",ui.p.amber(),13),8);
        }
        field(ui,panel,"Node name (optional)",owner.nodeName,InputType.TYPE_CLASS_TEXT,value->owner.nodeName=value);
        description(ui,panel,"Identity fingerprint");
        ui.add(panel,ui.identifier(owner.inspected.optString("fingerprint")),6);
        if(owner.busy){description(ui,panel,"Connecting…");return;}
        if(owner.needsLocalNetworkPermission()&&!owner.problem.isEmpty()){
            button(ui,panel,"Allow local network access",NETWORK,false,()->owner.allowLocalNetwork(owner::pairNode));
            button(ui,panel,"Open Android app settings",GEAR,false,owner::openAppSettings);
        }
        button(ui,panel,network.equals(owner.network)?"Pair node":"Pair and switch to "+title,NETWORK,true,owner::pairNode);
    }

    private void send(Ink ui,WalletPane pane,LinearLayout body){
        ui.add(body,ui.sectionTitle("Step 1 of 3",13),2);
        var details=box(ui,body,"Payment details");
        description(ui,details,owner.profile.optString("name")+" · "+owner.networkTitle());
        String balance=owner.funds();
        pane.pair(details,"Available balance",owner.hidden?"•••••":WalletPane.money(balance),true);
        field(ui,details,"Recipient address",owner.recipient,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE,value->owner.recipient=value);
        button(ui,details,"Scan address",SCAN,false,()->owner.startScan(false));
        field(ui,details,"Amount in CRN",owner.amount,InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL,value->owner.amount=value);
        if(owner.profile.isNull("endpoint")){
            description(ui,details,"Connect a node to review the network fee and submit a payment.");
            button(ui,details,"Open Network",NETWORK,false,()->owner.navigate(WalletPane.Screen.NETWORK));
        }else button(ui,details,"Review payment",null,true,owner::prepare);
    }

    private void authorize(Ink ui,WalletPane pane,LinearLayout body){
        ui.add(body,ui.sectionTitle("Step 3 of 3",13),2);
        var panel=box(ui,body,"Authorize payment");
        pane.pair(panel,"Total debit",owner.hidden?"•••••":WalletPane.money(owner.review.optString("total"))+" CRN",true);
        description(ui,panel,"Use your wallet password to sign and submit the transaction you reviewed.");
        var password=pane.password(panel,"Wallet password");
        password.setOnEditorActionListener((view,id,event)->{
            if(id!=android.view.inputmethod.EditorInfo.IME_ACTION_GO)return false;
            owner.submitPayment(password);return true;
        });
        button(ui,panel,owner.busy?"Submitting…":"Sign and submit",LOCK,true,()->owner.submitPayment(password));
        button(ui,panel,"Back to review",null,false,()->owner.navigate(WalletPane.Screen.REVIEW));
        if(!owner.problem.isEmpty())button(ui,panel,"Review again",null,false,()->owner.navigate(WalletPane.Screen.SEND));
    }

    private void result(Ink ui,LinearLayout body){
        boolean uncertain=owner.outcome.optBoolean("uncertain");
        String state=owner.outcome.optString("state");
        var panel=box(ui,body,uncertain?"Submission status unknown":state.startsWith("confirmed")?"Transaction confirmed":"Awaiting confirmation");
        description(ui,panel,"Transaction ID");
        String id=owner.outcome.optString("txid");ui.add(panel,ui.identifier(id),6);
        if(state.equals("unknown"))description(ui,panel,"The current node has no record of this transaction yet.");
        button(ui,panel,"Copy ID",COPY,false,()->owner.copy(id,"Transaction ID copied"));
        button(ui,panel,"Check status",NETWORK,true,()->owner.paymentStatus(false));
        if(uncertain&&state.equals("unknown"))button(ui,panel,"Retry same transaction",SEND,false,()->owner.paymentStatus(true));
        if(!uncertain)button(ui,panel,"View activity",LIST,false,()->owner.navigate(WalletPane.Screen.ACTIVITY));
    }

    private void receive(Ink ui,LinearLayout body){
        var panel=box(ui,body,"Receiving address");
        description(ui,panel,owner.profile.optString("name")+" · "+owner.networkTitle());
        String address=owner.profile.optString("address");
        if(address.isEmpty()){description(ui,panel,"Unlock your wallet to view its receiving address.");return;}
        try{
            var code=new com.google.zxing.qrcode.QRCodeWriter().encode(address,com.google.zxing.BarcodeFormat.QR_CODE,432,432);
            int side=code.getWidth();int[] dots=new int[side*side];
            for(int y=0;y<side;y++)for(int x=0;x<side;x++)dots[y*side+x]=code.get(x,y)?Color.BLACK:Color.WHITE;
            var qr=new ImageView(owner);qr.setImageBitmap(Bitmap.createBitmap(dots,side,side,Bitmap.Config.ARGB_8888));
            qr.setContentDescription("Receiving address QR code");qr.setScaleType(ImageView.ScaleType.FIT_CENTER);
            var size=new LinearLayout.LayoutParams(-1,ui.dp(246));size.topMargin=ui.dp(14);qr.setLayoutParams(size);panel.addView(qr);
        }catch(com.google.zxing.WriterException error){description(ui,panel,"QR code could not be generated.");}
        ui.add(panel,ui.identifier(address),11);
        button(ui,panel,"Copy address",COPY,true,()->owner.copy(address,"Address copied"));
        button(ui,panel,"Share address",null,false,()->owner.share(address));
    }

    private void scan(Ink ui,LinearLayout body){
        var panel=box(ui,body,owner.pairingScan?"Pair a node":"Scan payment QR");
        var viewport=new FrameLayout(owner);viewport.setBackground(ui.surface(ui.p.layer(),12,ui.p.line()));
        var camera=new PreviewView(owner);viewport.addView(camera,new FrameLayout.LayoutParams(-1,-1));
        var outline=ui.icon(SCAN,0xffe4f1fa);
        viewport.addView(outline,new FrameLayout.LayoutParams(ui.dp(116),ui.dp(116),Gravity.CENTER));
        var cameraSize=new LinearLayout.LayoutParams(-1,ui.dp(246));cameraSize.topMargin=ui.dp(11);panel.addView(viewport,cameraSize);
        var torch=ui.button("Toggle torch",null,false,owner::torch);torch.setVisibility(View.GONE);ui.add(panel,torch,8);
        button(ui,panel,"Enable camera",SCAN,false,owner::askCamera);
        button(ui,panel,"Open QR image",SCAN,false,owner::chooseImage);
        if(owner.pairingScan){
            description(ui,panel,"Point the camera at the QR shown by your desktop node.");
            button(ui,panel,"Paste invitation",null,false,owner::pastePairing);
        }else{
            field(ui,panel,"Recipient address",owner.scanned,InputType.TYPE_CLASS_TEXT,value->owner.scanned=value);
            button(ui,panel,"Use recipient",null,true,()->owner.acceptCode(owner.scanned.trim()));
        }
        if(!owner.busy)owner.camera(camera,torch);
    }

    private void settings(Ink ui,LinearLayout body){
        var appearance=box(ui,body,"Appearance");
        for(String value:new String[]{"system","light","dark"}){
            String label=value.substring(0,1).toUpperCase(java.util.Locale.ROOT)+value.substring(1);
            button(ui,appearance,label,null,owner.theme().equals(value),()->owner.theme(value));
        }
        var privacy=box(ui,body,"Privacy and security");
        button(ui,privacy,owner.hidden?"Show balances":"Hide balances",EYE,false,()->owner.action("visibility"));
        description(ui,privacy,"The wallet locks when the app goes to the background.");
        button(ui,privacy,"Manage wallets",WALLET,false,()->owner.navigate(WalletPane.Screen.WALLETS));
        var connection=box(ui,body,"Network");
        button(ui,connection,"Network settings",NETWORK,false,()->owner.navigate(WalletPane.Screen.NETWORK));
        var about=box(ui,body,"About CAIRN");
        description(ui,about,"Wallet "+BuildConfig.VERSION_NAME);
    }

    private void activity(Ink ui,LinearLayout body){
        if(showStorageStatus(ui,body))return;
        if(!owner.hasWallet()){
            var panel=box(ui,body,"No wallet selected");
            description(ui,panel,"Select a wallet to see its transactions.");
            return;
        }
        if(!owner.walletOpen()){
            lockedWallet(ui,body,"Unlock to see your transactions.");
            return;
        }
        var filters=box(ui,body,"Filter transactions");
        var bar=ui.row();
        String[] titles={"All","Sent","Received"};
        for(int i=0;i<titles.length;i++){int index=i;ui.expand(bar,ui.button(titles[i],null,owner.historyMode==i,()->{owner.historyMode=index;owner.render();}));}
        ui.add(filters,bar,3);
        var find=field(ui,filters,"Search transaction ID",owner.query,InputType.TYPE_CLASS_TEXT,value->owner.query=value);
        find.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH);
        find.setOnEditorActionListener((view,id,event)->{if(id==android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH){owner.render();return true;}return false;});
        if(owner.view.optJSONObject("history")!=null && !owner.view.optJSONObject("history").isNull("cursor"))
            button(ui,body,"Older transactions",null,false,owner::older);
    }

    private void detail(Ink ui,WalletPane pane,LinearLayout body){
        JSONObject row=owner.selected;
        var panel=box(ui,body,row.optLong("confirmations")>0?"Confirmed":"Awaiting confirmation");
        ui.add(panel,ui.figures(owner.hidden?"•••••":WalletPane.money(row.optString("net"))+" CRN",27,ui.p.text(),true),10);
        pane.pair(panel,"Wallet",owner.profile.optString("name"),false);
        pane.pair(panel,"Network",owner.networkTitle(),false);
        pane.pair(panel,"Confirmations",Long.toString(row.optLong("confirmations")),true);
        description(ui,panel,"Transaction ID");
        String id=row.optString("txid");ui.add(panel,ui.identifier(id),6);
        button(ui,panel,"Copy ID",COPY,true,()->owner.copy(id,"Transaction ID copied"));
        button(ui,panel,"Back to activity",null,false,()->owner.navigate(WalletPane.Screen.ACTIVITY));
    }
}
