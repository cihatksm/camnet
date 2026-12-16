package net.camnet.app;

import android.Manifest;
import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Build;
import android.os.Bundle;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.inputmethod.EditorInfo;
import android.webkit.PermissionRequest;
import android.webkit.SslErrorHandler;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceError;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;
import android.widget.Toast;
import java.net.URI;

public class MainActivity extends Activity {
    private static final String PREFS = "camnet";
    private static final String KEY_SERVER = "server_url";
    private static final int REQ_PERMISSIONS = 101;

    private FrameLayout root;
    private WebView webView;
    private ProgressBar progress;
    private String serverUrl = "";

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        getWindow().setStatusBarColor(Color.parseColor("#09090b"));
        getWindow().setNavigationBarColor(Color.parseColor("#09090b"));

        root = new FrameLayout(this);
        root.setBackgroundColor(Color.parseColor("#09090b"));
        root.setOnApplyWindowInsetsListener((v, insets) -> {
            int top;
            int bottom;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
                Insets bars = insets.getInsets(WindowInsets.Type.systemBars());
                top = bars.top;
                bottom = bars.bottom;
            } else {
                top = insets.getSystemWindowInsetTop();
                bottom = insets.getSystemWindowInsetBottom();
            }
            v.setPadding(0, top, 0, bottom);
            return insets;
        });
        setContentView(root);

        SharedPreferences prefs = getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        serverUrl = prefs.getString(KEY_SERVER, "");
        if (serverUrl == null || serverUrl.isEmpty()) {
            showSetup(null);
        } else {
            openCamNet(serverUrl);
        }
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private GradientDrawable rounded(int fill, int stroke, int radiusDp, int strokeDp) {
        GradientDrawable drawable = new GradientDrawable();
        drawable.setShape(GradientDrawable.RECTANGLE);
        drawable.setColor(fill);
        drawable.setCornerRadius(dp(radiusDp));
        if (stroke != 0 && strokeDp > 0) {
            drawable.setStroke(dp(strokeDp), stroke);
        }
        return drawable;
    }

    private TextView textView(String text, float sp, int color, boolean bold) {
        TextView view = new TextView(this);
        view.setText(text);
        view.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        view.setTextColor(color);
        if (bold) view.setTypeface(Typeface.DEFAULT_BOLD);
        return view;
    }

    private void showSetup(String message) {
        destroyWebView();
        root.removeAllViews();

        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setPadding(dp(24), dp(64), dp(24), dp(24));
        box.setBackgroundColor(Color.parseColor("#09090b"));

        TextView eyebrow = textView("LOCAL CAMERA NETWORK", 11f, Color.parseColor("#60a5fa"), true);
        eyebrow.setLetterSpacing(0.12f);
        box.addView(eyebrow);

        TextView title = textView("CamNet", 32f, Color.WHITE, true);
        LinearLayout.LayoutParams titleLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        titleLp.topMargin = dp(6);
        box.addView(title, titleLp);

        TextView subtitle = textView(
                "Share this phone's camera with OBS, Windows and other apps on your local network.",
                14f, Color.parseColor("#a1a1aa"), false);
        subtitle.setLineSpacing(dp(3), 1f);
        LinearLayout.LayoutParams subLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        subLp.topMargin = dp(8);
        box.addView(subtitle, subLp);

        TextView label = textView("CamNet server address", 12f, Color.parseColor("#d4d4d8"), true);
        LinearLayout.LayoutParams labelLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        labelLp.topMargin = dp(32);
        box.addView(label, labelLp);

        EditText input = new EditText(this);
        input.setHint("192.168.1.235:3443");
        input.setHintTextColor(Color.parseColor("#52525b"));
        input.setTextColor(Color.WHITE);
        input.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f);
        input.setSingleLine(true);
        input.setImeOptions(EditorInfo.IME_ACTION_GO);
        input.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_VARIATION_URI);
        input.setBackground(rounded(Color.parseColor("#111114"), Color.parseColor("#27272a"), 10, 1));
        input.setPadding(dp(14), dp(13), dp(14), dp(13));
        if (serverUrl != null && !serverUrl.isEmpty()) {
            String shortUrl = serverUrl.replaceFirst("^https?://", "");
            input.setText(shortUrl);
        }
        LinearLayout.LayoutParams inputLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        inputLp.topMargin = dp(8);
        box.addView(input, inputLp);

        if (message != null && !message.isEmpty()) {
            TextView error = textView(message, 12f, Color.parseColor("#f87171"), false);
            LinearLayout.LayoutParams errLp = new LinearLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            errLp.topMargin = dp(8);
            box.addView(error, errLp);
        }

        Button connect = new Button(this);
        connect.setText("Connect");
        connect.setAllCaps(false);
        connect.setTextColor(Color.WHITE);
        connect.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f);
        connect.setTypeface(Typeface.DEFAULT_BOLD);
        connect.setBackground(rounded(Color.parseColor("#2563eb"), 0, 10, 0));
        connect.setPadding(dp(16), dp(13), dp(16), dp(13));
        LinearLayout.LayoutParams btnLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        btnLp.topMargin = dp(16);
        box.addView(connect, btnLp);

        TextView help = textView(
                "Open CamNet on your computer, then enter the HTTPS address shown in the dashboard (usually https://192.168.x.x:3443). On the same Wi-Fi network the app opens the mobile camera screen directly.",
                12f, Color.parseColor("#71717a"), false);
        help.setLineSpacing(dp(3), 1f);
        LinearLayout.LayoutParams helpLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        helpLp.topMargin = dp(20);
        box.addView(help, helpLp);

        Runnable submit = new Runnable() {
            @Override
            public void run() {
                String normalized = normalizeServer(input.getText().toString());
                if (normalized == null) {
                    Toast.makeText(MainActivity.this, "Enter a valid address like 192.168.1.235:3443", Toast.LENGTH_LONG).show();
                    return;
                }
                serverUrl = normalized;
                getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putString(KEY_SERVER, normalized).apply();
                openCamNet(normalized);
            }
        };
        connect.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) { submit.run(); }
        });
        input.setOnEditorActionListener((v, actionId, event) -> {
            if (actionId == EditorInfo.IME_ACTION_GO) {
                submit.run();
                return true;
            }
            return false;
        });

        root.addView(box, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    private String normalizeServer(String raw) {
        if (raw == null) return null;
        raw = raw.trim();
        if (raw.isEmpty()) return null;
        if (!raw.contains("://")) {
            String candidate = raw;
            int slash = candidate.indexOf('/');
            if (slash >= 0) candidate = candidate.substring(0, slash);
            boolean hasPort = candidate.matches("[^/:]+:\\d+");
            if (!hasPort) candidate = candidate + ":3443";
            raw = "https://" + candidate;
        }
        try {
            URI uri = new URI(raw);
            String scheme = uri.getScheme();
            if (scheme == null) return null;
            scheme = scheme.toLowerCase();
            if (!scheme.equals("http") && !scheme.equals("https")) return null;
            String host = uri.getHost();
            if (host == null || host.isEmpty()) return null;
            int port = uri.getPort();
            return scheme + "://" + host + (port > 0 ? ":" + port : "");
        } catch (Exception e) {
            return null;
        }
    }

    private void ensurePermissions() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return;
        if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED
                && checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            return;
        }
        requestPermissions(new String[] {
                Manifest.permission.CAMERA,
                Manifest.permission.RECORD_AUDIO
        }, REQ_PERMISSIONS);
    }

    private boolean hasCameraPermission() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.M) return true;
        return checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED;
    }

    private void buildWebView() {
        if (webView != null) return;
        WebView view = new WebView(this);
        view.setBackgroundColor(Color.BLACK);
        WebSettings settings = view.getSettings();
        settings.setJavaScriptEnabled(true);
        settings.setDomStorageEnabled(true);
        settings.setDatabaseEnabled(true);
        settings.setMediaPlaybackRequiresUserGesture(false);
        settings.setSupportMultipleWindows(false);
        settings.setJavaScriptCanOpenWindowsAutomatically(false);
        settings.setAllowFileAccess(false);
        settings.setAllowContentAccess(false);
        settings.setMixedContentMode(WebSettings.MIXED_CONTENT_COMPATIBILITY_MODE);
        settings.setUserAgentString(settings.getUserAgentString() + " CamNetAndroid");

        view.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(final PermissionRequest request) {
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        if (hasCameraPermission()) {
                            request.grant(request.getResources());
                        } else {
                            request.deny();
                            ensurePermissions();
                            Toast.makeText(MainActivity.this,
                                    "Allow camera permission, then tap Share again.",
                                    Toast.LENGTH_LONG).show();
                        }
                    }
                });
            }
        });

        view.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest request) {
                Uri uri = request.getUrl();
                String scheme = uri.getScheme();
                if (scheme != null && (scheme.equals("http") || scheme.equals("https"))) {
                    return false;
                }
                try {
                    startActivity(new Intent(Intent.ACTION_VIEW, uri));
                } catch (Exception ignored) {
                    /* ignore */
                }
                return true;
            }

            @Override
            public void onPageStarted(WebView v, String url, android.graphics.Bitmap favicon) {
                if (progress != null) progress.setVisibility(View.VISIBLE);
            }

            @Override
            public void onPageFinished(WebView v, String url) {
                if (progress != null) progress.setVisibility(View.GONE);
            }

            @Override
            public void onReceivedSslError(WebView v, SslErrorHandler handler, SslError error) {
                String errorUrl = error.getUrl();
                String host = errorUrl != null ? Uri.parse(errorUrl).getHost() : "";
                if (isLocalServerHost(host)) {
                    handler.proceed();
                } else {
                    handler.cancel();
                }
            }

            @Override
            public void onReceivedError(WebView v, WebResourceRequest request, WebResourceError error) {
                if (request.isForMainFrame()) {
                    showConnectionError(String.valueOf(error.getDescription()));
                }
            }
        });

        webView = view;
        progress = new ProgressBar(this);
        progress.setIndeterminate(true);
        root.addView(webView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        FrameLayout.LayoutParams progressLp = new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        progressLp.gravity = Gravity.CENTER;
        root.addView(progress, progressLp);
    }

    private boolean isLocalServerHost(String host) {
        if (host == null || host.isEmpty()) return false;
        String target = host.toLowerCase();
        try {
            String configured = URI.create(serverUrl).getHost();
            if (configured != null && configured.equalsIgnoreCase(target)) return true;
        } catch (Exception ignored) {
            /* ignore */
        }
        if (target.equals("localhost") || target.equals("127.0.0.1") || target.equals("10.0.2.2")) return true;
        if (target.startsWith("192.168.") || target.startsWith("10.")) return true;
        if (target.startsWith("172.")) {
            String[] parts = target.split("\\.");
            if (parts.length == 4) {
                try {
                    int second = Integer.parseInt(parts[1]);
                    return second >= 16 && second <= 31;
                } catch (NumberFormatException ignored) {
                    /* ignore */
                }
            }
        }
        return false;
    }

    private void openCamNet(String base) {
        destroyWebView();
        root.removeAllViews();
        buildWebView();
        ensurePermissions();
        webView.loadUrl(base + "/mobile");
    }

    private void destroyWebView() {
        if (webView != null) {
            ViewGroup parent = (ViewGroup) webView.getParent();
            if (parent != null) parent.removeView(webView);
            webView.stopLoading();
            webView.setWebChromeClient(null);
            webView.setWebViewClient(null);
            webView.destroy();
            webView = null;
        }
        if (progress != null) {
            ViewGroup parent = (ViewGroup) progress.getParent();
            if (parent != null) parent.removeView(progress);
            progress = null;
        }
    }

    private void showConnectionError(String detail) {
        destroyWebView();
        root.removeAllViews();

        LinearLayout box = new LinearLayout(this);
        box.setOrientation(LinearLayout.VERTICAL);
        box.setGravity(Gravity.CENTER);
        box.setPadding(dp(28), dp(28), dp(28), dp(28));
        box.setBackgroundColor(Color.parseColor("#09090b"));

        TextView title = textView("Cannot reach CamNet", 22f, Color.WHITE, true);
        title.setGravity(Gravity.CENTER);
        box.addView(title);

        TextView body = textView(
                "Make sure the CamNet server is running on your computer and this phone is on the same Wi-Fi network.\n\n"
                        + serverUrl + "\n" + (detail != null && !detail.isEmpty() ? "(" + detail + ")" : ""),
                13f, Color.parseColor("#a1a1aa"), false);
        body.setGravity(Gravity.CENTER);
        body.setLineSpacing(dp(3), 1f);
        LinearLayout.LayoutParams bodyLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        bodyLp.topMargin = dp(12);
        box.addView(body, bodyLp);

        Button retry = new Button(this);
        retry.setText("Retry");
        retry.setAllCaps(false);
        retry.setTextColor(Color.WHITE);
        retry.setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f);
        retry.setTypeface(Typeface.DEFAULT_BOLD);
        retry.setBackground(rounded(Color.parseColor("#2563eb"), 0, 10, 0));
        LinearLayout.LayoutParams retryLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        retryLp.topMargin = dp(24);
        box.addView(retry, retryLp);
        retry.setOnClickListener(v -> openCamNet(serverUrl));

        Button change = new Button(this);
        change.setText("Change server address");
        change.setAllCaps(false);
        change.setTextColor(Color.parseColor("#e4e4e7"));
        change.setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f);
        change.setBackground(rounded(Color.parseColor("#18181b"), Color.parseColor("#3f3f46"), 10, 1));
        LinearLayout.LayoutParams changeLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        changeLp.topMargin = dp(10);
        box.addView(change, changeLp);
        change.setOnClickListener(v -> showSetup("Enter the server address again."));

        root.addView(box, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
    }

    @Override
    public void onBackPressed() {
        if (webView != null && webView.canGoBack()) {
            webView.goBack();
            return;
        }
        if (webView != null) {
            new AlertDialog.Builder(this)
                    .setTitle("CamNet")
                    .setItems(new CharSequence[] { "Change server address", "Exit CamNet" }, (dialog, which) -> {
                        if (which == 0) showSetup(null);
                        else finish();
                    })
                    .show();
            return;
        }
        super.onBackPressed();
    }

    @Override
    protected void onDestroy() {
        destroyWebView();
        super.onDestroy();
    }
}
