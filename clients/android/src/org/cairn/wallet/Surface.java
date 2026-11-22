package org.cairn.wallet;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Color;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.RippleDrawable;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.widget.Button;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

final class Surface {
    enum Role { PRIMARY, SECONDARY, QUIET, DESTRUCTIVE }

    record Palette(int paper, int raised, int recessed, int line, int ink, int muted,
                   int accent, int selected, int primaryText, int warning, int error, int vault) {}

    private static final Palette LIGHT = new Palette(
            0xfff2efe8, 0xfffffdfa, 0xfff3f4ed, 0xffd2d8cd, 0xff232c27, 0xff4f5e55,
            0xff175849, 0xffe5efe5, Color.WHITE, 0xff765011, 0xff9c342e, 0xffe2ede4);
    private static final Palette DARK = new Palette(
            0xff141917, 0xff202823, 0xff19211d, 0xff3b4941, 0xfff1f5ee, 0xffb4c2b7,
            0xff9bd8bf, 0xff294337, 0xff092d22, 0xfff4cb86, 0xffffadac, 0xff23372e);

    final Context context;
    final Palette p;

    Surface(Context context, boolean dark) {
        this.context = context;
        p = dark ? DARK : LIGHT;
    }

    int dp(int size) { return Math.round(context.getResources().getDisplayMetrics().density * size); }

    GradientDrawable base(int fill, int line, int radius) {
        GradientDrawable paint = new GradientDrawable();
        paint.setColor(fill);
        paint.setCornerRadius(dp(radius));
        if (line != Color.TRANSPARENT) paint.setStroke(dp(1), line);
        return paint;
    }

    LinearLayout stack() {
        LinearLayout content = new LinearLayout(context);
        content.setOrientation(LinearLayout.VERTICAL);
        return content;
    }

    LinearLayout row() {
        LinearLayout content = new LinearLayout(context);
        content.setGravity(Gravity.CENTER_VERTICAL);
        content.setBaselineAligned(false);
        return content;
    }

    LinearLayout card() {
        LinearLayout section = stack();
        section.setPadding(dp(16), dp(14), dp(16), dp(14));
        section.setBackground(base(p.raised(), p.line(), 12));
        return section;
    }

    TextView text(String value, int size, int color, boolean title) {
        TextView text = new TextView(context);
        text.setText(value);
        text.setTextSize(TypedValue.COMPLEX_UNIT_SP, size);
        text.setTextColor(color);
        text.setTypeface(title ? Typeface.create("sans-serif-medium", Typeface.NORMAL) : Typeface.SANS_SERIF);
        return text;
    }

    Button action(String value, Role role, Runnable callback) {
        int ink = switch (role) {
            case PRIMARY -> p.primaryText();
            case DESTRUCTIVE -> p.error();
            default -> p.accent();
        };
        int fill = switch (role) {
            case PRIMARY -> p.accent();
            case QUIET -> Color.TRANSPARENT;
            default -> p.raised();
        };
        Button button = new Button(context);
        button.setAllCaps(false);
        button.setText(value);
        button.setTextColor(ink);
        button.setTextSize(15);
        button.setMinWidth(0);
        button.setMinimumHeight(dp(48));
        button.setPadding(dp(12), dp(6), dp(12), dp(6));
        button.setBackgroundTintList(null);
        button.setBackground(new RippleDrawable(ColorStateList.valueOf((ink & 0xffffff) | 0x33000000),
                base(fill, role == Role.SECONDARY || role == Role.DESTRUCTIVE ? p.line() : Color.TRANSPARENT, 9), null));
        button.setOnClickListener(view -> callback.run());
        return button;
    }

    EditText input(String hint, String previous, int type) {
        EditText text = new EditText(context);
        text.setInputType(type);
        text.setSingleLine((type & InputType.TYPE_TEXT_FLAG_MULTI_LINE) == 0);
        text.setPadding(dp(12), dp(10), dp(12), dp(10));
        text.setMinHeight(dp(50));
        text.setTextColor(p.ink());
        text.setHintTextColor(p.muted());
        text.setBackground(base(p.recessed(), p.line(), 8));
        text.setHint(hint);
        if (!previous.isEmpty()) text.setText(previous);
        text.setImportantForAutofill(View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS);
        text.setSaveEnabled(false);
        return text;
    }

    void add(LinearLayout root, View view, int gap) {
        LinearLayout.LayoutParams slot = new LinearLayout.LayoutParams(-1, -2);
        slot.topMargin = dp(gap);
        root.addView(view, slot);
    }

    void pair(LinearLayout root, View first, View second, int gap) {
        LinearLayout row = row();
        LinearLayout.LayoutParams left = new LinearLayout.LayoutParams(0, -2, 1);
        row.addView(first, left);
        LinearLayout.LayoutParams right = new LinearLayout.LayoutParams(0, -2, 1);
        right.setMarginStart(dp(8));
        row.addView(second, right);
        add(root, row, gap);
    }
}
