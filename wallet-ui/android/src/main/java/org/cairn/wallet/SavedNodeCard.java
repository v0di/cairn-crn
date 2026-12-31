package org.cairn.wallet;

import android.text.TextUtils;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.TextView;
import androidx.core.graphics.ColorUtils;
import androidx.core.view.ViewCompat;
import java.util.function.Consumer;

final class SavedNodeCard {
    private SavedNodeCard() {}

    static LinearLayout create(Ink ui,String name,String endpoint,String metadata,String state,boolean active,boolean expanded,
                               Consumer<Boolean> changed,Runnable test,Runnable select,Runnable edit,Runnable remove){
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
        var kind=ui.label(metadata,12,ui.p.quiet(),false);
        var kindSize=new LinearLayout.LayoutParams(0,-2,1);kindSize.setMarginStart(ui.dp(5));
        type.addView(kind,kindSize);ui.add(identity,type,3);
        if(active)ui.add(identity,ui.label("Selected",11,ui.p.teal(),true),3);
        var caption=ui.label(endpoint,12,ui.p.text(),false);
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
        var address=ui.row();
        ui.expand(address,ui.identifier(endpoint));
        address.addView(ui.inlineCopy("Copy wallet endpoint",()->{
            if(ui.context instanceof WalletActivity owner)owner.copy(endpoint,"Wallet endpoint copied");
        }));
        ui.add(details,address,6);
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
        java.util.function.BiConsumer<String,String> bind=(next,info)->{
            if(!info.contentEquals(kind.getText()))kind.setText(info);
            String label=switch(next){
                case "connected"->"Connected";
                case "backup"->"Connected · Backup";
                case "preferred"->"Preferred node";
                case "disconnected"->"Offline";
                case "reachable"->"Last test reached the endpoint";
                case "unreachable"->"Last test could not reach the endpoint";
                case "retrying","connecting"->"Checking connection";
                default->"Not tested";
            };
            var text=(TextView)status.getChildAt(1);
            String description=name+(active?", selected, ":", ")+endpoint+", "+info+", "+label;
            if(!description.contentEquals(header.getContentDescription()))header.setContentDescription(description);
            if(label.contentEquals(text.getText()))return;
            int color=switch(next){
                case "connected","backup","reachable"->ui.p.green();
                case "disconnected","unreachable"->ui.p.red();
                default->ui.p.quiet();
            };
            if(type.getChildCount()>1)type.removeViewAt(0);
            type.addView(ui.icon(statusIcon(next),color),0,new LinearLayout.LayoutParams(ui.dp(12),ui.dp(12)));
            status.getChildAt(0).setBackground(ui.surface(color,10,0));
            text.setText(label);
        };
        card.setTag(new StatusBinding(bind));
        bind.accept(state,metadata);
        return card;
    }

    private record StatusBinding(java.util.function.BiConsumer<String,String> update) {}

    static void updateStatus(LinearLayout card,String state,String metadata){
        if(card!=null&&card.getTag() instanceof StatusBinding binding)binding.update.accept(state,metadata);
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
