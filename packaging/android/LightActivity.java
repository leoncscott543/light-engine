package dev.lightengine.preview;

import android.app.Activity;
import android.graphics.Color;
import android.os.Bundle;
import android.os.ParcelFileDescriptor;
import android.util.Base64;
import android.webkit.JavascriptInterface;
import android.webkit.WebResourceRequest;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

public final class LightActivity extends Activity {
    private static final String PAGE = "file:///android_asset/terminal.html";

    static {
        System.loadLibrary("light_pty");
    }

    private static native int[] launch(String executable, int columns, int rows) throws IOException;
    private static native void resize(int fd, int columns, int rows);
    private static native void hangup(int pid);
    private static native int waitForChild(int pid);

    private final Object terminalLock = new Object();
    private ParcelFileDescriptor master;
    private ParcelFileDescriptor.AutoCloseOutputStream input;
    private int child = -1;
    private volatile boolean closed;
    private WebView view;

    @Override
    public void onCreate(Bundle state) {
        super.onCreate(state);
        view = new WebView(this);
        view.setBackgroundColor(Color.BLACK);
        view.getSettings().setJavaScriptEnabled(true);
        view.getSettings().setAllowFileAccess(false);
        view.getSettings().setAllowContentAccess(false);
        view.setWebViewClient(new WebViewClient() {
            @Override
            public boolean shouldOverrideUrlLoading(WebView unused, WebResourceRequest request) {
                return !PAGE.equals(request.getUrl().toString());
            }
        });
        view.addJavascriptInterface(new TerminalBridge(), "LightTerminal");
        setContentView(view);
        view.loadUrl(PAGE);
    }

    public final class TerminalBridge {
        @JavascriptInterface
        public void start(int columns, int rows) {
            synchronized (terminalLock) {
                if (closed || child != -1) return;
                try {
                    String executable = new File(getApplicationInfo().nativeLibraryDir, "liblight_exec.so").getPath();
                    int[] terminal = launch(executable, columns, rows);
                    child = terminal[0];
                    master = ParcelFileDescriptor.adoptFd(terminal[1]);
                    input = new ParcelFileDescriptor.AutoCloseOutputStream(ParcelFileDescriptor.dup(master.getFileDescriptor()));
                    var output = new ParcelFileDescriptor.AutoCloseInputStream(ParcelFileDescriptor.dup(master.getFileDescriptor()));
                    int pid = child;
                    new Thread(() -> readTerminal(output, pid), "Light terminal").start();
                } catch (IOException error) {
                    int pid = child;
                    closeTerminal();
                    child = -1;
                    if (pid > 0) new Thread(() -> waitForChild(pid), "Light cleanup").start();
                    showExit(1);
                }
            }
        }

        @JavascriptInterface
        public void write(String data) {
            synchronized (terminalLock) {
                if (input == null || data.length() > 8192) return;
                try {
                    input.write(data.getBytes(StandardCharsets.UTF_8));
                } catch (IOException ignored) {
                    // The reader observes the process exit and updates the terminal.
                }
            }
        }

        @JavascriptInterface
        public void setSize(int columns, int rows) {
            synchronized (terminalLock) {
                if (master != null) resize(master.getFd(), columns, rows);
            }
        }
    }

    private void readTerminal(ParcelFileDescriptor.AutoCloseInputStream output, int pid) {
        try (ParcelFileDescriptor.AutoCloseInputStream stream = output) {
            byte[] buffer = new byte[8192];
            int count;
            while ((count = stream.read(buffer)) != -1) {
                String data = Base64.encodeToString(buffer, 0, count, Base64.NO_WRAP);
                runOnUiThread(() -> {
                    if (!closed) view.evaluateJavascript("receive('" + data + "')", null);
                });
            }
        } catch (IOException ignored) {
            // Android PTYs return EIO when their last slave descriptor closes.
        }
        int status = waitForChild(pid);
        synchronized (terminalLock) {
            child = -1;
            closeTerminal();
        }
        showExit(status);
    }

    private void showExit(int status) {
        runOnUiThread(() -> {
            if (!closed) view.evaluateJavascript("exited(" + status + ")", null);
        });
    }

    private void closeTerminal() {
        if (child > 0) hangup(child);
        try {
            if (input != null) input.close();
        } catch (IOException ignored) {
            // The child may already have closed the peer.
        }
        try {
            if (master != null) master.close();
        } catch (IOException ignored) {
            // The activity is releasing the terminal.
        }
        input = null;
        master = null;
    }

    @Override
    protected void onDestroy() {
        synchronized (terminalLock) {
            closed = true;
            closeTerminal();
        }
        view.removeJavascriptInterface("LightTerminal");
        view.destroy();
        super.onDestroy();
    }
}
