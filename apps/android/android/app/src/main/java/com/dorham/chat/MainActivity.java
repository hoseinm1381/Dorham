package com.dorham.chat;

import android.content.Intent;
import android.content.res.Configuration;
import android.net.Uri;
import android.os.Bundle;
import androidx.activity.OnBackPressedCallback;
import com.getcapacitor.BridgeActivity;

public class MainActivity extends BridgeActivity {
    private static final String BACK_SCRIPT =
        "(()=>{"
            + "if(!window.dispatchEvent(new Event('dorham-menu-back',{cancelable:true})))return true;"
            + "const dialogs=document.querySelectorAll('dialog[open]');"
            + "const d=document.activeElement?.closest('dialog[open]')||dialogs[dialogs.length-1];"
            + "if(d){d.dispatchEvent(new Event('cancel',{cancelable:true}));return true;}"
            + "const e=new Event('dorham-back',{cancelable:true});"
            + "window.dispatchEvent(e);"
            + "return e.defaultPrevented;"
            + "})()";

    @Override
    public void onCreate(Bundle state) {
        registerPlugin(DorhamRoutePlugin.class);
        registerPlugin(DorhamNotificationsPlugin.class);
        registerPlugin(DorhamMediaPlugin.class);
        registerPlugin(DorhamSecretsPlugin.class);
        registerPlugin(DorhamFilesPlugin.class);
        registerPlugin(DorhamUpdatesPlugin.class);
        registerPlugin(DorhamClipboardPlugin.class);
        super.onCreate(state);
        getBridge().getWebView().setWebChromeClient(new DorhamWebChromeClient(getBridge()));
        captureLink(getIntent());
        if (state == null) {
            captureShare(getIntent());
        }
        getOnBackPressedDispatcher().addCallback(this, new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                getBridge().getWebView().evaluateJavascript(BACK_SCRIPT, result -> {
                    if (!"true".equals(result)) {
                        moveTaskToBack(true);
                    }
                });
            }
        });
    }

    private void dispatchWindowEvent(String eventName) {
        if (getBridge() != null) {
            getBridge().getWebView().evaluateJavascript(
                "window.dispatchEvent(new Event('" + eventName + "'))",
                null
            );
        }
    }

    private boolean sameNotificationOrigin(Uri value) {
        String saved = getSharedPreferences("dorham.notifications", 0).getString("origin", "");
        Uri expected = Uri.parse(saved);
        return value.getUserInfo() == null
            && value.getHost() != null
            && value.getHost().equals(expected.getHost())
            && value.getPort() == expected.getPort();
    }

    private void captureLink(Intent intent) {
        if (intent == null || intent.getData() == null) return;
        Uri uri = intent.getData();
        if (
            "https".equals(uri.getScheme())
                && ("dorhamapp.ir".equals(uri.getHost()) || sameNotificationOrigin(uri))
                && "/".equals(uri.getPath())
        ) {
            DorhamNotificationsPlugin.Companion.setPendingUrl(uri.toString());
            dispatchWindowEvent("dorham-open-link");
        }
    }

    private void captureShare(Intent intent) {
        if (intent == null || (intent.getFlags() & Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY) != 0) {
            return;
        }
        if (DorhamFilesPlugin.Companion.receiveShare(intent)) {
            dispatchWindowEvent("dorham-incoming-share");
        }
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        captureLink(intent);
        captureShare(intent);
    }

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            dispatchWindowEvent("dorham-app-state");
        }
    }

    @Override
    public void onPause() {
        DorhamNotificationService.Companion.setAppVisible(false);
        DorhamMediaPlugin media = DorhamMediaPlugin.Companion.getActive();
        if (!isInPictureInPictureMode() && media != null) {
            media.visibility(false);
        }
        super.onPause();
    }

    @Override
    public void onPictureInPictureModeChanged(boolean inMiniPlayer, Configuration configuration) {
        super.onPictureInPictureModeChanged(inMiniPlayer, configuration);
        DorhamMediaPlugin media = DorhamMediaPlugin.Companion.getActive();
        if (media != null) {
            media.streamMiniChanged(inMiniPlayer);
        }
        dispatchWindowEvent("dorham-app-state");
    }

    @Override
    public void onResume() {
        super.onResume();
        DorhamNotificationService.Companion.setAppVisible(true);
        DorhamNotificationService.Companion.resume(this);
        DorhamMediaPlugin media = DorhamMediaPlugin.Companion.getActive();
        if (media != null) {
            media.visibility(true);
        }
        dispatchWindowEvent("dorham-app-state");
    }
}
