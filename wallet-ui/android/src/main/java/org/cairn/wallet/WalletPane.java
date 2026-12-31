package org.cairn.wallet;

import static org.cairn.wallet.Ink.Glyph.*;
import android.app.Activity;
import android.graphics.Color;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.AbsListView;
import android.widget.BaseAdapter;
import android.widget.ListView;
import android.view.ViewGroup;
import android.widget.TextView;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import java.time.Instant;
import java.time.ZoneId;
import java.time.format.DateTimeFormatter;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.function.Consumer;
import org.json.JSONObject;

final class WalletPane {
    enum Screen { HOME, REVIEW, LOCKED, ACTIVITY, WALLETS, NETWORK, SETTINGS, SEND, AUTHORIZE, RESULT, RECEIVE, SCANNER, SCAN_NODE, CONNECT_NODE, SETUP, TRANSACTION }
    enum NoticeTone { SUCCESS, ERROR, PROGRESS }
    record Entry(String type,String date,String grains,String status,boolean received,boolean coinbase,String txid) {}
    record Account(String name,String network,String node,String chain,String contact,String connection,
                   String available,String confirmed,String pending,String immature,String reserved,String freshness,boolean cached,
                   List<Entry> history,String amount,String fee,String total,String recipient,String issue) {
        Account withIssue(String message){return new Account(name,network,node,chain,contact,connection,available,confirmed,pending,immature,reserved,freshness,cached,history,amount,fee,total,recipient,message);}
    }
    interface Input {
        void action(String operation);
        void unlock(EditText entry);
        default boolean hasWallet(){return true;}
        default boolean walletOpen(){return hasWallet();}
        default JSONObject feeReview(){return null;}
        default boolean moreHistory(){return false;}
        default boolean loadingHistory(){return false;}
        default boolean pendingSupported(){return true;}

        default boolean retryHistory(){return false;}
        default boolean historyAvailable(){return true;}
        default boolean historyFiltered(){return false;}
        default void loadHistory(){}
        default void mount(Screen page,WalletPane pane,LinearLayout body){}
    }
    private final Activity activity;
    final Ink ui;
    private final Account a;
    private final Input input;
    private final boolean hidden;
    private final int widthCap;
    private LinearLayout root, content, navigation;
    private ScrollView scroll;
    private ListView activityList;
    private ActivityRows activityRows;
    private LinearLayout olderButton, receiveButton;
    private boolean queuedOlder;
    private TextView activityHint;
    private View pendingHistoryHint;
    record ActivityPosition(int first,int top,String txid) {
        ActivityPosition(int first,int top){this(first,top,"");}
    }
    private FrameLayout viewport;
    private View notice;
    private final boolean busy;
    private LinearLayout headerNetwork;
    private View headerDot;
    private TextView headerStatus;
    private View headerType;
    private LinearLayout transferChip;
    private TextView downRate, upRate;
    private HeaderState headerState=HeaderState.NO_NODE;
    private TextView balanceTitle, availableValue, freshnessLabel, confirmedValue, pendingValue, immatureValue, reservedValue;
    private TextView connectionNode, connectionHeight, connectionContact, connectionProblem, homeProgress;
    private LinearLayout connectionPanel, connectionSignal, recentList;
    private boolean optionalConnection;
    private final List<ActivityRow> recentRows=new ArrayList<>();
    private List<Entry> recentEntries;

    WalletPane(Activity activity,Ink ink,Account account,Input input,boolean hidden,boolean busy,int widthCap){
        this.activity=activity;ui=ink;a=account;this.input=input;this.hidden=hidden;this.widthCap=widthCap;this.busy=busy;
    }

    View build(Screen screen) {
        root=ui.column();root.setBackgroundColor(ui.p.canvas());
        var surface=new FrameLayout(activity);
        surface.addView(root,new FrameLayout.LayoutParams(-1,-1));
        ViewCompat.setOnApplyWindowInsetsListener(root,(view,insets)->{
            var bars=insets.getInsets(WindowInsetsCompat.Type.systemBars()|WindowInsetsCompat.Type.displayCutout());
            var ime=insets.getInsets(WindowInsetsCompat.Type.ime());
            int device=activity.getResources().getDisplayMetrics().widthPixels;
            int extra=widthCap>0?Math.max(0,(device-ui.dp(widthCap))/2):0;
            view.setPadding(bars.left+extra,bars.top,bars.right+extra,Math.max(bars.bottom,ime.bottom));
            setVisible(navigation,!insets.isVisible(WindowInsetsCompat.Type.ime()));
            return insets;
        });
        header();
        viewport=new FrameLayout(activity);
        root.addView(viewport,new LinearLayout.LayoutParams(-1,0,1));
        content=ui.column();
        boolean list=screen==Screen.ACTIVITY&&input.walletOpen();
        content.setPadding(ui.dp(Ink.PAGE_INSET),ui.dp(12),ui.dp(Ink.PAGE_INSET),ui.dp(list?10:18));
        if(!list){
            scroll=new ScrollView(activity);
            scroll.setFillViewport(true);scroll.setClipToPadding(false);
            viewport.addView(scroll,new FrameLayout.LayoutParams(-1,-1));
            scroll.addView(content,new ScrollView.LayoutParams(-1,-2));
        }
        tabs(switch(screen){
            case CONNECT_NODE,SCAN_NODE->Screen.NETWORK;
            case SCANNER->Screen.HOME;
            case TRANSACTION->Screen.ACTIVITY;
            case SETTINGS,NETWORK,WALLETS,ACTIVITY->screen;
            default->Screen.HOME;
        });
        switch(screen){
            case HOME->{
                if(input.walletOpen())home();
                else{input.mount(screen,this,content);connection(true);}
            }
            case REVIEW->review();
            case LOCKED->locked();
            case ACTIVITY->{input.mount(screen,this,content);if(list)buildActivity();}
            case NETWORK->input.mount(screen,this,content);
            default->input.mount(screen,this,content);
        }
        // Samsung can create the decor view only when the first content view is installed.
        surface.addOnAttachStateChangeListener(new View.OnAttachStateChangeListener() {
            @Override public void onViewAttachedToWindow(View attached) {
                attached.removeOnAttachStateChangeListener(this);
                var window=activity.getWindow();
                WindowCompat.setDecorFitsSystemWindows(window,false);
                var controller=WindowCompat.getInsetsController(window,attached);
                controller.setAppearanceLightStatusBars(!ui.dark);
                controller.setAppearanceLightNavigationBars(!ui.dark);
                root.requestApplyInsets();
            }

            @Override public void onViewDetachedFromWindow(View detached) {}
        });
        return surface;
    }

