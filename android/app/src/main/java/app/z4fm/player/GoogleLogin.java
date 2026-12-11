package app.z4fm.player;

import android.app.Activity;
import android.content.Intent;
import android.webkit.CookieManager;

/**
 * The Google sign-in page, in an Activity of its own over the app, as the desktop's
 * webview window shows it. Signing in leaves the session in this app's WebView cookie
 * jar, which the app can read; Chrome's jar it cannot.
 *
 * The native side (src/login.rs) opens it and receives the cookie, or an empty string
 * when the user goes back.
 */
public final class GoogleLogin {
    /** Opens the page; the cookie comes back through nativeDone, on the UI thread. */
    public static void open(final Activity host, final String cancelLabel) {
        host.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                Intent intent = new Intent(host, GoogleLoginActivity.class);
                intent.putExtra(GoogleLoginActivity.EXTRA_CANCEL, cancelLabel);
                host.startActivity(intent);
            }
        });
    }

    /** Forgets the sign-in, as the desktop's fresh profile: the next one starts signed out. */
    public static void forget() {
        try {
            CookieManager cookies = CookieManager.getInstance();
            cookies.removeAllCookies(null);
            cookies.flush();
        } catch (Throwable ignored) {
            // No WebView provider: there's no jar to clear.
        }
    }

    static void deliver(String cookie) {
        nativeDone(cookie == null ? "" : cookie);
    }

    private static native void nativeDone(String result);
}
