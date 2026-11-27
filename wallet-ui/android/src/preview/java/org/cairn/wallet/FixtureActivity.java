package org.cairn.wallet;

import android.app.Activity;
import android.os.Bundle;
import android.widget.EditText;
import java.util.List;

/** Visual data is compiled only into the isolated preview application ID. */
public final class FixtureActivity extends Activity {
    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        String screen=getIntent().getStringExtra("screen");
        boolean dark="dark".equals(getIntent().getStringExtra("theme"));
        int width=getIntent().getIntExtra("width",0);
        String name="Harbor Reserve and Long-term Savings";
        WalletPane.Account example=new WalletPane.Account(name,"Testnet","Harbor Test Node","Height 1,248,460","Contact 3 min ago","Node is behind",
            "42507318649275","42791818649275","286501000000","5000000000","75000000000","Cached balance · 3 min ago",List.of(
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
        },false,false,width);
        var page="review".equals(screen)?WalletPane.Screen.REVIEW:
            "activity".equals(screen)?WalletPane.Screen.ACTIVITY:WalletPane.Screen.HOME;
        setContentView(pane.build(page));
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
}