    int scrollPosition(){
        return scroll==null?0:scroll.getScrollY();
    }

    void restoreScrollPosition(int position){
        if(scroll==null||position<=0)return;
        scroll.addOnLayoutChangeListener(new View.OnLayoutChangeListener(){
            @Override public void onLayoutChange(View view,int left,int top,int right,int bottom,
                                                  int oldLeft,int oldTop,int oldRight,int oldBottom){
                view.removeOnLayoutChangeListener(this);
                view.scrollTo(0,position);
            }
        });
    }

    void notice(String message,NoticeTone tone){
        if(viewport==null)return;
        clearNotice();
        var panel=ui.card(12);
        int color=switch(tone){
            case SUCCESS->ui.p.green();
            case ERROR->ui.p.red();
            case PROGRESS->ui.p.quiet();
        };
        ui.add(panel,ui.signal(message,color,13),0);
        panel.setElevation(ui.dp(4));
        panel.setAccessibilityLiveRegion(tone==NoticeTone.ERROR?
            View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE:View.ACCESSIBILITY_LIVE_REGION_POLITE);
        var placement=new FrameLayout.LayoutParams(-1,-2,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);
        placement.bottomMargin=ui.dp(10);placement.leftMargin=ui.dp(16);placement.rightMargin=ui.dp(16);
        viewport.addView(panel,placement);
        notice=panel;
    }

    void clearNotice(){
        if(notice!=null){viewport.removeView(notice);notice=null;}
    }

    private void header() {
        var header=ui.column();
        header.setPadding(ui.dp(Ink.PAGE_INSET),ui.dp(8),ui.dp(Ink.PAGE_INSET),ui.dp(8));
        header.setBackgroundColor(ui.p.paper());
        var bar=ui.row();
        var account=ui.row();
        account.setMinimumHeight(ui.dp(48));
        account.addView(ui.mark(),new LinearLayout.LayoutParams(ui.dp(34),ui.dp(32)));
        var identity=ui.column();identity.setPadding(ui.dp(8),0,0,0);
        var wallet=ui.label(a.name,14,ui.p.text(),true);
        wallet.setMaxLines(1);wallet.setEllipsize(TextUtils.TruncateAt.END);
        ui.add(identity,ui.label("Cairn",11,ui.p.quiet(),true),0);
        ui.add(identity,wallet,3);
        ui.expand(account,identity);

        ui.clickable(account,"Choose wallet. "+a.name,ui.p.paper(),0,()->input.action("wallet-picker"));
        ui.expand(bar,account);
        var configuration=activity.getResources().getConfiguration();
        int width=widthCap>0?Math.min(widthCap,configuration.screenWidthDp):configuration.screenWidthDp;
        boolean separateTransfers=width<350||configuration.fontScale>1.3f;
        transferChip=ui.column();
        transferChip.setMinimumHeight(ui.dp(separateTransfers?44:48));
        transferChip.setGravity(Gravity.CENTER);
        downRate=transferLine(DOWNLOAD);
        upRate=transferLine(UPLOAD);
        if(separateTransfers){
            int pairWidth=ui.dp(56)+2*downRate.getLayoutParams().width;
            if(pairWidth<=ui.dp(width-2*Ink.PAGE_INSET)){
                transferChip.setOrientation(LinearLayout.HORIZONTAL);
                ((LinearLayout.LayoutParams)transferChip.getChildAt(1).getLayoutParams()).setMarginStart(ui.dp(12));
            }
        }
        ui.clickable(transferChip,"Transfer activity",ui.p.paper(),Ink.CONTROL_RADIUS,()->input.action("transfer-activity"));
        if(!separateTransfers)bar.addView(transferChip,new LinearLayout.LayoutParams(-2,-2));

        var chip=new LinearLayout.LayoutParams(-2,-2);
        chip.setMarginStart(ui.dp(4));
        headerNetwork=ui.column();
        headerNetwork.setPadding(ui.dp(4),0,ui.dp(4),0);
        headerNetwork.setMinimumHeight(ui.dp(48));
        headerNetwork.setGravity(Gravity.CENTER_VERTICAL);
        ui.add(headerNetwork,ui.label(a.network,12,ui.p.text(),true),0);
        headerDot=new View(activity);
        headerDot.setBackground(ui.surface(ui.p.quiet(),10,0));
        headerDot.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        headerStatus=ui.label(headerState.label,11,ui.p.text(),false);
        ui.add(headerNetwork,headerIndicator(headerDot,7,headerStatus),3);
        headerType=headerIndicator(ui.icon(LIGHTNING,ui.p.quiet()),12,
            ui.label("Wallet endpoint",10,ui.p.quiet(),false));
        headerType.setVisibility(View.GONE);
        ui.add(headerNetwork,headerType,2);
        ui.clickable(headerNetwork,"Chain synchronization details",ui.p.paper(),0,()->input.action("sync-details"));
        describeHeaderNetwork();
        bar.addView(headerNetwork,chip);
        ui.add(header,bar,0);
        if(separateTransfers)ui.add(header,transferChip,3);
        ui.add(root,header,0);ui.rule(root,0);
    }

    private TextView transferLine(Ink.Glyph glyph){
        var line=ui.row();
        line.addView(ui.icon(glyph,ui.p.quiet()),new LinearLayout.LayoutParams(ui.dp(14),ui.dp(14)));
        var value=ui.label("—",10,ui.p.text(),false);
        value.setTypeface(android.graphics.Typeface.MONOSPACE);
        value.setSingleLine(true);
        // Rounding just below a unit boundary can produce a four-digit rate.
        var width=new LinearLayout.LayoutParams((int)Math.ceil(value.getPaint().measureText("1000.0 KB/s")), -2);
        width.setMarginStart(ui.dp(4));
        line.addView(value,width);
        var lineSize=new LinearLayout.LayoutParams(-2,-2);
        lineSize.topMargin=ui.dp(2);
        transferChip.addView(line,lineSize);
        return value;
    }

    void setWalletEndpoint(boolean present){
        setVisible(headerType,present);
        describeHeaderNetwork();
    }

