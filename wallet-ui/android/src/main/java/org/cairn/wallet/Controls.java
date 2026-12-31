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
import android.widget.TextView;
import androidx.camera.view.PreviewView;
import java.util.HashSet;
import java.util.HashMap;
import java.util.List;
import java.util.ArrayList;
import java.util.Set;
import java.util.function.Consumer;
import org.json.JSONArray;
import org.json.JSONObject;

final class Controls {
    private final WalletActivity owner;
    private final Set<String> expandedNodes=new HashSet<>();
    private final HashMap<String,String> testedNodes=new HashMap<>();
    private final HashMap<String,Long> testedHeights=new HashMap<>();
    private final HashMap<JSONObject,LinearLayout> nodeCards=new HashMap<>();
    private TextView resultTitle,resultDetails;
    private View retryResult;
    private String receiveQrAddress="";
    private Bitmap receiveQrImage;
    private int networkFilter,typeFilter,statusFilter;
    private static final List<String> NODE_NETWORKS=List.of("All networks","Mainnet","Testnet","Regtest");
    private static final List<String> NODE_TYPES=List.of("All types","Wallet endpoints");
    private static final List<String> NODE_STATES=List.of("All statuses","Not tested","Reachable","Unreachable");
    Controls(WalletActivity activity){owner=activity;}

    void mount(WalletPane.Screen page,WalletPane pane,LinearLayout body){
        Ink ui=pane.ui;
        resultTitle=null;resultDetails=null;retryResult=null;
        switch(page){
            case HOME->emptyHome(ui,body);
            case SETUP->setup(ui,pane,body);
            case WALLETS->wallets(ui,pane,body);
            case NETWORK->network(ui,pane,body);
            case CONNECT_NODE->connectionForm(ui,pane,body);
            case SEND->send(ui,pane,body);
            case AUTHORIZE->authorize(ui,pane,body);
            case RESULT->result(ui,body);
            case RECEIVE->receive(ui,body);
            case SCANNER->scan(ui,body,false);
            case SCAN_NODE->scan(ui,body,true);
            case SETTINGS->settings(ui,body);
            case ACTIVITY->activity(ui,body);
            case TRANSACTION->detail(ui,pane,body);
            default->throw new IllegalStateException("UI route");
        }
    }

    private LinearLayout box(Ink ui,LinearLayout body,String title){
        var panel=ui.card(12);ui.add(panel,ui.label(title,17,ui.p.text(),true),0);ui.add(body,panel,8);return panel;
    }
    private void button(Ink ui,LinearLayout parent,String title,Ink.Glyph icon,boolean primary,Runnable handler){
        ui.add(parent,ui.button(title,icon,primary,handler),8);
    }
    private void description(Ink ui,LinearLayout target,String text){ui.add(target,ui.label(text,13,ui.p.quiet(),false),8);}
    private EditText field(Ink ui,LinearLayout parent,String label,String initial,int inputType,Consumer<String> changed){
        return field(ui,parent,label,initial,inputType,changed,false);
    }

    private EditText field(Ink ui,LinearLayout parent,String label,String initial,int inputType,Consumer<String> changed,boolean copy){
        ui.add(parent,ui.label(label,13,ui.p.text(),true),10);
        var field=ui.field(label,"",inputType);
        field.setText(initial);
        field.addTextChangedListener(new TextWatcher(){
            @Override public void beforeTextChanged(CharSequence s,int start,int count,int after){}
            @Override public void onTextChanged(CharSequence s,int start,int before,int count){changed.accept(s.toString());}
            @Override public void afterTextChanged(Editable value){}
        });
        if(copy){
            var row=ui.row();ui.expand(row,field);
            row.addView(ui.inlineCopy("Copy "+label.toLowerCase(java.util.Locale.ROOT),()->{
                String value=field.getText().toString().trim();
                if(!value.isEmpty())owner.copy(value,"Copied");
            }));
            ui.add(parent,row,6);
        }else ui.add(parent,field,6);
        return field;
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
        if(owner.awaitingNetworkWallet()){
            var options=box(ui,body,"Set up a "+owner.setupNetworkTitle()+" wallet");
            description(ui,options,"Create or restore a wallet before switching. Your current network is "+owner.networkTitle()+".");
            button(ui,options,"Create wallet",WALLET,true,()->owner.setup("create-wallet"));
            button(ui,options,"Restore wallet",RECEIVE,false,()->owner.setup("restore-wallet"));
            return;
        }
        var info=box(ui,body,owner.setupMode.equals("restore-wallet")?"Restore an encrypted wallet":"Create a new wallet");
        description(ui,info,owner.setupNetworkTitle());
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
    }

