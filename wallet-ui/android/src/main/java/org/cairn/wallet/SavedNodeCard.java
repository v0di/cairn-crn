package org.cairn.wallet;

import android.text.TextUtils;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.core.graphics.ColorUtils;
import androidx.core.view.ViewCompat;
import java.util.function.Consumer;
import org.json.JSONObject;

final class SavedNodeCard {
    private SavedNodeCard() {}

    static LinearLayout create(Ink ui,String name,String endpoint,String state,boolean active,boolean expanded,
                               Consumer<Boolean> changed,Runnable test,Runnable select,Runnable edit,Runnable remove){
        return create(ui,name,endpoint,"","",state,active,expanded,changed,test,select,edit,remove);
    }

    static LinearLayout create(Ink ui,String name,String endpoint,String network,String fingerprint,
                               String state,boolean active,boolean expanded,Consumer<Boolean> changed,
                               Runnable test,Runnable select,Runnable edit,Runnable remove){
        var card=ui.card(0);
        int fill=active?ColorUtils.blendARGB(ui.p.paper(),ui.p.selected(),0.48f):ui.p.paper();
        card.setPadding(ui.dp(1),ui.dp(1),ui.dp(1),ui.dp(1));
        card.setClipToOutline(true);
        var header=ui.row();
        header.setMinimumHeight(ui.dp(52));
        header.setPadding(ui.dp(13),ui.dp(8),ui.dp(13),ui.dp(8));
        var identity=ui.column();
        var title=ui.label(name,14,ui.p.text(),true);
        title.setMaxLines(2);
        title.setEllipsize(TextUtils.TruncateAt.END);
        ui.add(identity,title,0);
        var type=ui.row();
        var kind=ui.label(network.isEmpty()?"Wallet endpoint":network+" · Wallet endpoint",11,ui.p.quiet(),false);
        var kindSize=new LinearLayout.LayoutParams(-2,-2);kindSize.setMarginStart(ui.dp(4));
        type.addView(kind,kindSize);ui.add(identity,type,3);
        if(active)ui.add(identity,ui.label("Selected",11,ui.p.teal(),true),3);
        var caption=ui.label(endpoint,12,ui.p.quiet(),false);
        caption.setMaxLines(1);
        caption.setEllipsize(TextUtils.TruncateAt.END);
        ui.add(identity,caption,3);
        var status=ui.signal("",ui.p.quiet(),11);
        ui.add(identity,status,3);
        ui.expand(header,identity);
        var disclosure=ui.label("",12,ui.p.teal(),true);
        var disclosureSize=new LinearLayout.LayoutParams(-2,-2);
        disclosureSize.setMarginStart(ui.dp(10));
        header.addView(disclosure,disclosureSize);
        ui.add(card,header,0);

        var details=ui.column();
        details.setPadding(ui.dp(13),0,ui.dp(13),ui.dp(11));
        ui.rule(details,3);
        identifier(ui,details,"Wallet endpoint",endpoint);
        if(!fingerprint.isEmpty())identifier(ui,details,"Node identity fingerprint",fingerprint);
        var chainHeight=ui.label("",12,ui.p.quiet(),false);
        ui.add(details,chainHeight,7);
        var tip=ui.column();
        ui.add(details,tip,0);
        String[] shownTip={""};
        ui.add(details,ui.button("Test connection",null,false,test),7);
        if(!active)ui.add(details,ui.button("Use this node",null,true,select),6);
        ui.add(details,ui.button("Edit name",null,false,edit),6);
        ui.add(details,ui.button("Remove node",null,false,remove),6);
        ui.add(card,details,0);

        showDetails(details,disclosure,header,expanded);
        ui.clickable(header,name,fill,0,()->{
            boolean open=details.getVisibility()!=View.VISIBLE;
            showDetails(details,disclosure,header,open);
            changed.accept(open);
        });
        Consumer<String> bind=next->{
            String label=switch(next){
                case "connected"->"Connected";
                case "disconnected"->"Offline";
                case "reachable"->"Last test reached the endpoint";
                case "unreachable"->"Last test could not reach the endpoint";
                case "retrying","connecting"->"Checking connection";
                default->"Not tested";
            };
            var text=(TextView)status.getChildAt(1);
            if(label.contentEquals(text.getText()))return;
            int color=switch(next){
                case "connected","reachable"->ui.p.green();
                case "disconnected","unreachable"->ui.p.red();
                default->ui.p.quiet();
            };
            if(type.getChildCount()>1)type.removeViewAt(0);
            type.addView(ui.icon(statusIcon(next),color),0,new LinearLayout.LayoutParams(ui.dp(12),ui.dp(12)));
            status.getChildAt(0).setBackground(ui.surface(color,10,0));
            text.setText(label);
            header.setContentDescription(name+(active?", selected, ":", ")+label);
        };
        card.setTag(new StatusBinding(bind,chain->{
            boolean known=chain!=null&&chain.has("height");
            WalletPane.setVisible(chainHeight,known);
            if(known)WalletPane.setText(chainHeight,"Chain height · "+chain.optLong("height"));
            String nextTip=chain==null?"":chain.optString("tip","");
            WalletPane.setVisible(tip,!nextTip.isEmpty());
            if(!shownTip[0].equals(nextTip)){
                shownTip[0]=nextTip;
                tip.removeAllViews();
                if(!nextTip.isEmpty())identifier(ui,tip,"Chain tip",nextTip);
            }
        }));
        bind.accept(state);
        updateChain(card,null);
        return card;
    }

    private static void identifier(Ink ui,LinearLayout parent,String label,String value){
        ui.add(parent,ui.label(label,12,ui.p.quiet(),true),8);
        var row=ui.row();
        ui.expand(row,ui.identifier(value));
        row.addView(ui.inlineCopy("Copy "+label.toLowerCase(java.util.Locale.ROOT),()->{
            if(ui.context instanceof WalletActivity owner)owner.copy(value,"Copied to clipboard");
        }));
        ui.add(parent,row,3);
    }

    private record StatusBinding(Consumer<String> update, Consumer<JSONObject> updateChain) {}

    static void updateStatus(LinearLayout card,String state){
        if(card!=null&&card.getTag() instanceof StatusBinding binding)binding.update.accept(state);
    }

    static void updateChain(LinearLayout card,JSONObject chain){
        if(card!=null&&card.getTag() instanceof StatusBinding binding)binding.updateChain.accept(chain);
    }

    static Ink.Glyph statusIcon(String state){
        return switch(state){
            case "disconnected","unreachable"->Ink.Glyph.LIGHTNING_OFF;
            default->Ink.Glyph.LIGHTNING;
        };
    }

    private static void showDetails(LinearLayout details,TextView disclosure,View header,boolean open){
        details.setVisibility(open?View.VISIBLE:View.GONE);
        disclosure.setText(open?"Hide":"Details");
        ViewCompat.setStateDescription(header,open?"Expanded":"Collapsed");
    }
}