    private LinearLayout headerIndicator(View mark,int extent,TextView label){
        var row=ui.row();
        var slot=new FrameLayout(activity);
        slot.addView(mark,new FrameLayout.LayoutParams(ui.dp(extent),ui.dp(extent),Gravity.CENTER));
        row.addView(slot,new LinearLayout.LayoutParams(ui.dp(14),ui.dp(14)));
        var size=new LinearLayout.LayoutParams(-2,-2);size.setMarginStart(ui.dp(4));
        row.addView(label,size);
        return row;
    }

    static String bytes(long amount){
        if(amount<1000)return amount+" B";
        double value=amount;
        for(String suffix:List.of("KB","MB","GB","TB","PB","EB")){
            value/=1000;
            if(value<1000)return String.format(Locale.US,"%.1f %s",value,suffix);
        }
        return amount+" B";
    }

    private static String rate(JSONObject traffic,String key,String empty){
        return traffic==null||traffic.isNull(key)?empty:bytes(traffic.optLong(key))+"/s";
    }

    static String transferDetails(JSONObject status){
        if("disconnected".equals(status.optString("state")))return "Disconnected";
        JSONObject traffic=status.optJSONObject("traffic");
        if(traffic==null)return "Transfer metrics unavailable";
        return "Wallet endpoint traffic\nDownload "+rate(traffic,"downRate","Measuring…")+" · "+
            bytes(traffic.optLong("downloaded"))+" total\nUpload "+rate(traffic,"upRate","Measuring…")+" · "+
            bytes(traffic.optLong("uploaded"))+" total";
    }

    static String transferBreakdown(JSONObject status){
        var details=new StringBuilder(transferDetails(status));
        var traffic=status.optJSONObject("traffic");
        var endpoints=traffic==null?null:traffic.optJSONArray("endpoints");
        if(!"connected".equals(status.optString("state"))||endpoints==null)return details.toString();
        for(int i=0;i<endpoints.length();i++){
            var endpoint=endpoints.optJSONObject(i);
            if(endpoint==null)continue;
            details.append("\n\n").append(endpoint.optString("endpoint"));
            details.append("\nDownload ").append(rate(endpoint,"downRate","Measuring…"))
                .append(" · ").append(bytes(endpoint.optLong("downloaded"))).append(" total");
            details.append("\nUpload ").append(rate(endpoint,"upRate","Measuring…"))
                .append(" · ").append(bytes(endpoint.optLong("uploaded"))).append(" total");
        }
        return details.append("\n\nEncrypted TCP bytes for this wallet session").toString();
    }

    void updateTransfers(JSONObject status){
        if(transferChip==null)return;
        var traffic="connected".equals(status.optString("state"))?status.optJSONObject("traffic"):null;
        String down=rate(traffic,"downRate","—"),up=rate(traffic,"upRate","—");
        if(!down.contentEquals(downRate.getText()))downRate.setText(down);
        if(!up.contentEquals(upRate.getText()))upRate.setText(up);
        String description="Transfer activity. "+transferDetails(status);
        if(!TextUtils.equals(description,transferChip.getContentDescription()))transferChip.setContentDescription(description);
    }

    static String syncLabel(String phase){
        return switch(phase){
            case "downloading"->"Syncing";
            case "waiting-peers"->"Waiting for peers";
            case "stalled"->"Sync stalled";
            case "checking"->"Checking chain";
            case "caught-up"->"Peers checked";
            case "offline"->"Offline";
            default->"Sync unavailable";
        };
    }

    static String syncPhase(JSONObject status){
        var chain=status.optJSONObject("chain");
        var sync=chain==null?null:chain.optJSONObject("sync");
        return sync==null?"":sync.optString("phase");
    }

    enum HeaderState {
        CONNECTED("Connected"), SYNCING("Syncing"), WAITING("Waiting for peers"),
        WALLET_SYNCING("Wallet syncing"), WALLET_WAITING("Waiting for nodes"),
        UNLOCK_TO_RESUME("Unlock to resume"), WALLET_PAUSED("Scan paused"),
        STALLED("Sync stalled"), CHECKING_CHAIN("Checking chain"), CHAIN_OFFLINE("Chain offline"),
        OFFLINE("Offline"), RETRYING("Reconnecting"), BEHIND("Node behind"),
        CHECKING("Checking"), NO_NODE("No node");

        final String label;
        HeaderState(String label){this.label=label;}

        int dotColor(Ink.Palette palette){
            return switch(this){
                case CONNECTED,SYNCING,WAITING,STALLED,CHECKING_CHAIN,CHAIN_OFFLINE,BEHIND,WALLET_SYNCING->palette.green();
                case OFFLINE->palette.red();
                case NO_NODE->palette.quiet();
                case CHECKING,RETRYING,WALLET_WAITING,WALLET_PAUSED,UNLOCK_TO_RESUME->palette.amber();
            };
        }
    }

    static HeaderState networkHeaderState(String connection,String phase,boolean hasEndpoint){
        return switch(connection){
            case "connected"->switch(phase){
                case "downloading"->HeaderState.SYNCING;
                case "waiting-peers"->HeaderState.WAITING;
                case "stalled"->HeaderState.STALLED;
                case "checking"->HeaderState.CHECKING_CHAIN;
                case "offline"->HeaderState.CHAIN_OFFLINE;
                default->HeaderState.CONNECTED;
            };
            case "behind"->HeaderState.BEHIND;
            case "disconnected"->HeaderState.OFFLINE;
            case "retrying"->HeaderState.RETRYING;
            default->hasEndpoint?HeaderState.CHECKING:HeaderState.NO_NODE;
        };
    }

    static HeaderState walletHeaderState(String connection,String phase,boolean hasEndpoint,
                                         boolean scanPending,String scanProblem){
        if(connection.equals("connected")&&scanPending){
            return switch(scanProblem){
                case ""->HeaderState.WALLET_SYNCING;
                case "wallet-filter-quorum-unavailable"->HeaderState.WALLET_WAITING;
                case "wallet-node-behind"->HeaderState.BEHIND;
                case "wallet-checkpoint-locked"->HeaderState.UNLOCK_TO_RESUME;
                default->HeaderState.WALLET_PAUSED;
            };
        }
        return networkHeaderState(connection,phase,hasEndpoint);
    }

