package app.z4fm.player;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.CookieManager;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;

/**
 * Google's sign-in page, filling the screen, with a bar to go back. Once the flow lands
 * on YouTube Music with a session, the cookies go to the app; going back sends none.
 */
public final class GoogleLoginActivity extends Activity {
    static final String EXTRA_CANCEL = "cancel";

    private static final String HOME = "https://music.youtube.com/";
    // The same page the desktop's sign-in window opens: Google's own sign-in, then back
    // to YouTube Music. Not an OAuth flow, which Google refuses in embedded browsers.
    private static final String START =
        "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&prompt=select_account"
            + "&continue=https%3A%2F%2Fmusic.youtube.com%2F";

    private WebView web;
    private boolean delivered;

    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        CookieManager cookies = CookieManager.getInstance();
        cookies.setAcceptCookie(true);

        web = new WebView(this);
        WebSettings settings = web.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        // Not "wv" (a WebView): Google's sign-in pages can turn embedded browsers away,
        // and the desktop's own window is Chrome.
        settings.setUserAgentString(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36");
        cookies.setAcceptThirdPartyCookies(web, true);
        web.setBackgroundColor(Color.WHITE);
        web.setWebViewClient(new WebViewClient() {
            @Override
            public void onPageFinished(WebView view, String url) {
                // Landing there while signed out fires this too: only a signed-in session
                // has the session cookie, as on the desktop.
                if (url != null && url.startsWith(HOME)) {
                    String cookie = CookieManager.getInstance().getCookie(HOME);
                    if (cookie != null && cookie.contains("SAPISID=")) {
                        deliver(cookie);
                    }
                }
            }
        });

        String label = getIntent().getStringExtra(EXTRA_CANCEL);
        if (label == null || label.isEmpty()) {
            label = "Cancel";
        }
        Button cancel = new Button(this);
        cancel.setText(label);
        cancel.setAllCaps(false);
        cancel.setTextColor(Color.WHITE);
        cancel.setBackgroundColor(Color.TRANSPARENT);
        cancel.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                deliver(null);
            }
        });
        LinearLayout bar = new LinearLayout(this);
        bar.setBackgroundColor(Color.rgb(20, 20, 20));
        bar.addView(cancel, new LinearLayout.LayoutParams(
            ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.MATCH_PARENT));

        FrameLayout root = new FrameLayout(this);
        root.setBackgroundColor(Color.rgb(20, 20, 20));
        root.setFitsSystemWindows(true);
        int barHeight = Math.round(48 * getResources().getDisplayMetrics().density);
        FrameLayout.LayoutParams webParams = new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
        webParams.topMargin = barHeight;
        root.addView(web, webParams);
        root.addView(bar, new FrameLayout.LayoutParams(
            ViewGroup.LayoutParams.MATCH_PARENT, barHeight));
        setContentView(root);
        web.loadUrl(START);
    }

    /** Tells the app once: the cookie, or nothing when the user goes back. */
    private void deliver(String cookie) {
        if (delivered) {
            return;
        }
        delivered = true;
        GoogleLogin.deliver(cookie);
        finish();
    }

    @Override
    public void onBackPressed() {
        deliver(null);
    }

    @Override
    protected void onDestroy() {
        // Gone without a result (the system took it back): tell the app, so its button
        // isn't left waiting forever.
        if (!delivered) {
            delivered = true;
            GoogleLogin.deliver(null);
        }
        if (web != null) {
            web.stopLoading();
            web.setWebViewClient(null);
            ViewGroup parent = (ViewGroup) web.getParent();
            if (parent != null) {
                parent.removeView(web);
            }
            web.destroy();
            web = null;
        }
        super.onDestroy();
    }
}
