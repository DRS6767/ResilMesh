package com.resilmesh.app;

import android.annotation.SuppressLint;
import android.app.Activity;
import android.content.pm.ApplicationInfo;
import android.content.res.Configuration;
import android.graphics.Color;
import android.os.Build;
import android.os.Bundle;
import android.view.KeyEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsetsController;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;

/**
 * ResiliMesh 安卓端统一容器：
 *  - 主控包（com.resilmesh.master）加载 assets/www/index.html（主控端）并让 UdpBridge 监听 47820
 *  - 分机包（com.resilmesh.member）加载 assets/www/index.html（分机端）并让 UdpBridge 绑定临时端口
 * 界面的全部逻辑在单个自包含 HTML 中，原生只提供 UDP / 设备信息 / 振动等桥接能力。
 */
public class MainActivity extends Activity {

    private WebView webView;
    private UdpBridge bridge;
    private boolean backEvaluating = false;

    @SuppressLint({"SetJavaScriptEnabled", "AddJavascriptInterface"})
    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        requestWindowFeature(Window.FEATURE_NO_TITLE);
        Window window = getWindow();
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            window.setNavigationBarContrastEnforced(false);
            window.setStatusBarContrastEnforced(false);
        }
        // 默认深色（省电）启动，避免浅色白屏闪烁；用户选择浅色时由页面调用 setSystemBars 同步
        applySystemBars(true);

        boolean isMaster = getPackageName().endsWith(".master");
        String mode = isMaster ? "master" : "member";

        webView = new WebView(this);
        webView.setBackgroundColor(Color.parseColor("#000000"));
        webView.setLayoutParams(new ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        webView.setOverScrollMode(View.OVER_SCROLL_NEVER);

        WebSettings ws = webView.getSettings();
        ws.setJavaScriptEnabled(true);
        ws.setDomStorageEnabled(true);
        ws.setDatabaseEnabled(false);
        ws.setAllowFileAccess(true);
        ws.setAllowContentAccess(false);
        ws.setLoadWithOverviewMode(false);
        ws.setUseWideViewPort(false);
        ws.setSupportZoom(false);
        ws.setBuiltInZoomControls(false);
        ws.setDisplayZoomControls(false);
        ws.setMediaPlaybackRequiresUserGesture(true);
        // 不锁定 textZoom：跟随系统字体大小，便于无障碍阅读；本地资源使用默认缓存
        ws.setCacheMode(WebSettings.LOAD_DEFAULT);
        ws.setJavaScriptCanOpenWindowsAutomatically(false);

        webView.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView view, String url) {
                // 单页应用：阻止跳转到任何外部页面
                return !(url != null && url.startsWith("file:///android_asset/"));
            }
        });
        webView.setWebChromeClient(new WebChromeClient());
        // 仅调试构建开启 WebView 远程调试，发布包默认关闭
        WebView.setWebContentsDebuggingEnabled((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0);

        bridge = new UdpBridge(this, mode);
        webView.addJavascriptInterface(bridge, "NativeBridge");
        webView.addJavascriptInterface(new UiBridge(), "NativeUi");

        setContentView(webView);
        webView.loadUrl("file:///android_asset/www/index.html");
    }

    private boolean isNightMode() {
        return (getResources().getConfiguration().uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
    }

    /** 把状态栏 / 导航栏同步为页面当前外观，避免浅色模式白底白字。 */
    private void applySystemBars(boolean dark) {
        int bg = Color.parseColor(dark ? "#000000" : "#F2F2F7");
        Window window = getWindow();
        window.setStatusBarColor(bg);
        window.setNavigationBarColor(bg);
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            WindowInsetsController controller = window.getInsetsController();
            if (controller != null) {
                int mask = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                        | WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
                controller.setSystemBarsAppearance(dark ? 0 : mask, mask);
            }
        } else {
            View decor = window.getDecorView();
            int flags = decor.getSystemUiVisibility();
            if (dark) {
                flags &= ~(View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
            } else {
                flags |= (View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR);
            }
            decor.setSystemUiVisibility(flags);
        }
    }

    private class UiBridge {
        @JavascriptInterface
        public void setSystemBars(final String theme) {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    applySystemBars("dark".equals(theme));
                }
            });
        }
    }

    @Override
    public void onConfigurationChanged(Configuration newConfig) {
        super.onConfigurationChanged(newConfig);
        // 外观偏好保存在 WebView（默认深色，可选浅色/跟随系统）；配置变化时由页面重新解析并同步系统栏
        if (webView != null) {
            webView.evaluateJavascript("(function(){try{if(window.__syncSystemBars)window.__syncSystemBars();}catch(e){}})()", null);
        }
    }

    private void dispatchBack() {
        if (backEvaluating || webView == null) return;
        backEvaluating = true;
        webView.evaluateJavascript("(function(){try{return !!(window.__nativeBack&&window.__nativeBack());}catch(e){return false;}})()", new ValueCallback<String>() {
            @Override
            public void onReceiveValue(String value) {
                backEvaluating = false;
                boolean handled = "true".equals(value);
                if (!handled) finish();
            }
        });
    }

    @Override
    public boolean onKeyDown(int keyCode, KeyEvent event) {
        if (keyCode == KeyEvent.KEYCODE_BACK) {
            dispatchBack();
            return true;
        }
        return super.onKeyDown(keyCode, event);
    }

    @Override
    public void onBackPressed() {
        dispatchBack();
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (webView != null) {
            // 恢复 WebView 计时器与渲染；页面 __onAppResume 会按当前省电模式重建可见期定时器并立刻补一次轮询
            webView.resumeTimers();
            webView.onResume();
            webView.evaluateJavascript("(function(){try{if(window.__onAppResume)window.__onAppResume();}catch(e){}})()", null);
        }
    }

    @Override
    protected void onPause() {
        if (webView != null) {
            webView.onPause();
            // 退到后台暂停 WebView 计时器与动画，避免空转耗电；UDP 原生线程仍收包排队
            webView.pauseTimers();
        }
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        if (bridge != null) { bridge.destroy(); bridge = null; }
        if (webView != null) {
            try { webView.loadUrl("about:blank"); } catch (Exception ignored) {}
            try { webView.removeJavascriptInterface("NativeBridge"); } catch (Exception ignored) {}
            try { webView.removeJavascriptInterface("NativeUi"); } catch (Exception ignored) {}
            try { webView.destroy(); } catch (Exception ignored) {}
            webView = null;
        }
        super.onDestroy();
    }
}