    void updateNetworkHeader(JSONObject status){
        if(homeProgress!=null)setText(homeProgress,homeSync(status));
        if(headerNetwork==null)return;
        JSONObject scan=status.optJSONObject("walletSync");
        boolean pending=scan!=null&&Boolean.FALSE.equals(scan.opt("complete"));
        String problem=scan==null||scan.isNull("problem")?"":scan.optString("problem","");
        HeaderState state=walletHeaderState(status.optString("state"),syncPhase(status),hasHeaderEndpoint(),pending,problem);
        if(state==headerState)return;
        headerState=state;
        headerDot.setBackground(ui.surface(state.dotColor(ui.p),10,0));
        headerStatus.setText(state.label);
        describeHeaderNetwork();
    }

    private boolean hasHeaderEndpoint(){
        return headerType!=null&&headerType.getVisibility()==View.VISIBLE;
    }

    private void describeHeaderNetwork(){
        if(headerNetwork!=null)headerNetwork.setContentDescription(a.network+", "+headerState.label+
            (hasHeaderEndpoint()?", Wallet endpoint":"")+". Chain synchronization details");
    }

    static void setText(TextView view,String value){
        if(view!=null&&!value.contentEquals(view.getText()))view.setText(value);
    }

    static void setVisible(View view,boolean visible){
        if(view==null)return;
        int state=visible?View.VISIBLE:View.GONE;
        if(view.getVisibility()!=state)view.setVisibility(state);
    }

    private void tabs(Screen selected){
        navigation=ui.column();
        ui.rule(navigation,0);
        var bar=ui.row();bar.setPadding(ui.dp(7),ui.dp(5),ui.dp(7),ui.dp(5));bar.setBackgroundColor(ui.p.paper());
        record Item(Screen screen,String label,Ink.Glyph icon){}
        for(var item:List.of(new Item(Screen.HOME,"Home",GRID),new Item(Screen.ACTIVITY,"Activity",LIST),new Item(Screen.WALLETS,"Wallets",WALLET),new Item(Screen.NETWORK,"Network",NETWORK),new Item(Screen.SETTINGS,"Settings",GEAR))){
            var tab=ui.column();tab.setGravity(Gravity.CENTER);tab.setMinimumHeight(ui.dp(54));
            int state=item.screen==selected?ui.p.teal():ui.p.quiet();
            tab.addView(ui.icon(item.icon,state),new LinearLayout.LayoutParams(ui.dp(21),ui.dp(21)));
            var label=ui.label(item.label,11,state,item.screen==selected);label.setGravity(Gravity.CENTER);label.setMaxLines(2);ui.add(tab,label,4);
            tab.setSelected(item.screen==selected);
            ui.clickable(tab,item.label,item.screen==selected?ui.p.selected():ui.p.paper(),0,()->input.action(item.screen.name()));
            var slot=new LinearLayout.LayoutParams(0,-2,1);slot.setMarginStart(ui.dp(2));slot.setMarginEnd(ui.dp(2));
            bar.addView(tab,slot);
        }
        ui.add(navigation,bar,0);
        ui.add(root,navigation,0);
    }

    private void home(){
        var balance=ui.card(12);
        balance.setBackground(ui.surface(ui.p.balanceFill(),Ink.CARD_RADIUS,ui.p.line()));
        var heading=ui.row();
        balanceTitle=ui.label(a.cached?"Last known available":"Available balance",14,ui.p.balanceQuiet(),true);
        ui.expand(heading,balanceTitle);
        var eye=ui.iconButton(hidden?CLOSED_EYE:EYE,hidden?"Show balances":"Hide balances",()->input.action("visibility"));
        heading.addView(eye,new LinearLayout.LayoutParams(ui.dp(44),ui.dp(44)));
        ui.add(balance,heading,0);
        var amount=amountRow(display(a.available),33,ui.p.balanceInk(),ui.p.balanceQuiet());
        availableValue=(TextView)amount.getChildAt(0);
        ui.add(balance,amount,0);
        freshnessLabel=ui.label(a.freshness,12,ui.p.balanceQuiet(),false);
        ui.add(balance,freshnessLabel,5);
        ui.rule(balance,8);
        var first=ui.row();
        confirmedValue=balanceCell(first,"Confirmed",a.confirmed);
        pendingValue=balanceCell(first,"Pending",a.pending);
        ui.add(balance,first,0);
        var second=ui.row();
        immatureValue=balanceCell(second,"Waiting for maturity",a.immature);
        reservedValue=balanceCell(second,"Reserved",a.reserved);
        ui.add(balance,second,6);
        ui.add(content,balance,0);

        var payments=ui.column();
        boolean spacious=activity.getResources().getConfiguration().fontScale<=1.2f
            && activity.getResources().getConfiguration().screenWidthDp>=360
            && (widthCap==0||widthCap>=360);
        if(spacious){
            var row=ui.row();
            addPayment(row,"Send",SEND,true,"SEND",true);
            addPayment(row,"Receive",RECEIVE,false,"RECEIVE",true);
            addPayment(row,"Scan",SCAN,false,"SCANNER",true);
            ui.add(payments,row,0);
        }else{
            addPayment(payments,"Send CRN",SEND,true,"SEND",false);
            addPayment(payments,"Receive CRN",RECEIVE,false,"RECEIVE",false);
            addPayment(payments,"Scan",SCAN,false,"SCANNER",false);
        }
        ui.add(content,payments,9);
        var panel=ui.card(10);
        var row=ui.row();
        row.addView(ui.icon(NETWORK,ui.p.teal()),new LinearLayout.LayoutParams(ui.dp(16),ui.dp(16)));
        connectionNode=ui.label(a.node,13,ui.p.text(),true);
        connectionNode.setMaxLines(2);
        connectionNode.setEllipsize(TextUtils.TruncateAt.END);
        ui.adjacent(row,connectionNode,true);
        var detail=ui.label("Sync details",12,ui.p.teal(),true);
        detail.setMinimumHeight(ui.dp(44));detail.setGravity(Gravity.CENTER);
        ui.clickable(detail,"Sync details",ui.p.paper(),0,()->input.action("sync-details"));
        ui.adjacent(row,detail,false);
        ui.add(panel,row,0);
        homeProgress=ui.label(a.chain,12,ui.p.quiet(),false);
        ui.add(panel,homeProgress,0);
        connectionProblem=ui.label("",12,ui.p.amber(),false);
        ui.add(panel,connectionProblem,5);
        setVisible(connectionProblem,false);
        ui.add(content,panel,9);
        recentActivity();
    }

