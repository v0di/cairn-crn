package org.cairn.wallet;

import org.junit.Test;
import static org.junit.Assert.*;

public class ActivityPaginationTest {
    @Test public void fetchesNearTheTailButDoesNotWalkShortFilteredLists() {
        assertFalse(ActivityPagination.nearEnd(0,8,8));
        assertFalse(ActivityPagination.nearEnd(20,8,52));
        assertTrue(ActivityPagination.nearEnd(42,8,52));
        assertTrue(ActivityPagination.nearEnd(45,7,52));
        assertFalse(ActivityPagination.nearEnd(52,0,52));
    }

    @Test public void rejectsRacingCursorAndTipUpdates() {
        assertTrue(ActivityPagination.samePosition("tip","50","tip","50"));
        assertFalse(ActivityPagination.samePosition("tip","50","tip","100"));
        assertFalse(ActivityPagination.samePosition("tip","50","new tip","50"));
        assertFalse(ActivityPagination.samePosition("","50","","50"));
        assertTrue(ActivityPagination.advances("tip","50","tip","100"));
        assertTrue(ActivityPagination.advances("tip","100","tip",""));
        assertFalse(ActivityPagination.advances("tip","50","tip","50"));
        assertFalse(ActivityPagination.advances("tip","50","new tip","100"));
    }
}