    private void wallets(Ink ui,WalletPane pane,LinearLayout body){
        if(showStorageStatus(ui,body))return;
        var heading=ui.row();
        ui.expand(heading,ui.sectionTitle("Wallets",21));
        heading.addView(ui.label(owner.networkTitle(),13,ui.p.quiet(),true));
        ui.add(body,heading,0);
        walletRows(ui,body);
        var config=owner.getResources().getConfiguration();
        var create=ui.button("Create wallet",WALLET,true,()->owner.setup("create-wallet"));
        var restore=ui.button("Restore wallet",BACKUP,false,()->owner.setup("restore-wallet"));
        if(config.screenWidthDp>=360&&config.fontScale<=1.2f){
            var actions=ui.row();
            ui.adjacent(actions,create,true);
            ui.adjacent(actions,restore,true);
            ui.add(body,actions,Ink.SECTION_GAP);
        }else{
            ui.add(body,create,Ink.SECTION_GAP);
            ui.add(body,restore,Ink.INLINE_GAP);
        }
    }

    void walletRows(Ink ui,LinearLayout body){
        String issue=owner.profile.optString("walletDirectoryIssue","");
        if(!issue.isEmpty()&&!issue.equals("null"))
            ui.add(body,ui.signal(WalletActivity.message(issue),ui.p.amber(),13),6);
        var list=owner.profile.optJSONArray("wallets");
        if(list==null||list.length()==0){
            ui.add(body,ui.label("No wallets found. Add a .wallet file to the wallet directory, or create or restore one.",13,ui.p.quiet(),false),6);
            return;
        }
        for(int pass=0;pass<2;pass++){
            boolean current=pass==0;
            for(int i=0;i<list.length();i++){
                JSONObject row=list.optJSONObject(i);
                if(row==null||row.optBoolean("active")!=current)continue;
                String id=row.optString("id"),name=row.optString("name");
                String address=row.isNull("address")?"":row.optString("address");
                boolean unlocked=current&&owner.walletOpen();
                var panel=ui.card(6);
                if(current)panel.setBackground(ui.surface(ui.p.selected(),Ink.CARD_RADIUS,ui.p.line()));
                var line=ui.row();
                line.setGravity(Gravity.CENTER_VERTICAL);
                var identity=ui.column();
                var title=ui.label(name,14,ui.p.text(),true);
                if(current)androidx.core.view.ViewCompat.setStateDescription(title,"Selected wallet");
                title.setSingleLine(true);
                title.setEllipsize(android.text.TextUtils.TruncateAt.END);
                ui.add(identity,title,0);
                if(!address.isEmpty()){
                    var text=ui.label(address,11,ui.p.quiet(),false);
                    text.setTypeface(android.graphics.Typeface.MONOSPACE);
                    text.setSingleLine(true);
                    text.setEllipsize(android.text.TextUtils.TruncateAt.MIDDLE);
                    text.setContentDescription(address);
                    ui.add(identity,text,2);
                }
                ui.expand(line,identity);
                var controls=line;
                controls.addView(ui.iconButton(unlocked?LOCK_OPEN:LOCK,(unlocked?"Lock ":"Unlock ")+name,
                    ()->{owner.dismissWalletPicker();if(unlocked)owner.lockFromMenu();else owner.selectWallet(id);}));
                var copy=ui.iconButton(COPY,"Copy full address for "+name,()->owner.copy(address,"Address copied"));
                copy.setEnabled(!address.isEmpty());
                if(address.isEmpty())copy.setAlpha(.45f);
                controls.addView(copy);
                controls.addView(ui.iconButton(MORE,"Manage "+name,()->{
                        owner.dismissWalletPicker();
                        owner.choice(name,List.of("Rename wallet","Back up wallet","Delete wallet"),index->{
                            switch(index){
                                case 0->owner.rename(row,true);
                                case 1->owner.backup(row);
                                case 2->owner.removeWallet(row);
                            }
                        });
                }));
                ui.add(panel,line,0);
                ui.add(body,panel,5);
            }
        }
    }