    private TextView balanceCell(LinearLayout row,String label,String value){
        var cell=ui.column();
        ui.add(cell,ui.label(label,12,ui.p.balanceQuiet(),false),0);
        var amount=ui.figures(display(value),15,ui.p.balanceInk(),true);
        ui.add(cell,amount,3);
        ui.adjacent(row,cell,true);
        return amount;
    }

    static String homeSync(JSONObject status){
        var chain=status.optJSONObject("chain");
        String height=chain!=null&&!chain.isNull("height")?"Height "+chain.optLong("height"):"";
        if(!status.optString("state").equals("connected"))
            return height.isEmpty()?"Waiting for a connection":"Last known · "+height;
        var scan=status.optJSONObject("walletSync");
        if(scan==null)
            return height.isEmpty()?"Waiting for node height":"Node "+height;
        if(scan.optString("problem").equals("wallet-checkpoint-locked"))return "Unlock to resume the encrypted checkpoint";
        if(scan.optString("problem").equals("wallet-node-behind"))
            return "Node behind · "+height+(scan.isNull("previousVerifiedHeight")?"":" · Previously verified "+scan.optLong("previousVerifiedHeight"));
        String problem=scan.optString("problem","");
        if(!problem.isEmpty())return switch(problem){
            case "wallet-filter-quorum-unavailable"->"Waiting for another wallet-sync node";
            case "wallet-history-pruned"->"History unavailable · Connect to a full node";
            case "wallet-filter-scan-unavailable"->"Scan unavailable · Check the connection";
            default->"Check sync details";
        };
        if(height.isEmpty()||scan.isNull("verifiedHeight")||scan.isNull("scannedHeight"))
            return height.isEmpty()?"Waiting for node height":"Node "+height;
        String text=progressLabel(chain.optLong("height"),scan.optLong("verifiedHeight"),scan.optLong("scannedHeight"),scan.optBoolean("complete"));
        if(scan.optInt("backgroundTotal")>scan.optInt("backgroundSynced")&&!scan.isNull("backgroundSynced"))
            text+=" · Other wallets "+scan.optInt("backgroundSynced")+"/"+scan.optInt("backgroundTotal");
        return text;
    }

    static String progressLabel(long tip,long verified,long scanned,boolean complete){
        if(scanned<0||verified<scanned||tip<verified)return "Checking wallet status";
        long verify=tip-verified,scan=tip-scanned;
        if(scan==0)return complete?"Wallet synced":"Checking wallet status";
        if(verify==0)return scan==1?"1 block to scan":scan+" blocks to scan";
        return (verify==1?"1 block":verify+" blocks")+" to verify · "+scan+" to scan";
    }

    void updateWallet(JSONObject balance,String freshness,boolean cached){
        setText(balanceTitle,cached?"Last known available":"Available balance");
        setText(freshnessLabel,freshness);
        if(availableValue==null)return;
        setText(availableValue,display(balance==null?"":balance.optString("spendable")));
        setText(confirmedValue,display(balance==null?"":balance.optString("confirmed")));
        setText(pendingValue,display(balance==null?"":balance.optString("unconfirmed")));
        setText(immatureValue,display(balance==null?"":balance.optString("immature")));
        setText(reservedValue,display(balance==null?"":balance.optString("reserved")));
    }

    private void addPayment(LinearLayout panel,String title,Ink.Glyph icon,boolean primary,String operation,boolean inline){
        var button=ui.button(title,icon,primary,()->input.action(operation));
        if(inline){
            ui.adjacent(panel,button,true);
        }else{
            ui.add(panel,button,6);
        }
    }

    LinearLayout connection(boolean showDetails){
        var panel=ui.card(12);
        connectionPanel=panel;
        optionalConnection=showDetails&&input.walletOpen();
        var headline=ui.row();
        connectionNode=ui.label(a.node,15,ui.p.text(),true);
        connectionNode.setMaxLines(2);
        connectionNode.setEllipsize(TextUtils.TruncateAt.END);
        ui.expand(headline,connectionNode);
        connectionSignal=ui.signal(a.connection,connectionTone(a.connection),13);
        ui.adjacent(headline,connectionSignal,false);
        ui.add(panel,headline,0);
        connectionHeight=ui.figures(a.chain,13,ui.p.text(),false);
        ui.add(panel,connectionHeight,5);
        var summary=ui.row();
        connectionContact=ui.label(a.contact,12,ui.p.quiet(),false);
        ui.expand(summary,connectionContact);
        if(showDetails){
            var detail=ui.label("Network details",12,ui.p.teal(),true);
            detail.setMinimumHeight(ui.dp(44));detail.setGravity(Gravity.CENTER);
            ui.clickable(detail,"Network details",ui.p.paper(),0,()->input.action("NETWORK"));
            ui.adjacent(summary,detail,false);
        }
        ui.add(panel,summary,showDetails?1:6);
        connectionProblem=ui.label("",12,ui.p.amber(),false);
        connectionProblem.setVisibility(View.GONE);
        ui.add(panel,connectionProblem,6);
        ui.add(content,panel,showDetails?14:0);
        setVisible(panel,!optionalConnection||!a.connection.equals("Connected"));
        return panel;
    }

    private int connectionTone(String label){
        return switch(label){
            case "Connected"->ui.p.green();
            case "Connection lost"->ui.p.red();
            case "Node not configured"->ui.p.quiet();
            default->ui.p.amber();
        };
    }

    void updateConnectionSummary(String label,String name,String height,String contact,String problem){
        if(homeProgress!=null){
            setText(connectionNode,name);
            String message=problem.isEmpty()&&!label.equals("Connected")?label:problem;
            setText(connectionProblem,message);
            setVisible(connectionProblem,!message.isEmpty());
            return;
        }
        if(connectionPanel==null)return;
        var signalText=(TextView)connectionSignal.getChildAt(1);
        if(!label.contentEquals(signalText.getText())){
            signalText.setText(label);
            connectionSignal.getChildAt(0).setBackground(ui.surface(connectionTone(label),10,0));
        }
        setText(connectionNode,name);setText(connectionHeight,height);setText(connectionContact,contact);
        setText(connectionProblem,problem);
        setVisible(connectionProblem,!problem.isEmpty());
        setVisible(connectionPanel,!optionalConnection||!label.equals("Connected"));
    }

