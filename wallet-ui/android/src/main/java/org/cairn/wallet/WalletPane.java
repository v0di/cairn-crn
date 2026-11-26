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
    enum Screen { HOME, REVIEW, LOCKED, ACTIVITY, WALLETS, NETWORK, SETTINGS, SEND, AUTHORIZE, RESULT, RECEIVE, SCANNER, PAIR_NODE, SETUP, TRANSACTION }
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
        default boolean pairingScanner(){return false;}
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
    private FrameLayout surface;
    private View notice;
    private final boolean busy;

    WalletPane(Activity activity,Ink ink,Account account,Input input,boolean hidden,boolean busy,int widthCap){
        this.activity=activity;ui=ink;a=account;this.input=input;this.hidden=hidden;this.widthCap=widthCap;this.busy=busy;
    }

    View build(Screen screen) {
        root=ui.column();root.setBackgroundColor(ui.p.canvas());
        surface=new FrameLayout(activity);
        surface.addView(root,new FrameLayout.LayoutParams(-1,-1));
        ViewCompat.setOnApplyWindowInsetsListener(root,(view,insets)->{
            var bars=insets.getInsets(WindowInsetsCompat.Type.systemBars()|WindowInsetsCompat.Type.displayCutout());
            var ime=insets.getInsets(WindowInsetsCompat.Type.ime());
            int device=activity.getResources().getDisplayMetrics().widthPixels;
            int extra=widthCap>0?Math.max(0,(device-ui.dp(widthCap))/2):0;
            view.setPadding(bars.left+extra,bars.top,bars.right+extra,Math.max(bars.bottom,ime.bottom));
            return insets;
        });
        boolean tab=List.of(Screen.HOME,Screen.ACTIVITY,Screen.WALLETS,Screen.SETTINGS).contains(screen);
        if(tab) header();
        else if(screen!=Screen.LOCKED) topBar(screen);
        scroll=new ScrollView(activity);
        scroll.setFillViewport(true);scroll.setClipToPadding(false);
        root.addView(scroll,new LinearLayout.LayoutParams(-1,0,1));
        content=ui.column();
        content.setPadding(ui.dp(14),ui.dp(11),ui.dp(14),ui.dp(12));
        scroll.addView(content,new ScrollView.LayoutParams(-1,-2));
        tabs(switch(screen){
            case PAIR_NODE->Screen.NETWORK;
            case SCANNER->input.pairingScanner()?Screen.NETWORK:Screen.HOME;
            case TRANSACTION->Screen.ACTIVITY;
            case SETTINGS,NETWORK,WALLETS,ACTIVITY->screen;
            default->Screen.HOME;
        });
        switch(screen){
            case HOME->{
                if(input.walletOpen())home();
                else{input.mount(screen,this,content);connection();}
            }
            case REVIEW->review();
            case LOCKED->locked();
            case ACTIVITY->{input.mount(screen,this,content);if(input.walletOpen())history(false);}
            case NETWORK->{connection();input.mount(screen,this,content);}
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
        return scroll.getScrollY();
    }

    void restoreScrollPosition(int position){
        if(position<=0)return;
        scroll.addOnLayoutChangeListener(new View.OnLayoutChangeListener(){
            @Override public void onLayoutChange(View view,int left,int top,int right,int bottom,
                                                  int oldLeft,int oldTop,int oldRight,int oldBottom){
                view.removeOnLayoutChangeListener(this);
                view.scrollTo(0,position);
            }
        });
    }

    void notice(String message){
        if(surface==null)return;
        clearNotice();
        var panel=ui.card(12);
        ui.add(panel,ui.signal(message,ui.p.green(),13),0);
        panel.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        var placement=new FrameLayout.LayoutParams(-2,-2,Gravity.BOTTOM|Gravity.CENTER_HORIZONTAL);
        placement.bottomMargin=ui.dp(82);placement.leftMargin=ui.dp(16);placement.rightMargin=ui.dp(16);
        surface.addView(panel,placement);
        notice=panel;
    }

    void clearNotice(){if(notice!=null){surface.removeView(notice);notice=null;}}

    private void header() {
        var bar=ui.row();bar.setPadding(ui.dp(16),ui.dp(5),ui.dp(14),ui.dp(6));
        bar.setBackgroundColor(ui.p.paper());
        var account=ui.row();
        account.setMinimumHeight(ui.dp(48));
        account.addView(ui.icon(WALLET,ui.p.text()),new LinearLayout.LayoutParams(ui.dp(20),ui.dp(20)));
        var identity=ui.column();identity.setPadding(ui.dp(8),0,0,0);
        var wallet=ui.label(a.name,14,ui.p.text(),true);
        wallet.setMaxLines(1);wallet.setEllipsize(TextUtils.TruncateAt.END);
        ui.add(identity,wallet,0);
        ui.add(identity,ui.label("Wallet",11,ui.p.quiet(),false),3);
        ui.expand(account,identity);

        ui.clickable(account,"Choose wallet. "+a.name,ui.p.paper(),0,()->input.action("wallet-picker"));
        ui.expand(bar,account);
        var chip=new LinearLayout.LayoutParams(-2,-2);
        chip.setMarginStart(ui.dp(8));chip.setMarginEnd(ui.dp(7));
        bar.addView(networkStatus(),chip);
        ui.add(root,bar,0);ui.rule(root,0);
    }

    private View networkStatus(){
        var info=ui.column();
        ui.add(info,ui.label(a.network,12,ui.p.text(),true),0);
        String state=switch(a.connection){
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
        ui.add(info,ui.signal(state,color,11),4);
        return info;
    }

    private static String title(Screen screen) {
        return switch(screen){
            case REVIEW->"Review payment";case NETWORK->"Network";case SEND->"Send CRN";case AUTHORIZE->"Authorize payment";
            case RESULT->"Payment status";case RECEIVE->"Receive CRN";case SCANNER->"Scan QR code";
            case PAIR_NODE->"Pair node";case SETUP->"Set up your wallet";case TRANSACTION->"Transaction details";default->"CAIRN Wallet";
        };
    }

    private void topBar(Screen screen){
        var bar=ui.row();bar.setPadding(ui.dp(14),ui.dp(5),ui.dp(19),ui.dp(6));
        bar.setBackgroundColor(ui.p.paper());
        var name=ui.label(title(screen),18,ui.p.text(),true);ui.expand(bar,name);
        if(screen!=Screen.SETUP)bar.addView(networkStatus());
        ui.add(root,bar,0);
        if(screen!=Screen.NETWORK){
            String previous=switch(screen){
                case REVIEW->"Back to payment";
                case AUTHORIZE->"Back to review";
                case TRANSACTION->"Back to activity";
                case PAIR_NODE->"Back to network";
                case SCANNER->input.pairingScanner()?"Back to network":"Back to payment";
                case SETUP->"Cancel setup";
                default->"Back to home";
            };
            var navigation=ui.row();
            navigation.setPadding(ui.dp(12),0,ui.dp(12),0);
            var back=ui.button(previous,null,false,()->input.action("back"));
            ui.clickable(back,previous,ui.p.paper(),0,()->input.action("back"));
            navigation.addView(back,new LinearLayout.LayoutParams(-2,-2));
            ui.add(root,navigation,0);
        }
        ui.rule(root,0);
    }

    private void tabs(Screen selected){
        ui.rule(root,0);
        var bar=ui.row();bar.setPadding(ui.dp(7),ui.dp(5),ui.dp(7),ui.dp(5));bar.setBackgroundColor(ui.p.paper());
        record Item(Screen screen,String label,Ink.Glyph icon){}
        for(var item:List.of(new Item(Screen.HOME,"Home",GRID),new Item(Screen.ACTIVITY,"Activity",LIST),new Item(Screen.WALLETS,"Wallets",WALLET),new Item(Screen.NETWORK,"Network",NETWORK),new Item(Screen.SETTINGS,"Settings",GEAR))){
            var tab=ui.column();tab.setGravity(Gravity.CENTER);tab.setMinimumHeight(ui.dp(52));
            int state=item.screen==selected?ui.p.teal():ui.p.quiet();
            tab.addView(ui.icon(item.icon,state),new LinearLayout.LayoutParams(ui.dp(21),ui.dp(21)));
            var label=ui.label(item.label,11,state,item.screen==selected);label.setGravity(Gravity.CENTER);label.setSingleLine(true);label.setEllipsize(TextUtils.TruncateAt.END);ui.add(tab,label,4);
            tab.setSelected(item.screen==selected);
            ui.clickable(tab,item.label,item.screen==selected?ui.p.selected():ui.p.paper(),0,()->input.action(item.screen.name()));
            var slot=new LinearLayout.LayoutParams(0,-2,1);slot.setMarginStart(ui.dp(2));slot.setMarginEnd(ui.dp(2));
            bar.addView(tab,slot);
        }
        ui.add(root,bar,0);
    }

    private void home(){
        var hero=new FrameLayout(activity);
        hero.setBackgroundColor(ui.p.balanceFill());
        var body=ui.column();body.setPadding(ui.dp(17),ui.dp(13),ui.dp(17),ui.dp(17));
        hero.addView(body,new FrameLayout.LayoutParams(-1,-2));
        var heading=ui.row();
        ui.expand(heading,ui.label("Available balance",14,ui.p.balanceQuiet(),true));
        var toggle=ui.iconButton(hidden?CLOSED_EYE:EYE,hidden?"Show balance":"Hide balance",()->input.action("visibility"));
        var iconHolder=(FrameLayout)toggle;iconHolder.removeAllViews();
        iconHolder.addView(ui.icon(hidden?CLOSED_EYE:EYE,ui.p.balanceInk()),new FrameLayout.LayoutParams(ui.dp(20),ui.dp(20),Gravity.CENTER));
        heading.addView(toggle,new LinearLayout.LayoutParams(ui.dp(44),ui.dp(44)));
        ui.add(body,heading,0);
        ui.add(body,amountRow(display(a.available),38,ui.p.balanceInk(),ui.p.balanceQuiet()),1);
        ui.add(body,ui.label(a.freshness,12,ui.p.balanceQuiet(),false),8);
        var divider=new View(activity);divider.setBackgroundColor(ui.p.balanceRule());
        var line=new LinearLayout.LayoutParams(-1,ui.dp(1));line.topMargin=ui.dp(13);line.bottomMargin=ui.dp(10);body.addView(divider,line);
        heroRow(body,"Confirmed",display(a.confirmed));
        heroRow(body,"Pending",display(a.pending));
        heroRow(body,"Waiting for maturity",display(a.immature));
        heroRow(body,"Reserved",display(a.reserved));
        ui.add(content,hero,0);
        var shortcuts=ui.row();
        addAction(shortcuts,"Send",SEND,true,"SEND");addAction(shortcuts,"Receive",RECEIVE,false,"RECEIVE");addAction(shortcuts,"Scan",SCAN,false,"SCANNER");
        ui.add(content,shortcuts,12);
        connection();
        history(true);
    }

    private void addAction(LinearLayout bar,String title,Ink.Glyph icon,boolean primary,String operation){
        var position=new LinearLayout.LayoutParams(0,-2,1);
        if(bar.getChildCount()>0)position.setMarginStart(ui.dp(8));
        bar.addView(ui.button(title,icon,primary,()->input.action(operation)),position);
    }

    private void heroRow(LinearLayout body,String key,String value) {
        var row=ui.row();ui.expand(row,ui.label(key,12,ui.p.balanceQuiet(),false));row.addView(ui.figures(value,13,ui.p.balanceInk(),true));ui.add(body,row,5);
    }

    private void connection(){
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
        if(!a.chain.equals("—")){
            var stack=new LinearLayout.LayoutParams(ui.dp(16),ui.dp(16));
            stack.setMarginEnd(ui.dp(5));
            specifics.addView(ui.icon(STACKS,ui.p.quiet()),stack);
        }
        specifics.addView(ui.figures(a.chain,12,ui.p.text(),true));
        ui.add(panel,specifics,6);
        var summary=ui.row();
        ui.expand(summary,ui.label(a.contact,12,ui.p.quiet(),false));
        var detail=ui.label("Network details",12,ui.p.teal(),true);
        detail.setMinimumHeight(ui.dp(44));detail.setGravity(Gravity.CENTER);
        ui.clickable(detail,"Network details",ui.p.paper(),0,()->input.action("NETWORK"));
        summary.addView(detail,new LinearLayout.LayoutParams(-2,-2));
        ui.add(panel,summary,1);
        ui.add(content,panel,14);
    }

    private void history(boolean recent){
        var bar=ui.row();
        ui.expand(bar,ui.label(recent?"Recent activity":"Activity",19,ui.p.text(),true));
        if(recent){
            var all=ui.label("View all activity",12,ui.p.teal(),true);
            all.setGravity(Gravity.CENTER_VERTICAL);all.setMinimumHeight(ui.dp(44));
            ui.clickable(all,"View all activity",ui.p.canvas(),0,()->input.action("ACTIVITY"));
            bar.addView(all);
        }
        ui.add(content,bar,12);
        var list=ui.card(13);
        for(int i=0;i<Math.min(a.history.size(),recent?3:50);i++) {
            var entry=a.history.get(i);
            if(i>0)ui.rule(list,9);
            var row=ui.row();
            Ink.Glyph glyph = entry.coinbase ? REWARD : entry.received ? RECEIVE : SEND;
            var direction=ui.icon(glyph,entry.received?ui.p.teal():ui.p.quiet());
            direction.setPadding(ui.dp(7),ui.dp(7),ui.dp(7),ui.dp(7));
            direction.setBackground(ui.surface(entry.received?ui.p.selected():ui.p.layer(),8,0));
            var position=new LinearLayout.LayoutParams(ui.dp(35),ui.dp(35));position.setMarginEnd(ui.dp(8));row.addView(direction,position);
            var main=ui.column();
            ui.add(main,ui.label(entry.type,13,ui.p.text(),true),0);
            var detail=ui.label(entry.date,11,ui.p.quiet(),false);
            detail.setMaxLines(1);detail.setEllipsize(TextUtils.TruncateAt.END);ui.add(main,detail,4);ui.expand(row,main);
            var right=ui.column();right.setGravity(Gravity.END);
            var value=ui.figures(hidden?"•••••":(entry.received?"+":"")+money(entry.grains),13,ui.p.text(),true);
            ui.add(right,value,0);
            var state=new LinearLayout.LayoutParams(-2,-2);state.topMargin=ui.dp(4);
            right.addView(ui.label(entry.status,11,ui.p.quiet(),false),state);
            row.addView(right);
            if(!entry.txid.isEmpty()){
                row.setMinimumHeight(ui.dp(44));
                ui.clickable(row,"Transaction "+entry.type,ui.p.paper(),0,()->input.action("transaction:"+entry.txid));
            }
            ui.add(list,row,0);
        }
        if(a.history.isEmpty()){
            ui.add(list,ui.label("Transactions will appear here after the wallet refreshes.",13,ui.p.quiet(),false),0);
            ui.add(list,ui.button("Receive CRN",RECEIVE,false,()->input.action("RECEIVE")),9);
        }
        ui.add(content,list,1);
    }

    private void review(){
        var steps=ui.row();
        String[] stages={"Details","Review","Authorize","Result"};
        for(var step:stages){
            var label=ui.label(step,12,step.equals("Review")?ui.p.teal():ui.p.quiet(),step.equals("Review"));
            label.setGravity(Gravity.CENTER);
            ui.expand(steps,label);
        }
        ui.add(content,steps,4);
        var totals=ui.card(16);
        ui.add(totals,ui.label("Amount",13,ui.p.quiet(),true),0);
        ui.add(totals,amountRow(display(a.amount),30,ui.p.text(),ui.p.quiet()),9);
        ui.rule(totals,13);
        pair(totals,"Network fee",display(a.fee)+" CRN",true);
        pair(totals,"Total debit",display(a.total)+" CRN",true);
        ui.add(content,totals,16);
        var details=ui.card(16);
        ui.add(details,ui.label("Payment details",16,ui.p.text(),true),0);
        pair(details,"From",a.name,false);pair(details,"Network",a.network,false);
        ui.rule(details,13);
        ui.add(details,ui.label("Recipient address",13,ui.p.quiet(),true),0);
        ui.add(details,ui.identifier(a.recipient),8);
        ui.add(details,ui.button("Copy address",COPY,false,()->input.action("copy-recipient")),10);
        ui.add(content,details,14);
        if(!a.issue.isEmpty())ui.add(content,ui.signal(a.issue,ui.p.red(),13),9);
        ui.add(content,ui.button("Continue to authorization",null,true,()->input.action("AUTHORIZE")),15);
        ui.add(content,ui.button("Edit details",null,false,()->input.action("SEND")),8);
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
        if(financial)row.addView(description);else row.addView(description,new LinearLayout.LayoutParams(0,-2,2));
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
        ui.add(frame,centered("Unlock wallet",26,ui.p.text(),true),20);
        ui.add(frame,centered(a.name,14,ui.p.quiet(),false),7);
        var network=ui.signal(a.network,a.network.equals("Mainnet")?ui.p.quiet():ui.p.amber(),12);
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
        var list=new ArrayList<Entry>();
        var rows=history==null?null:history.optJSONArray("entries");
        if(rows==null)return list;
        for(int i=0;i<Math.min(50,rows.length());i++){
            var item=rows.optJSONObject(i);if(item==null)continue;
            String net=item.optString("net");
            boolean received=!net.startsWith("-");
            boolean coinbase=item.optBoolean("coinbase");
            String title=coinbase?"Mining reward":received?"Received CRN":"Sent CRN";
            String date=item.isNull("time")?"Block "+item.optLong("height"):DateTimeFormatter.ofPattern("MMM d", Locale.getDefault())
                .withZone(ZoneOffset.UTC).format(Instant.ofEpochSecond(item.optLong("time")));
            list.add(new Entry(title,date,net,item.optLong("confirmations")==0?"Pending":"Confirmed",received,coinbase,item.optString("txid")));
        }
        return list;
    }
}