    private void network(Ink ui,WalletPane pane,LinearLayout body){
        nodeCards.clear();
        var summary=pane.connection(false);
        if(owner.needsLocalNetworkPermission()){
            button(ui,summary,"Allow local network access",NETWORK,false,()->owner.allowLocalNetwork(()->owner.requestStatus(true)));
        }
        var actions=ui.row();
        ui.adjacent(actions,ui.button("Sync details",null,false,()->owner.action("sync-details")),true);
        if(!owner.profile.optString("endpoint").isEmpty())
            ui.adjacent(actions,ui.button("Reconnect",null,false,()->owner.requestStatus(true)),true);
        ui.add(summary,actions,7);
        button(ui,summary,"Change network",null,false,()->owner.action("network-picker"));
        button(ui,body,"Connect to wallet endpoint",LIGHTNING,true,owner::showNodeForm);
        var catalog=owner.profile.optJSONObject("savedCatalog");
        var nodes=catalog==null?owner.profile.optJSONArray("nodes"):catalog.optJSONArray("nodes");
        if(nodes!=null&&nodes.length()>0){
            ui.add(body,ui.sectionTitle("Saved nodes",20),14);
            var filters=ui.row();
            ui.adjacent(filters,ui.button(NODE_NETWORKS.get(networkFilter),null,false,()->
                owner.choice("Filter by network",NODE_NETWORKS,index->{networkFilter=index;owner.render();})),true);
            var type=ui.button(NODE_TYPES.get(typeFilter),null,false,()->
                owner.choice("Filter by node type",NODE_TYPES,index->{typeFilter=index;owner.render();}));
            var status=ui.button(NODE_STATES.get(statusFilter),null,false,()->
                owner.choice("Filter by status",NODE_STATES,index->{statusFilter=index;owner.render();}));
            ui.adjacent(filters,type,true);ui.adjacent(filters,status,true);
            ui.add(body,filters,8);
            if(networkFilter!=0||typeFilter!=0||statusFilter!=0){
                button(ui,body,"Clear filters",null,false,()->{
                    networkFilter=typeFilter=statusFilter=0;owner.render();
                });
            }
            var savedIds=new HashSet<String>();
            var visible=new ArrayList<JSONObject>();
            JSONObject selected=null;
            for(int i=0;i<nodes.length();i++){
                var row=nodes.optJSONObject(i);
                if(row==null)continue;
                String network=row.optString("network",owner.network),key=network+":"+row.optString("id");
                savedIds.add(key);
                if(row.optBoolean("active")){if(selected==null)selected=row;continue;}
                if(!matchesNode(network,row.optString("nodeType","wallet"),testedNodes.getOrDefault(key,"untested"),
                    networkFilter,typeFilter,statusFilter))continue;
                visible.add(row);
            }
            if(selected!=null)visible.add(0,selected);
            for(var row:visible){
                String key=row.optString("network",owner.network)+":"+row.optString("id");
                var card=SavedNodeCard.create(ui,row.optString("name"),row.optString("endpoint"),metadata(row),cardState(row),
                    row.optBoolean("active"),expandedNodes.contains(key),expanded->{
                        if(expanded)expandedNodes.add(key);
                        else expandedNodes.remove(key);
                    },()->owner.nodeAction("test-node",row),()->owner.nodeAction("use-node",row),
                    ()->owner.rename(row,false),()->owner.nodeAction("remove-node",row));
                nodeCards.put(row,card);
                ui.add(body,card,6);
            }
            if(visible.size()==(selected==null?0:1)&&(networkFilter!=0||typeFilter!=0||statusFilter!=0))
                description(ui,body,"No other saved nodes match these filters.");
            expandedNodes.retainAll(savedIds);
            testedNodes.keySet().retainAll(savedIds);
            testedHeights.keySet().retainAll(savedIds);
        }else{expandedNodes.clear();testedNodes.clear();testedHeights.clear();description(ui,body,"No saved nodes yet.");}
    }

    private boolean liveNode(JSONObject row){
        return owner.node.optString("state").equals("connected")&&row.optString("network",owner.network).equals(owner.network)
            &&!row.optString("endpoint").isEmpty()&&row.optString("endpoint").equals(owner.node.optString("endpoint"))
            &&(row.optBoolean("active")||owner.node.optBoolean("usingFallback"));
    }

    private String cardState(JSONObject row){
        if(owner.node.optBoolean("usingFallback")){
            if(liveNode(row))return "backup";
            if(row.optBoolean("active"))return "preferred";
        }
        if(row.optBoolean("active"))return owner.node.optString("state");
        return testedNodes.getOrDefault(row.optString("network",owner.network)+":"+row.optString("id"),"untested");
    }

    private String metadata(JSONObject row){
        String mode=switch(row.optString("mode")){
            case "public"->"Public network";
            case "trusted"->"Trusted node only";
            case "authorized"->"Authorized node";
            default->"Wallet endpoint";
        };
        String summary=WalletActivity.networkTitle(row.optString("network",owner.network))+" · "+mode;
        var chain=owner.node.optJSONObject("chain");
        if(liveNode(row)){
            if(chain!=null&&!chain.isNull("height"))summary+=" · Height "+chain.optLong("height");
            long contact=owner.node.optLong("lastContact");
            if(contact>0)summary+=" · Contact "+WalletActivity.elapsed(contact*1000);
        }else{
            Long height=testedHeights.get(row.optString("network",owner.network)+":"+row.optString("id"));
            if(height!=null)summary+=" · Last test at height "+height;
        }
        return summary;
    }

    void updateNodeStatus(){
        nodeCards.forEach((row,card)->SavedNodeCard.updateStatus(card,cardState(row),metadata(row)));
    }

    void clearNodeStatusView(){nodeCards.clear();}