    private void recentActivity(){
        var bar=ui.row();
        ui.expand(bar,ui.label("Recent activity",17,ui.p.text(),true));
        var all=ui.label("View all activity",12,ui.p.teal(),true);
        all.setGravity(Gravity.CENTER_VERTICAL);all.setMinimumHeight(ui.dp(44));
        ui.clickable(all,"View all activity",ui.p.canvas(),0,()->input.action("ACTIVITY"));
        ui.adjacent(bar,all,false);
        ui.add(content,bar,5);
        recentList=ui.card(9);
        ui.add(content,recentList,1);
        updateRecent(a.history);
    }

    void updateRecent(List<Entry> history){
        if(recentList==null)return;
        var head=history.subList(0,Math.min(3,history.size()));
        if(head.equals(recentEntries))return;
        if(recentEntries==null||head.size()!=recentRows.size()){
            recentList.removeAllViews();recentRows.clear();
            for(int i=0;i<head.size();i++){
                if(i>0)ui.rule(recentList,9);
                var row=new ActivityRow();recentRows.add(row);ui.add(recentList,row,0);
            }
            if(head.isEmpty()){
                ui.add(recentList,ui.label("Transactions will appear here after the wallet refreshes.",13,ui.p.quiet(),false),0);
                ui.add(recentList,ui.button("Receive CRN",RECEIVE,false,()->input.action("RECEIVE")),9);
            }
        }
        for(int i=0;i<head.size();i++)recentRows.get(i).bind(head.get(i));
        recentEntries=List.copyOf(head);
    }

    private void buildActivity(){
        activityList=new ListView(activity);
        activityList.setDivider(null);
        activityList.setClipToPadding(false);
        ui.add(content,ui.label("Activity",19,ui.p.text(),true),6);
        pendingHistoryHint=ui.signal("This node reports confirmed activity and locally known sends. Connect to a current node to see incoming pending transfers.",ui.p.amber(),13);
        ui.add(content,pendingHistoryHint,6);
        activityList.addHeaderView(content,null,false);
        var activityFooter=ui.column();
        activityFooter.setPadding(ui.dp(Ink.PAGE_INSET),ui.dp(10),ui.dp(Ink.PAGE_INSET),ui.dp(24));
        activityHint=ui.label("",13,ui.p.quiet(),false);
        activityHint.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        ui.add(activityFooter,activityHint,0);
        olderButton=ui.button("Load older transactions",null,false,input::loadHistory);
        ui.add(activityFooter,olderButton,6);
        receiveButton=ui.button("Receive CRN",RECEIVE,false,()->input.action("RECEIVE"));
        ui.add(activityFooter,receiveButton,6);
        activityList.addFooterView(activityFooter,null,false);
        activityRows=new ActivityRows();
        activityRows.entries=a.history;
        activityList.setAdapter(activityRows);
        activityList.setOnScrollListener(new AbsListView.OnScrollListener(){
            @Override public void onScrollStateChanged(AbsListView view,int state){}
            @Override public void onScroll(AbsListView view,int first,int shown,int total){
                if(!queuedOlder&&ActivityPagination.nearEnd(first,shown,total)&&input.moreHistory()&&
                    !input.loadingHistory()&&!input.retryHistory()){
                    queuedOlder=true;
                    activityList.post(()->{
                        queuedOlder=false;
                        if(activityList.isAttachedToWindow()&&!input.retryHistory())input.loadHistory();
                    });
                }
            }
        });
        viewport.addView(activityList,new FrameLayout.LayoutParams(-1,-1));
        historyFooter();
    }

    ActivityPosition activityPosition(){
        if(activityList==null||activityList.getChildCount()==0)return new ActivityPosition(0,0);
        int first=activityList.getFirstVisiblePosition();
        Object row=activityList.getItemAtPosition(first);
        String txid=row instanceof Entry entry?entry.txid():"";
        return new ActivityPosition(first,activityList.getChildAt(0).getTop(),txid);
    }

    void restoreActivity(ActivityPosition position){
        if(activityList==null)return;
        int anchor=ActivityPagination.findTransaction(activityRows.entries,position.txid());
        int first=anchor<0?Math.min(position.first(),activityList.getCount()-1)
            :anchor+activityList.getHeaderViewsCount();
        activityList.setSelectionFromTop(first,position.top());
    }

    void updateHistory(List<Entry> entries){
        replaceHistory(entries,true);
    }

    void filterHistory(List<Entry> entries){
        replaceHistory(entries,false);
    }

    private void replaceHistory(List<Entry> entries,boolean preservePosition){
        if(activityList==null)return;
        if(!activityRows.entries.equals(entries)){
            var position=activityPosition();
            activityRows.entries=entries;
            activityRows.notifyDataSetChanged();
            // The filter field belongs to the list header. Repositioning while
            // it has focus can dismiss the keyboard and discard the cursor.
            if(preservePosition&&position.first()>0)restoreActivity(position);
            else if(position.first()>0)restoreActivity(new ActivityPosition(0,0));
        }
        historyFooter();
    }

    private void historyFooter(){
        int warning=input.pendingSupported()?View.GONE:View.VISIBLE;
        if(pendingHistoryHint.getVisibility()!=warning)pendingHistoryHint.setVisibility(warning);
        String note=input.loadingHistory()?"Loading transactions…":input.retryHistory()?"Couldn’t load older transactions.":
            !input.historyAvailable()?"Activity unavailable until the wallet refreshes.":
            !activityRows.entries.isEmpty()?"":input.historyFiltered()?"No matches in the loaded activity.":"No transactions yet.";
        if(!note.contentEquals(activityHint.getText()))activityHint.setText(note);
        activityHint.setVisibility(note.isEmpty()?View.GONE:View.VISIBLE);
        olderButton.setVisibility(input.moreHistory()&&!input.loadingHistory()?View.VISIBLE:View.GONE);
        receiveButton.setVisibility(input.historyAvailable()&&!input.historyFiltered()&&
            activityRows.entries.isEmpty()&&!input.moreHistory()?View.VISIBLE:View.GONE);
    }

    private final class ActivityRows extends BaseAdapter {
        List<Entry> entries=List.of();
        @Override public int getCount(){return entries.size();}
        @Override public Entry getItem(int position){return entries.get(position);}
        @Override public long getItemId(int position){return position;}
        @Override public View getView(int position,View recycled,ViewGroup parent){
            ActivityRow row=recycled instanceof ActivityRow existing?existing:new ActivityRow();
            if(recycled==null)row.setPadding(ui.dp(Ink.PAGE_INSET+10),ui.dp(8),ui.dp(Ink.PAGE_INSET+10),ui.dp(8));
            row.bind(getItem(position));
            return row;
        }
    }

