package org.cairn.wallet;

import java.util.List;

final class ActivityPagination {
    private ActivityPagination() {}

    static boolean nearEnd(int first,int shown,int count){
        // A short, filtered list needs an explicit Load older action. Do not walk
        // the entire history just because the footer fits on the first screen.
        return first>0&&shown>0&&first+shown>=count-2;
    }

    static boolean samePosition(String expectedTip,String expectedCursor,String actualTip,String actualCursor){
        return !expectedTip.isEmpty()&&!expectedCursor.isEmpty()&&expectedTip.equals(actualTip)&&expectedCursor.equals(actualCursor);
    }

    static boolean advances(String tip,String cursor,String pageTip,String pageCursor){
        return !tip.isEmpty()&&tip.equals(pageTip)&&!cursor.equals(pageCursor);
    }

    static int findTransaction(List<WalletPane.Entry> rows,String txid){
        if(txid.isEmpty())return -1;
        for(int index=0;index<rows.size();index++)if(txid.equals(rows.get(index).txid()))return index;
        return -1;
    }
}