    static boolean matchesNode(String network,String kind,String state,int networkFilter,int typeFilter,int statusFilter){
        return (networkFilter==0||network.equals(switch(networkFilter){case 1->"mainnet";case 2->"testnet";default->"regtest";}))
            &&(typeFilter==0||kind.equals("wallet"))&&(statusFilter==0||
                state.equals(switch(statusFilter){case 1->"untested";case 2->"reachable";default->"unreachable";}));
    }

    void nodeTested(String network,String id,JSONObject result){
        String key=network+":"+id;
        testedNodes.put(key,result==null?"unreachable":"reachable");
        var chain=result==null?null:result.optJSONObject("chain");
        if(chain!=null&&!chain.isNull("height"))testedHeights.put(key,chain.optLong("height"));
        else testedHeights.remove(key);
    }

    private void connectionForm(Ink ui,WalletPane pane,LinearLayout body){
        var panel=box(ui,body,"Connect by address");
        pane.pair(panel,"Network",owner.networkTitle(),false);
        if(!owner.scannedNodeNetwork.isEmpty()){
            pane.pair(panel,"Scanned network",WalletActivity.networkTitle(owner.scannedNodeNetwork),false);
        }
        String[] modes={"public","trusted","authorized"};
        String[] labels={"Public network","Trusted node only","Authorized node"};
        int mode="trusted".equals(owner.nodeMode)?1:"authorized".equals(owner.nodeMode)?2:0;
        if(!owner.busy)
            button(ui,panel,labels[mode],null,false,()->owner.choice("Connection mode",List.of(labels),
                index->owner.changeNodeMode(modes[index])));
        if("authorized".equals(owner.nodeMode)){
            String identity=owner.profile.isNull("connectionIdentity")?"":owner.profile.optString("connectionIdentity");
            if(!identity.isEmpty()){
                description(ui,panel,"Wallet connection identity");
                var row=ui.row();
                ui.expand(row,ui.identifier(identity));
                row.addView(ui.inlineCopy("Copy wallet connection identity",()->owner.copy(identity,"Connection identity copied")));
                ui.add(panel,row,3);
            }
            button(ui,panel,identity.isEmpty()?"Create connection identity":"Unlock connection identity",
                null,false,owner::connectionIdentity);
        }
        field(ui,panel,"Wallet endpoint (IP and port)",owner.nodeAddress,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_VARIATION_URI,value->{owner.nodeAddress=value;owner.nodeTrustReview=false;},true);
        field(ui,panel,"Node name (optional)",owner.nodeName,InputType.TYPE_CLASS_TEXT,value->owner.nodeName=value);
        description(ui,panel,switch(owner.nodeMode){
            case "authorized"->"Ask the node operator to authorize your wallet connection identity.";
            case "trusted"->"Use only this node and trust the filters it returns.";
            default->"Compare filters from multiple wallet-sync nodes.";
        });
        if(owner.nodeMode.equals("authorized"))
            field(ui,panel,"Node identity fingerprint",owner.nodeFingerprint,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS,value->{owner.nodeFingerprint=value;owner.nodeTrustReview=false;},true);
        if(owner.busy){description(ui,panel,"Verifying the node and its chain…");return;}
        button(ui,panel,"Scan connection QR",SCAN,false,owner::startNodeScan);
        if(!owner.scannedNodeNetwork.isEmpty()&&!owner.scannedNodeNetwork.equals(owner.network)){
            ui.add(panel,ui.signal("This QR is for a different network. Switch networks from the Network screen and scan it again.",ui.p.amber(),13),8);
            button(ui,panel,"Clear scan",null,false,owner::clearNodeScan);
            return;
        }
        if(owner.needsLocalNetworkPermission()&&!owner.problem.isEmpty()){
            button(ui,panel,"Allow local network access",NETWORK,false,()->owner.allowLocalNetwork(owner::connectNode));
            button(ui,panel,"Open Android app settings",GEAR,false,owner::openAppSettings);
        }
        button(ui,panel,owner.nodeTrustReview?"Review node identity":"Connect",LIGHTNING,true,owner::connectNode);
    }