    private final class ActivityRow extends LinearLayout {
        private final FrameLayout direction;
        private final TextView title, date, amount, state;
        private Entry entry;
        private Ink.Glyph glyph;

        ActivityRow(){
            super(activity);
            setGravity(Gravity.CENTER_VERTICAL);setMinimumHeight(ui.dp(48));
            direction=new FrameLayout(activity);
            direction.setPadding(ui.dp(7),ui.dp(7),ui.dp(7),ui.dp(7));
            direction.setBackground(ui.surface(ui.p.layer(),8,0));
            var size=new LinearLayout.LayoutParams(ui.dp(35),ui.dp(35));
            size.setMarginEnd(ui.dp(8));addView(direction,size);
            var main=ui.column();
            title=ui.label("",13,ui.p.text(),true);ui.add(main,title,0);
            date=ui.label("",11,ui.p.quiet(),false);
            date.setMaxLines(1);date.setEllipsize(TextUtils.TruncateAt.END);
            ui.add(main,date,4);ui.expand(this,main);
            var right=ui.column();right.setGravity(Gravity.END);
            amount=ui.figures("",13,ui.p.text(),true);
            amount.setGravity(Gravity.END);
            amount.setMaxLines(1);
            amount.setAutoSizeTextTypeUniformWithConfiguration(9,13,1,android.util.TypedValue.COMPLEX_UNIT_SP);
            int numberHeight=Math.max(ui.dp(20),(int)Math.ceil(amount.getTextSize()*1.45));
            right.addView(amount,new LinearLayout.LayoutParams(-1,numberHeight));
            state=ui.label("",11,ui.p.quiet(),false);
            var status=new LinearLayout.LayoutParams(-2,-2);status.topMargin=ui.dp(4);
            right.addView(state,status);
            var middle=(LinearLayout.LayoutParams)main.getLayoutParams();
            middle.weight=0.55f;middle.setMarginEnd(ui.dp(6));
            addView(right,new LinearLayout.LayoutParams(0,-2,0.45f));
            ui.clickable(this,"Transaction",ui.p.paper(),0,()->{
                if(entry!=null&&!entry.txid.isEmpty())input.action("transaction:"+entry.txid);
            });
        }

        void bind(Entry next){
            if(next.equals(entry))return;
            entry=next;
            Ink.Glyph nextGlyph=entry.coinbase?REWARD:entry.received?RECEIVE:SEND;
            if(nextGlyph!=glyph){
                glyph=nextGlyph;
                int tint=entry.coinbase?ui.p.amber():entry.received?ui.p.green():ui.p.red();
                direction.removeAllViews();
                direction.addView(ui.icon(glyph,tint),new FrameLayout.LayoutParams(-1,-1));
            }
            title.setText(entry.type);date.setText(entry.date);state.setText(entry.status);
            amount.setText(hidden?"•••••":(entry.received?"+":"")+money(entry.grains));
            setContentDescription(entry.type+", "+entry.date+", "+
                (hidden?"amount hidden":amount.getText()+" CRN")+", "+entry.status);
            setClickable(!entry.txid.isEmpty());setFocusable(!entry.txid.isEmpty());
        }
    }


    void paymentRecipients(LinearLayout details,JSONObject review){
        var rows=review==null?null:review.optJSONArray("recipients");
        if(rows==null||rows.length()<=1){
            ui.add(details,ui.identifier(a.recipient),6);
            return;
        }
        for(int i=0;i<rows.length();i++){
            var row=rows.optJSONObject(i);
            if(row==null)continue;
            ui.rule(details,8);
            pair(details,"Recipient "+(i+1),display(row.optString("amount"))+" CRN",true);
            ui.add(details,ui.identifier(row.optString("address")),5);
        }
    }

    private void review(){
        var header=ui.row();
        ui.expand(header,ui.sectionTitle("Review payment",21));
        header.addView(ui.label("Step 2 of 3",13,ui.p.quiet(),false));
        ui.add(content,header,2);
        var details=ui.card(12);
        pair(details,a.network,a.name,false);
        ui.rule(details,8);
        if(input.feeReview()!=null&&input.feeReview().optJSONArray("recipients")!=null&&input.feeReview().optJSONArray("recipients").length()>1){
            paymentRecipients(details,input.feeReview());
        }else{
        ui.add(details,ui.label("Recipient address",13,ui.p.quiet(),true),0);
        var addressRow=ui.row();
        ui.expand(addressRow,ui.identifier(a.recipient));
        addressRow.addView(ui.iconButton(COPY,"Copy recipient address",()->input.action("copy-recipient")));
        ui.add(details,addressRow,8);
        }
        ui.add(content,details,Ink.SECTION_GAP);

        var totals=ui.card(12);
        totals.setBackground(ui.surface(ui.p.balanceFill(),Ink.CARD_RADIUS,0));
        ui.add(totals,ui.label("Total debit",14,ui.p.balanceQuiet(),true),0);
        ui.add(totals,amountRow(display(a.total),28,ui.p.balanceInk(),ui.p.balanceQuiet()),6);
        ui.rule(totals,8);
        var feeReview=input.feeReview();
        pair(totals,feeReview!=null&&feeReview.optBoolean("maximum")?"Maximum":"You send",display(a.amount)+" CRN",true);
        pair(totals,"Network fee",display(a.fee)+" CRN",true);
        if(feeReview!=null){
            if(!feeReview.isNull("inputs"))pair(totals,"Inputs used",feeReview.optInt("inputs")+" of 256",false);
            var selection=feeReview.optJSONObject("feeSelection");
            if(selection!=null){
                String priority=selection.optString("priority");
                if(!priority.isEmpty())pair(totals,"Fee option",Character.toUpperCase(priority.charAt(0))+priority.substring(1),false);
                if(!feeReview.isNull("feeRate"))pair(totals,"Effective fee rate",display(feeReview.optString("feeRate"))+" CRN/kB",false);
                int blocks=selection.optInt("targetBlocks",0);
                String target=blocks==0?"Unavailable":blocks+(blocks==1?" block":" blocks")+
                    (selection.optBoolean("provisional")?" · provisional":" · about "+((selection.optLong("targetSeconds")+59)/60)+" min");
                pair(totals,"Confirmation target",target,false);
                String warning=selection.isNull("warning")?"":selection.optString("warning");
                if(!warning.isEmpty())ui.add(totals,ui.signal(warning,ui.p.quiet(),13),8);
            }
        }
        ui.add(content,totals,Ink.SECTION_GAP);
        if(!a.issue.isEmpty())ui.add(content,ui.signal(a.issue,ui.p.red(),13),9);
        var actions=ui.row();
        ui.adjacent(actions,ui.button("Edit",null,false,()->input.action("SEND")),false);
        ui.adjacent(actions,ui.button("Continue to authorization",null,true,()->input.action("AUTHORIZE")),true);
        ui.add(content,actions,Ink.SECTION_GAP);
    }

