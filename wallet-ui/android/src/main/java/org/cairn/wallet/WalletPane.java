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
import java.math.BigInteger;
import java.time.Instant;
import java.time.ZoneOffset;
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
                   String available,String confirmed,String pending,String immature,String reserved,String freshness,
                   List<Entry> history,String amount,String fee,String total,String recipient,String issue) {
        Account withIssue(String message){return new Account(name,network,node,chain,contact,connection,available,confirmed,pending,immature,reserved,freshness,history,amount,fee,total,recipient,message);}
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
    private LinearLayout root, content;
    private ScrollView scroll;
    private ListView activityList;
    private ActivityRows activityRows;
    private LinearLayout olderButton, receiveButton;
    private boolean queuedOlder;
    private TextView activityHint;
    private View pendingHistoryHint;
    record ActivityPosition(int first,int top) {}
    private FrameLayout viewport;
    private View notice;
    private final boolean busy;
    private LinearLayout headerNetwork;
    private View headerStatus;
    private View headerType;
    private LinearLayout transferChip;
    private TextView downRate, upRate;
    private String shownConnection;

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
        var bar=ui.row();bar.setPadding(ui.dp(Ink.PAGE_INSET),ui.dp(8),ui.dp(Ink.PAGE_INSET),ui.dp(8));
        bar.setBackgroundColor(ui.p.paper());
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
        var chip=new LinearLayout.LayoutParams(-2,-2);
        chip.setMarginStart(ui.dp(8));chip.setMarginEnd(ui.dp(7));
        headerNetwork=ui.column();
        ui.add(headerNetwork,ui.label(a.network,12,ui.p.text(),true),0);
        updateConnection(a.connection);
        bar.addView(headerNetwork,chip);
        transferChip=ui.column();transferChip.setMinimumHeight(ui.dp(48));
        transferChip.setGravity(Gravity.CENTER);
        boolean showRates=activity.getResources().getConfiguration().screenWidthDp>=400;
        downRate=transferLine(DOWNLOAD,showRates);
        upRate=transferLine(UPLOAD,showRates);
        ui.clickable(transferChip,"Transfer activity",ui.p.paper(),Ink.CONTROL_RADIUS,()->input.action("transfer-activity"));
        bar.addView(transferChip,new LinearLayout.LayoutParams(ui.dp(showRates?95:48),-2));
        ui.add(root,bar,0);ui.rule(root,0);
    }

    private TextView transferLine(Ink.Glyph glyph,boolean showRate){
        var line=ui.row();
        line.addView(ui.icon(glyph,ui.p.quiet()),new LinearLayout.LayoutParams(ui.dp(14),ui.dp(14)));
        var value=ui.label("—",10,ui.p.text(),false);
        value.setTypeface(android.graphics.Typeface.MONOSPACE);
        value.setSingleLine(true);
        if(showRate){
            var width=new LinearLayout.LayoutParams(ui.dp(70),-2);
            width.setMarginStart(ui.dp(4));
            line.addView(value,width);
        }
        ui.add(transferChip,line,2);
        return value;
    }

    void setWalletEndpoint(boolean present){
        if(headerNetwork==null||!present||headerType!=null)return;
        headerType=headerIndicator(ui.icon(LIGHTNING,ui.p.quiet()),12,"Wallet endpoint",10,ui.p.quiet());
        ui.add(headerNetwork,headerType,3);
    }

    private LinearLayout headerIndicator(View mark,int extent,String text,int textSize,int color){
        var row=ui.row();
        var slot=new FrameLayout(activity);
        slot.addView(mark,new FrameLayout.LayoutParams(ui.dp(extent),ui.dp(extent),Gravity.CENTER));
        row.addView(slot,new LinearLayout.LayoutParams(ui.dp(14),ui.dp(14)));
        var size=new LinearLayout.LayoutParams(-2,-2);size.setMarginStart(ui.dp(4));
        row.addView(ui.label(text,textSize,color,false),size);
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

    void updateTransfers(JSONObject status){
        if(transferChip==null)return;
        var traffic="connected".equals(status.optString("state"))?status.optJSONObject("traffic"):null;
        String down=rate(traffic,"downRate","—"),up=rate(traffic,"upRate","—");
        if(!down.contentEquals(downRate.getText()))downRate.setText(down);
        if(!up.contentEquals(upRate.getText()))upRate.setText(up);
        transferChip.setContentDescription("Transfer activity. "+transferDetails(status));
    }

    void updateConnection(String connection){
        if(headerNetwork==null||connection.equals(shownConnection))return;
        shownConnection=connection;
        String state=switch(connection){
            case "Connected"->"Connected";
            case "Connection lost"->"Offline";
            case "Reconnecting"->"Reconnecting";
            case "Node is behind"->"Node behind";
            default->"No node";
        };
        int color=switch(state){
            case "Connected"->ui.p.green();
            case "Offline"->ui.p.red();
            case "Node behind","Reconnecting"->ui.p.amber();
            default->ui.p.quiet();
        };
        if(headerStatus!=null)headerNetwork.removeView(headerStatus);
        var dot=new View(activity);
        dot.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        dot.setBackground(ui.surface(color,10,0));
        headerStatus=headerIndicator(dot,7,state,11,ui.p.text());
        if(headerType!=null)headerNetwork.removeView(headerType);
        ui.add(headerNetwork,headerStatus,4);
        if(headerType!=null)ui.add(headerNetwork,headerType,3);
    }

    private void tabs(Screen selected){
        ui.rule(root,0);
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
        ui.add(root,bar,0);
    }

    private void home(){
        ui.add(content,ui.sectionTitle("Your account",27),0);
        var balance=ui.card(14);
        balance.setBackground(ui.surface(ui.p.balanceFill(),Ink.CARD_RADIUS,0));
        var heading=ui.row();
        ui.expand(heading,ui.label("Available balance",14,ui.p.balanceQuiet(),true));
        var eye=ui.iconButton(hidden?CLOSED_EYE:EYE,hidden?"Show balances":"Hide balances",()->input.action("visibility"));
        heading.addView(eye,new LinearLayout.LayoutParams(ui.dp(44),ui.dp(44)));
        ui.add(balance,heading,0);
        ui.add(balance,amountRow(display(a.available),38,ui.p.balanceInk(),ui.p.balanceQuiet()),3);
        ui.add(balance,ui.label(a.freshness,12,ui.p.balanceQuiet(),false),9);
        ui.add(content,balance,12);

        var payments=ui.card(14);
        ui.add(payments,ui.sectionTitle("Payments",17),0);
        boolean spacious=activity.getResources().getConfiguration().fontScale<=1.2f
            && activity.getResources().getConfiguration().screenWidthDp>=360
            && (widthCap==0||widthCap>=360);
        if(spacious){
            var row=ui.row();
            addPayment(row,"Send",SEND,true,"SEND",true);
            addPayment(row,"Receive",RECEIVE,false,"RECEIVE",true);
            addPayment(row,"Scan",SCAN,false,"SCANNER",true);
            ui.add(payments,row,8);
        }else{
            addPayment(payments,"Send CRN",SEND,true,"SEND",false);
            addPayment(payments,"Receive CRN",RECEIVE,false,"RECEIVE",false);
            addPayment(payments,"Scan",SCAN,false,"SCANNER",false);
        }
        ui.add(content,payments,Ink.SECTION_GAP);

        var breakdown=ui.card(12);
        ui.add(breakdown,ui.sectionTitle("Balance breakdown",15),0);
        pair(breakdown,"Confirmed",display(a.confirmed),true);
        pair(breakdown,"Pending",display(a.pending),true);
        pair(breakdown,"Waiting for maturity",display(a.immature),true);
        pair(breakdown,"Reserved",display(a.reserved),true);
        ui.add(content,breakdown,Ink.SECTION_GAP);
        recentActivity();
        if(!a.connection.equals("Connected"))connection(true);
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
        var panel=ui.card(14);
        var headline=ui.row();
        ui.expand(headline,ui.label("Network connection",15,ui.p.text(),true));
        headline.addView(ui.icon(NETWORK,ui.p.quiet()),new LinearLayout.LayoutParams(ui.dp(23),ui.dp(23)));
        ui.add(panel,headline,0);
        boolean connected=a.connection.equals("Connected");
        int tone=connected?ui.p.green():a.connection.equals("Connection lost")?ui.p.red():a.connection.equals("Node not configured")?ui.p.quiet():ui.p.amber();
        ui.add(panel,ui.signal(a.connection,tone,13),7);
        var specifics=ui.row();
        ui.expand(specifics,ui.label(a.node,12,ui.p.quiet(),false));
        ui.adjacent(specifics,ui.figures(a.chain,12,ui.p.text(),true),false);
        ui.add(panel,specifics,6);
        var summary=ui.row();
        ui.expand(summary,ui.label(a.contact,12,ui.p.quiet(),false));
        if(showDetails){
            var detail=ui.label("Network details",12,ui.p.teal(),true);
            detail.setMinimumHeight(ui.dp(44));detail.setGravity(Gravity.CENTER);
            ui.clickable(detail,"Network details",ui.p.paper(),0,()->input.action("NETWORK"));
            ui.adjacent(summary,detail,false);
        }
        ui.add(panel,summary,showDetails?1:6);
        ui.add(content,panel,showDetails?14:0);
        return panel;
    }

    private void recentActivity(){
        var bar=ui.row();
        ui.expand(bar,ui.label("Recent activity",19,ui.p.text(),true));
        var all=ui.label("View all activity",12,ui.p.teal(),true);
        all.setGravity(Gravity.CENTER_VERTICAL);all.setMinimumHeight(ui.dp(44));
        ui.clickable(all,"View all activity",ui.p.canvas(),0,()->input.action("ACTIVITY"));
        ui.adjacent(bar,all,false);
        ui.add(content,bar,12);
        var list=ui.card(9);
        for(int i=0;i<Math.min(3,a.history.size());i++){
            if(i>0)ui.rule(list,9);
            var row=new ActivityRow();
            row.bind(a.history.get(i));
            ui.add(list,row,0);
        }
        if(a.history.isEmpty()){
            ui.add(list,ui.label("Transactions will appear here after the wallet refreshes.",13,ui.p.quiet(),false),0);
            ui.add(list,ui.button("Receive CRN",RECEIVE,false,()->input.action("RECEIVE")),9);
        }
        ui.add(content,list,1);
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
        return new ActivityPosition(activityList.getFirstVisiblePosition(),activityList.getChildAt(0).getTop());
    }

    void restoreActivity(ActivityPosition position){
        if(activityList!=null)activityList.setSelectionFromTop(position.first(),position.top());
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
            if(preservePosition)restoreActivity(position);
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


    private void review(){
        ui.add(content,ui.label("Send CRN · Step 2 of 3",13,ui.p.quiet(),true),0);
        ui.add(content,ui.sectionTitle("Review payment",22),4);
        var hero=ui.card(18);
        hero.setBackground(ui.surface(ui.p.balanceFill(),Ink.CARD_RADIUS,0));
        ui.add(hero,ui.label("Total debit",14,ui.p.balanceQuiet(),true),0);
        ui.add(hero,amountRow(display(a.total),34,ui.p.balanceInk(),ui.p.balanceQuiet()),8);
        ui.add(content,hero,12);

        var details=ui.card(16);
        ui.add(details,ui.sectionTitle("Sender and recipient",17),0);
        pair(details,"From wallet",a.name,false);
        pair(details,"Network",a.network,false);
        ui.rule(details,12);
        ui.add(details,ui.label("Recipient address",13,ui.p.quiet(),true),0);
        var addressRow=ui.row();
        ui.expand(addressRow,ui.identifier(a.recipient));
        addressRow.addView(ui.iconButton(COPY,"Copy recipient address",()->input.action("copy-recipient")));
        ui.add(details,addressRow,8);
        ui.add(content,details,Ink.SECTION_GAP);

        var totals=ui.card(16);
        pair(totals,"You send",display(a.amount)+" CRN",true);
        pair(totals,"Network fee",display(a.fee)+" CRN",true);
        var feeReview=input.feeReview();
        if(feeReview!=null){
            var selection=feeReview.optJSONObject("feeSelection");
            if(selection!=null){
                String priority=selection.optString("priority");
                if(!priority.isEmpty())pair(totals,"Fee option",Character.toUpperCase(priority.charAt(0))+priority.substring(1),false);
                pair(totals,"Effective fee rate",feeReview.optString("feeRate")+" grains/kB",false);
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
        ui.add(content,ui.button("Continue to authorization",null,true,()->input.action("AUTHORIZE")),Ink.SECTION_GAP);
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

    void pair(LinearLayout panel,String key,String value,boolean financial){
        var row=ui.row();
        ui.expand(row,ui.label(key,13,ui.p.quiet(),false));
        var description=financial?ui.figures(value,13,ui.p.text(),true):ui.label(value,13,ui.p.text(),true);
        description.setGravity(Gravity.END);
        var valueSpace=new LinearLayout.LayoutParams(0,-2,financial?1.4f:1.5f);
        valueSpace.setMarginStart(ui.dp(8));row.addView(description,valueSpace);
        ui.add(panel,row,7);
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
        if(grains==null || grains.isEmpty())return "—";
        try{
            var exact=new BigInteger(grains);
            var parts=exact.abs().divideAndRemainder(BigInteger.valueOf(100_000_000));
            String fraction=String.format(Locale.US,"%08d",parts[1]);
            int length=fraction.length();while(length>2 && fraction.charAt(length-1)=='0')length--;
            return (exact.signum()<0?"−":"")+String.format(Locale.US,"%,d",parts[0])+"."+fraction.substring(0,length);
        }catch(NumberFormatException error){return "—";}
    }

    static List<Entry> parseActivity(JSONObject history){
        return parseActivityRows(history==null?null:history.optJSONArray("entries"));
    }

    static List<Entry> parseActivityRows(org.json.JSONArray rows){
        if(rows==null)return List.of();
        var list=new ArrayList<Entry>(rows.length());
        var format=DateTimeFormatter.ofPattern("MMM d",Locale.getDefault()).withZone(ZoneOffset.UTC);
        for(int i=0;i<rows.length();i++){
            var item=rows.optJSONObject(i);if(item==null)continue;
            String net=item.optString("net");
            boolean received=!net.startsWith("-");
            boolean coinbase=item.optBoolean("coinbase");
            String title=coinbase?"Mining reward":received?"Received CRN":"Sent CRN";
            String date=item.isNull("time")?"Block "+item.optLong("height"):format.format(Instant.ofEpochSecond(item.optLong("time")));
            list.add(new Entry(title,date,net,activityStatus(item),received,coinbase,item.optString("txid")));
        }
        return list;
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