    private void send(Ink ui,WalletPane pane,LinearLayout body){
        var header=ui.row();
        ui.expand(header,ui.sectionTitle("Send CRN",21));
        header.addView(ui.label("Step 1 of 3",13,ui.p.quiet(),false));
        ui.add(body,header,2);
        var details=ui.card(12);
        ui.add(body,details,Ink.SECTION_GAP);
        var recipient=field(ui,details,"Recipient address",owner.recipient,InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE,value->{owner.recipient=value;owner.editFeeDraft();});
        recipient.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        recipient.setHint("Paste a "+owner.networkTitle()+" address");
        recipient.setMinLines(2);
        var tools=ui.row();
        ui.adjacent(tools,ui.button("Scan address",SCAN,false,owner::startScan),true);
        ui.adjacent(tools,ui.button("Recipients",null,false,owner::recipients),true);
        ui.add(details,tools,6);
        if(!owner.additional.isEmpty()){
            field(ui,details,"Amount in CRN",owner.amount,InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL,value->{owner.amount=value;owner.editFeeDraft();});
        }
        for(int i=0;i<owner.additional.size();i++){
            var row=owner.additional.get(i);
            var card=ui.card(12);
            ui.add(body,card,Ink.SECTION_GAP);
            var title=ui.row();
            ui.expand(title,ui.sectionTitle("Recipient "+(i+2),15));
            ui.adjacent(title,ui.button("Remove",null,false,()->{owner.additional.remove(row);owner.render();}),false);
            ui.add(card,title,0);
            field(ui,card,"Recipient address",row[0],InputType.TYPE_CLASS_TEXT|InputType.TYPE_TEXT_FLAG_MULTI_LINE,value->{row[0]=value;owner.editFeeDraft();})
                .setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
            field(ui,card,"Amount in CRN",row[1],InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL,value->{row[1]=value;owner.editFeeDraft();});
        }
        if(owner.additional.size()<127)button(ui,body,"Add recipient",null,false,()->{
            if(owner.sendMaximum)owner.amount="";
            owner.sendMaximum=false;
            owner.additional.add(new String[]{"",""});
            owner.render();
        });
        details=ui.card(12);
        details.setBackground(ui.surface(ui.p.balanceFill(),Ink.CARD_RADIUS,0));
        ui.add(body,details,Ink.SECTION_GAP);
        pane.pair(details,"Available",owner.hidden?"•••••":WalletPane.money(owner.funds())+" CRN",true);
        ui.rule(details,8);
        if(!owner.additional.isEmpty())pane.pair(details,"Recipients",Integer.toString(owner.additional.size()+1),false);
        else if(!owner.sendMaximum)field(ui,details,"Amount in CRN",owner.amount,InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL,value->{owner.amount=value;owner.editFeeDraft();});
        else {
            var maximum=ui.figures("",17,ui.p.balanceInk(),true);
            ui.add(details,maximum,6);
            owner.bindMaximum(maximum);
        }
        if(owner.additional.isEmpty())button(ui,details,owner.sendMaximum?"Enter an amount":"Use maximum",null,false,()->{
            owner.sendMaximum=!owner.sendMaximum;owner.render();
        });
        String priority=owner.feePriority;
        var fee=ui.button("Network fee",null,false,owner::chooseFee);
        ui.add(body,fee,Ink.SECTION_GAP);
        owner.bindFeeButton(fee);
        if(priority.equals("custom")){
            var rate=field(ui,body,"Fee rate (CRN/kB)",owner.feeRate,InputType.TYPE_CLASS_NUMBER|InputType.TYPE_NUMBER_FLAG_DECIMAL,value->{owner.feeRate=value;owner.editFeeDraft();});
            rate.setHint("0.00000001 to 1 CRN per 1,024 bytes");
        }
        if(!owner.profile.isNull("endpoint")){
            var quote=ui.label("",13,ui.p.quiet(),false);
            quote.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
            ui.add(body,quote,6);owner.bindFeeCaption(quote);
        }
        if(owner.profile.isNull("endpoint")){
            description(ui,body,"Connect a node to review the network fee and submit a payment.");
            button(ui,body,"Open Network",NETWORK,false,()->owner.navigate(WalletPane.Screen.NETWORK));
        }else button(ui,body,owner.busy?"Preparing…":"Review payment",null,true,owner::prepare);
    }