    private LinearLayout amountRow(String amount,int size,int foreground,int unitColor){
        var row=ui.row();
        var value=ui.figures(amount,size,foreground,true);
        value.setMaxLines(1);
        value.setAutoSizeTextTypeUniformWithConfiguration(16,size,1,android.util.TypedValue.COMPLEX_UNIT_SP);
        ui.expand(row,value);
        var ticker=ui.label("CRN",13,unitColor,true);
        ticker.setSingleLine(true);
        ticker.setPaddingRelative(ui.dp(8),0,0,0);
        row.addView(ticker);
        return row;
    }

    TextView pair(LinearLayout panel,String key,String value,boolean financial){
        var row=ui.row();
        ui.expand(row,ui.label(key,13,ui.p.quiet(),false));
        var description=financial?ui.figures(value,13,ui.p.text(),true):ui.label(value,13,ui.p.text(),true);
        description.setGravity(Gravity.END);
        var valueSpace=new LinearLayout.LayoutParams(0,-2,financial?1.4f:1.5f);
        valueSpace.setMarginStart(ui.dp(8));row.addView(description,valueSpace);
        ui.add(panel,row,7);
        return description;
    }

    private void locked(){
        content.setGravity(Gravity.CENTER);
        var frame=ui.card(20);
        var brand=ui.row();
        brand.setGravity(Gravity.CENTER);
        brand.addView(ui.mark(),new LinearLayout.LayoutParams(ui.dp(42),ui.dp(36)));
        var mark=ui.label("CAIRN",18,ui.p.text(),true);mark.setPadding(ui.dp(8),0,0,0);brand.addView(mark);
        ui.add(frame,brand,0);
        ui.add(frame,centered("Unlock wallet",27,ui.p.text(),true),14);
        ui.add(frame,centered(a.name,14,ui.p.quiet(),false),7);
        var network=ui.signal(a.network,ui.p.quiet(),12);
        network.setGravity(Gravity.CENTER);
        ui.add(frame,network,7);
        var entry=password(frame,"Wallet password",true);
        if(!a.issue.isEmpty()){
            var error=ui.signal(a.issue,ui.p.red(),13);
            error.setGravity(Gravity.CENTER);
            ui.add(frame,error,8);
        }
        ui.add(frame,ui.button(busy?"Verifying password…":"Unlock",LOCK,true,()->{if(!busy)input.unlock(entry);}),12);
        var choice=ui.row();
        choice.setGravity(Gravity.CENTER);
        choice.addView(ui.button("Switch wallet",null,false,()->input.action("wallet-picker")));
        ui.add(frame,choice,8);
        boolean wide=widthCap<=0&&activity.getResources().getConfiguration().screenWidthDp>=480;
        var size=new LinearLayout.LayoutParams(wide?ui.dp(420):-1,-2);
        content.addView(frame,size);
    }

    private TextView centered(String text,float size,int color,boolean strong){
        return ui.centered(text,size,color,strong);
    }

    EditText password(LinearLayout parent,String name){return password(parent,name,false);}

    private EditText password(LinearLayout parent,String name,boolean center) {
        var field=ui.password(parent,name,center);
        if(center)field.setOnEditorActionListener((text,id,event)->{
            if(id!=EditorInfo.IME_ACTION_GO||busy)return false;
            input.unlock(field);
            return true;
        });
        return field;
    }

    private String display(String value){return hidden?"•••••":money(value);}

    static String money(String grains){
        if(grains==null || grains.isEmpty() || grains.length()>17)return "—";
        try{
            long exact=Long.parseLong(grains);
            long magnitude=Math.abs(exact);
            String fraction=String.format(Locale.US,"%08d",magnitude%100_000_000);
            int length=fraction.length();while(length>2 && fraction.charAt(length-1)=='0')length--;
            return (exact<0?"−":"")+String.format(Locale.US,"%,d",magnitude/100_000_000)+"."+fraction.substring(0,length);
        }catch(NumberFormatException error){return "—";}
    }

    static List<Entry> parseActivity(JSONObject history){
        return parseActivityRows(history==null?null:history.optJSONArray("entries"));
    }

    static List<Entry> parseActivityRows(org.json.JSONArray rows){
        if(rows==null)return List.of();
        var list=new ArrayList<Entry>(rows.length());
        for(int i=0;i<rows.length();i++){
            var item=rows.optJSONObject(i);if(item==null)continue;
            String net=item.optString("net");
            boolean received=!item.optBoolean("sent")&&!net.startsWith("-");
            boolean coinbase=item.optBoolean("coinbase");
            String title=coinbase?"Mining reward":received?"Received CRN":"Sent CRN";
            String date=activityDate(item);
            list.add(new Entry(title,date,net,activityStatus(item),received,coinbase,item.optString("txid")));
        }
        return list;
    }

    static String activityDate(JSONObject item){
        return activityDate(item.optLong("time"),item.optLong("height"));
    }

    static String activityDate(long time,long height){
        if(time<=0||time>253402300799L)return height>0?"Block "+height:"—";
        return DateTimeFormatter.ofPattern("MMM d · HH:mm",Locale.getDefault()).withZone(ZoneId.systemDefault())
            .format(Instant.ofEpochSecond(time));
    }

    static String activityStatus(JSONObject item){
        return switch(item.optString("status")){
            case "immature"->"Immature";
            case "replaced"->"Replaced";
            case "conflicting"->"Conflicting";
            case "unknown"->"Unknown";
            default->item.optLong("confirmations")==0?"Pending":"Confirmed";
        };
    }
}
