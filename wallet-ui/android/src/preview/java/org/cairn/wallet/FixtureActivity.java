package org.cairn.wallet;

import android.app.Activity;
import android.os.Bundle;
import android.widget.EditText;
import android.widget.LinearLayout;
import java.util.List;
import org.json.JSONException;
import org.json.JSONObject;

/** Visual data is compiled only into the isolated preview application ID. */
public final class FixtureActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        String screen=getIntent().getStringExtra("screen");
        boolean dark="dark".equals(getIntent().getStringExtra("theme"));
        boolean offline="offline".equals(getIntent().getStringExtra("connection"));
        int width=getIntent().getIntExtra("width",0);
        String name="Harbor Reserve and Long-term Savings";
        WalletPane.Account example=new WalletPane.Account(name,"Testnet","Harbor Test Node","Height 1,248,460","Contact 3 min ago",
            offline?"Connection lost":"Connected",
            "42507318649275","42791818649275","286501000000","5000000000","75000000000","Cached balance · 3 min ago",true,List.of(
                new WalletPane.Entry("Received CRN","Nov 22","185000000000","Pending",true,false,""),
                new WalletPane.Entry("Sent CRN","Nov 22","-64725100365","Confirmed",false,false,""),
                new WalletPane.Entry("Mining reward","Nov 21","1500000000000","Confirmed",true,true,"")),
            "64725100365","1000","64725101365",
            "tcrn1qq4zaz5e6cvt780vv4ea6deu3x9t63c0s739gtaphy8ykqvm25g49n3h2zghfhsw8s","");
        Ink ink=new Ink(this,dark);
        boolean locked="locked".equals(screen)||"unlock".equals(screen);
        boolean unlock="unlock".equals(screen);
        WalletPane pane=new WalletPane(this,ink,example,new WalletPane.Input(){
            @Override public void action(String operation){}
            @Override public void unlock(EditText entry){entry.setText("");}
            @Override public boolean walletOpen(){return !locked;}
            @Override public void mount(WalletPane.Screen page,WalletPane pane,LinearLayout body){
                if(page==WalletPane.Screen.ACTIVITY)
                    ink.add(body,Controls.activityFilters(ink,0,index->{}),0);
                if(page!=WalletPane.Screen.NETWORK)return;
                pane.connection(false);
                ink.add(body,ink.sectionTitle("Saved nodes",20),14);
                for(int i=1;i<=12;i++){
                    String name=i==1?"Harbor Test Node":"Branch Test Node "+i;
                    String status=i==1?"connected":i==2?"unreachable":"untested";
                    var card=SavedNodeCard.create(ink,name,"node"+i+".example.test:39491","Testnet · Public network",status,i==1,false,
                        expanded->{},()->{
                            pane.notice("Testing connection…",WalletPane.NoticeTone.PROGRESS);
                            body.postDelayed(()->pane.notice(
                                "Connection test failed. The node did not respond. Check its address and wallet port, then try again.",
                                WalletPane.NoticeTone.ERROR),650);
                        },()->{},()->{},()->{});
                    ink.add(body,card,6);
                }
            }
        },false,false,width);
        var page="review".equals(screen)?WalletPane.Screen.REVIEW:
            "activity".equals(screen)?WalletPane.Screen.ACTIVITY:
            "network".equals(screen)?WalletPane.Screen.NETWORK:WalletPane.Screen.HOME;
        setContentView(pane.build(page));
        pane.setWalletEndpoint(true);
        String phase=getIntent().getStringExtra("sync-phase");
        JSONObject status=networkStatus(offline,phase==null?"downloading":phase);
        pane.updateNetworkHeader(status);
        pane.updateTransfers(status);
        if(locked||"password".equals(screen)){
            var prompt=new WalletDialog(this,ink,locked?(unlock?"Unlock wallet":"Wallet locked"):"Export encrypted backup",
                locked?name+" · Testnet":"You will need this password to restore the backup.");
            var entry=locked&&!unlock?null:ink.password(prompt.content,"Wallet password",true);
            if(locked&&!unlock)ink.add(prompt.content,ink.centered("Unlock to see your balance, activity, and payments.",14,ink.p.quiet(),false),12);
            prompt.action(locked?"Unlock wallet":"Continue",true,()->prompt.window.dismiss());
            prompt.action(locked&&!unlock?"Continue locked":"Close",false,()->prompt.window.dismiss());
            prompt.window.getWindow().clearFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE);
            prompt.show(entry);
            if(locked)prompt.protectBackdrop();
        }
    }

    private static JSONObject networkStatus(boolean offline,String phase){
        try{
            return new JSONObject(offline?"{\"state\":\"disconnected\"}":"""
                {"state":"connected","chain":{"sync":{"phase":%s}},
                "traffic":{"downRate":428000,"upRate":18000,"downloaded":2500000,"uploaded":83000}}
                """.formatted(JSONObject.quote(phase)));
        }catch(JSONException error){
            throw new IllegalStateException("Invalid synthetic node status",error);
        }
    }
}