    private void authorize(Ink ui,WalletPane pane,LinearLayout body){
        var header=ui.row();
        ui.expand(header,ui.sectionTitle("Authorize payment",19));
        header.addView(ui.label("Step 3 of 3",13,ui.p.quiet(),false));
        ui.add(body,header,2);
        var summary=ui.card(12);
        summary.setBackground(ui.surface(ui.p.balanceFill(),Ink.CARD_RADIUS,0));
        ui.add(body,summary,Ink.SECTION_GAP);
        pane.pair(summary,"Total debit",owner.hidden?"•••••":WalletPane.money(owner.review.optString("total"))+" CRN",true);
        pane.pair(summary,owner.review.optBoolean("maximum")?"Maximum":"You send",owner.hidden?"•••••":WalletPane.money(owner.review.optString("amount"))+" CRN",true);
        pane.pair(summary,"Network fee",owner.hidden?"•••••":WalletPane.money(owner.review.optString("fee"))+" CRN",true);
        ui.rule(summary,8);
        description(ui,summary,"Recipient address");
        pane.paymentRecipients(summary,owner.review);
        var panel=ui.card(12);
        ui.add(body,panel,Ink.SECTION_GAP);
        ui.add(panel,ui.label(owner.profile.optString("name")+" · "+owner.networkTitle(),13,ui.p.quiet(),true),0);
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
        var panel=ui.card(12);
        resultTitle=ui.label("",17,ui.p.text(),true);
        resultTitle.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        ui.add(panel,resultTitle,0);
        ui.add(body,panel,8);
        resultDetails=ui.label("",13,ui.p.quiet(),false);
        ui.add(panel,resultDetails,8);
        ui.rule(panel,8);
        String id=owner.outcome.optString("txid");
        var identifier=ui.row();
        ui.expand(identifier,ui.label("Transaction ID",13,ui.p.quiet(),false));
        identifier.addView(ui.iconButton(COPY,"Copy transaction ID",()->owner.copy(id,"Transaction ID copied")));
        ui.add(panel,identifier,0);
        ui.add(panel,ui.identifier(id),6);
        var retry=ui.card(12);
        retry.setBackground(ui.surface(ui.p.selected(),Ink.CARD_RADIUS,0));
        ui.add(retry,ui.sectionTitle("Retry the signed transaction",15),0);
        description(ui,retry,"Cairn will ask for your password before resending this same transaction ID.");
        button(ui,retry,"Retry same transaction",SEND,true,()->owner.paymentStatus(true));
        retryResult=retry;
        ui.add(body,retry,Ink.SECTION_GAP);
        var actions=ui.row();
        ui.adjacent(actions,ui.button("View activity",LIST,false,()->owner.navigate(WalletPane.Screen.ACTIVITY)),true);
        ui.adjacent(actions,ui.button("New payment",null,false,()->owner.navigate(WalletPane.Screen.SEND)),true);
        ui.add(body,actions,Ink.SECTION_GAP);
        updatePaymentResult();
    }

    void updatePaymentResult(){
        if(resultTitle==null||resultDetails==null||retryResult==null)return;
        boolean uncertain=owner.outcome.optBoolean("uncertain");
        String state=owner.outcome.optString("state");
        int title=uncertain||state.equals("unknown")?R.string.payment_result_unknown:state.startsWith("confirmed")
            ?R.string.payment_result_confirmed:state.equals("replaced")
            ?R.string.payment_result_replaced:R.string.payment_result_pending;
        String label=owner.getString(title);
        if(!label.contentEquals(resultTitle.getText()))resultTitle.setText(label);
        long confirmations=owner.outcome.optLong("confirmations");
        String detail=state.equals("unknown")?owner.getString(R.string.payment_result_missing)
            :confirmations>0?owner.getResources().getQuantityString(R.plurals.payment_result_confirmations,
                (int)Math.min(confirmations,Integer.MAX_VALUE),confirmations):"";
        if(!detail.contentEquals(resultDetails.getText()))resultDetails.setText(detail);
        resultDetails.setVisibility(detail.isEmpty()?View.GONE:View.VISIBLE);
        retryResult.setVisibility(uncertain&&state.equals("unknown")?View.VISIBLE:View.GONE);
    }

    private void receive(Ink ui,LinearLayout body){
        ui.add(body,ui.sectionTitle("Receive CRN",21),2);
        var panel=ui.card(12);
        ui.add(body,panel,Ink.SECTION_GAP);
        var identity=ui.row();
        ui.expand(identity,ui.label(owner.profile.optString("name"),15,ui.p.text(),true));
        identity.addView(ui.label(owner.networkTitle(),13,ui.p.quiet(),true));
        ui.add(panel,identity,0);
        String address=owner.profile.optString("address");
        if(address.isEmpty()){description(ui,panel,"Unlock your wallet to view its receiving address.");return;}
        try{
            if(!address.equals(receiveQrAddress)||receiveQrImage==null){
                var code=new com.google.zxing.qrcode.QRCodeWriter().encode(address,com.google.zxing.BarcodeFormat.QR_CODE,432,432);
                int side=code.getWidth();int[] dots=new int[side*side];
                for(int y=0;y<side;y++)for(int x=0;x<side;x++)dots[y*side+x]=code.get(x,y)?Color.BLACK:Color.WHITE;
                receiveQrImage=Bitmap.createBitmap(dots,side,side,Bitmap.Config.ARGB_8888);
                receiveQrAddress=address;
            }
            var qr=new ImageView(owner);qr.setImageBitmap(receiveQrImage);
            qr.setContentDescription("Receiving address QR code");qr.setScaleType(ImageView.ScaleType.FIT_CENTER);
            var size=new LinearLayout.LayoutParams(-1,ui.dp(246));size.topMargin=ui.dp(14);qr.setLayoutParams(size);panel.addView(qr);
        }catch(com.google.zxing.WriterException error){description(ui,panel,"QR code could not be generated.");}
        description(ui,panel,"Receiving address");
        ui.add(panel,ui.identifier(address),5);
        var actions=ui.row();
        ui.adjacent(actions,ui.button("Copy address",COPY,true,()->owner.copy(address,"Address copied")),true);
        ui.adjacent(actions,ui.button("Share address",null,false,()->owner.share(address)),true);
        ui.add(panel,actions,Ink.SECTION_GAP);
    }

    void clearReceivingCode(){
        receiveQrAddress="";
        receiveQrImage=null;
    }

    private void scan(Ink ui,LinearLayout body,boolean nodeCode){
        var panel=box(ui,body,nodeCode?"Scan connection QR":"Scan payment QR");
        var viewport=new FrameLayout(owner);viewport.setBackground(ui.surface(ui.p.layer(),12,ui.p.line()));
        var camera=new PreviewView(owner);viewport.addView(camera,new FrameLayout.LayoutParams(-1,-1));
        var outline=ui.icon(SCAN,0xffe4f1fa);
        viewport.addView(outline,new FrameLayout.LayoutParams(ui.dp(116),ui.dp(116),Gravity.CENTER));
        var cameraSize=new LinearLayout.LayoutParams(-1,ui.dp(246));cameraSize.topMargin=ui.dp(11);panel.addView(viewport,cameraSize);
        var torch=ui.button("Toggle torch",null,false,owner::torch);torch.setVisibility(View.GONE);ui.add(panel,torch,8);
        button(ui,panel,"Enable camera",SCAN,false,owner::askCamera);
        if(nodeCode){
            description(ui,panel,"Scan the code in the local node’s Connection details.");
            button(ui,panel,"Enter address manually",null,false,()->owner.navigate(WalletPane.Screen.CONNECT_NODE));
        }else{
            button(ui,panel,"Open QR image",SCAN,false,owner::chooseImage);
            field(ui,panel,"Recipient address",owner.scanned,InputType.TYPE_CLASS_TEXT,value->owner.scanned=value);
            button(ui,panel,"Use recipient",null,true,()->owner.acceptCode(owner.scanned.trim()));
        }
        if(!owner.busy)owner.camera(camera,torch);
    }

    private void settings(Ink ui,LinearLayout body){
        var appearance=ui.card(12);
        ui.add(body,appearance,Ink.SECTION_GAP);
        ui.add(appearance,ui.sectionTitle("Appearance",15),0);
        var config=owner.getResources().getConfiguration();
        boolean inline=config.screenWidthDp>=360&&config.fontScale<=1.2f;
        var choices=inline?ui.row():appearance;
        for(String value:new String[]{"system","light","dark"}){
            String label=value.substring(0,1).toUpperCase(java.util.Locale.ROOT)+value.substring(1);
            var control=ui.button(label,null,owner.theme().equals(value),()->owner.theme(value));
            if(inline)ui.adjacent(choices,control,true);
            else ui.add(appearance,control,Ink.INLINE_GAP);
        }
        if(inline)ui.add(appearance,choices,Ink.INLINE_GAP);
        var directory=ui.card(12);
        ui.add(body,directory,Ink.SECTION_GAP);
        var scope=ui.row();
        ui.expand(scope,ui.sectionTitle("Wallet directory",15));
        scope.addView(ui.button(WalletActivity.networkTitle(owner.directoryTarget()),null,false,owner::chooseDirectoryNetwork));
        ui.add(directory,scope,0);
        var folder=owner.directoryInfo();
        description(ui,directory,folder.optString("walletDirectory",owner.busy?"Loading wallet directory…":"Wallet directory unavailable"));
        String issue=folder.optString("walletDirectoryIssue","");
        if(!issue.isEmpty()&&!issue.equals("null")) ui.add(directory,ui.signal(WalletActivity.message(issue),ui.p.amber(),13),6);
        button(ui,directory,"Change directory",null,false,owner::chooseWalletDirectory);
        var sync=ui.card(12);
        ui.add(body,sync,Ink.SECTION_GAP);
        var all=new androidx.appcompat.widget.SwitchCompat(owner);
        all.setText(R.string.sync_all_wallets);
        all.setTextColor(ui.p.text());
        all.setTypeface(ui.regular);
        all.setTextSize(14);
        all.setMinHeight(ui.dp(48));
        all.setChecked(owner.profile.optBoolean("syncAllWallets",true));
        all.setEnabled(!owner.busy&&!owner.profile.optString("network").isEmpty());
        all.setOnCheckedChangeListener((control,enabled)->owner.setSyncAllWallets(enabled));
        ui.add(sync,all,0);
        description(ui,sync,"Scans this network with a Public or Trusted connection.");
        var background=new androidx.appcompat.widget.SwitchCompat(owner);
        background.setText(R.string.background_sync);
        background.setTextColor(ui.p.text());
        background.setTypeface(ui.regular);
        background.setTextSize(14);
        background.setMinHeight(ui.dp(48));
        background.setChecked(WalletSyncJob.enabled(owner));
        background.setOnCheckedChangeListener((control,enabled)->{
            WalletSyncJob.enable(owner,enabled);
            owner.render();
        });
        ui.add(sync,background,8);
        description(ui,sync,"Android schedules periodic scans. Authorized nodes require an unlocked wallet.");
        if(WalletSyncJob.enabled(owner)&&WalletSyncJob.supported(owner.profile)){
            boolean active=WalletSyncService.running();
            button(ui,sync,active?"Stop continuous sync":"Sync continuously",null,false,owner::toggleContinuousSync);
            description(ui,sync,"Keep checking while the phone is locked or another app is open. This uses more battery and data. Android can limit the session.");
        }
        var alerts=new androidx.appcompat.widget.SwitchCompat(owner);
        alerts.setText(R.string.transaction_notifications);
        alerts.setTextColor(ui.p.text());
        alerts.setTypeface(ui.regular);
        alerts.setTextSize(14);
        alerts.setMinHeight(ui.dp(48));
        alerts.setChecked(WalletSyncJob.alerts(owner));
        alerts.setOnCheckedChangeListener((control,enabled)->owner.setTransactionNotifications(enabled));
        ui.add(sync,alerts,8);
        description(ui,sync,"Get a private alert for new confirmed payments. Delivery depends on the next scan.");
        var privacy=ui.card(12);
        ui.add(body,privacy,Ink.SECTION_GAP);
        button(ui,privacy,owner.hidden?"Show balances":"Hide balances",EYE,false,()->owner.action("visibility"));
        description(ui,privacy,"The wallet locks when the app goes to the background.");
        ui.add(body,ui.label("Cairn Wallet "+BuildConfig.VERSION_NAME,12,ui.p.quiet(),false),Ink.SECTION_GAP);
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
        ui.add(filters,activityFilters(ui,owner.historyMode,index->{
            owner.historyMode=index;
            owner.updateActivityFilter();
        }),Ink.INLINE_GAP);
        var find=field(ui,filters,"Search transaction ID",owner.query,InputType.TYPE_CLASS_TEXT,owner::changeActivityQuery);
        find.setImeOptions(android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH);
        find.setOnEditorActionListener((view,id,event)->{if(id==android.view.inputmethod.EditorInfo.IME_ACTION_SEARCH){owner.updateActivityFilter();return true;}return false;});
    }

    static LinearLayout activityFilters(Ink ui,int selected,Consumer<Integer> onSelect){
        var bar=ui.row();
        String[] titles={"All","Sent","Received"};
        for(int i=0;i<titles.length;i++){
            int index=i;
            ui.adjacent(bar,ui.button(titles[i],null,selected==i,()->onSelect.accept(index)),true);
        }
        return bar;
    }

    private void detail(Ink ui,WalletPane pane,LinearLayout body){
        JSONObject row=owner.selected;
        var panel=box(ui,body,WalletPane.activityStatus(row));
        ui.add(panel,ui.figures(owner.hidden?"•••••":WalletPane.money(row.optString("net"))+" CRN",27,ui.p.text(),true),10);
        pane.pair(panel,"Wallet",owner.profile.optString("name"),false);
        pane.pair(panel,"Network",owner.networkTitle(),false);
        long height=row.optLong("height");
        pane.pair(panel,"Block height",height>0?Long.toString(height):"Unconfirmed",true);
        pane.pair(panel,"Confirmations",Long.toString(row.optLong("confirmations")),true);
        description(ui,panel,"Transaction ID");
        String id=row.optString("txid");ui.add(panel,ui.identifier(id),6);
        button(ui,panel,"Copy ID",COPY,true,()->owner.copy(id,"Transaction ID copied"));
        if(row.optLong("time")>0)pane.pair(panel,"Recorded at",WalletPane.activityDate(row),false);
        if(!row.optBoolean("coinbase")){
            String sender=row.optString("sender","Checking…");
            description(ui,panel,"Sender");
            if(sender.length()>100){
                ui.add(panel,ui.identifier(sender),4);
                button(ui,panel,"Copy sender",COPY,false,()->owner.copy(sender,"Sender copied"));
                if(!row.optBoolean("sent")&&!row.optString("net").startsWith("-"))
                    button(ui,panel,"Pay this address",SEND,false,()->{
                        owner.recipient=sender;
                        owner.amount="";
                        owner.sendMaximum=false;
                        owner.navigate(WalletPane.Screen.SEND);
                        owner.editFeeDraft();
                    });
            }else description(ui,panel,sender);
        }
        if(row.optBoolean("local")&&row.optLong("confirmations")==0)
            button(ui,panel,"Check payment",null,false,()->owner.checkPayment(id));
        if(row.has("fee")&&!row.isNull("fee"))
            pane.pair(panel,"Network fee",owner.hidden?"•••••":WalletPane.money(row.optString("fee"))+" CRN",true);
    }
}
