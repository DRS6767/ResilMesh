package com.resilmesh.app;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.PackageInfo;
import android.net.wifi.WifiManager;
import android.os.BatteryManager;
import android.os.Build;
import android.os.PowerManager;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.os.VibratorManager;
import android.view.WindowManager;
import android.webkit.JavascriptInterface;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.IOException;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.NetworkInterface;
import java.net.SocketAddress;
import java.net.SocketException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Enumeration;
import java.util.List;

/**
 * ResiliMesh 安卓壳的原生桥：
 *  - UDP 收发（房间 socket：主控绑定 47820 固定端口、分机绑定临时端口；中继/世界广播 socket：所有设备绑定 47900）
 *  - 设备信息（机型 / Android 版本 / 电量 / 充电 / 温度 / 本机 IPv4 列表）
 *  - 振动、Toast、屏幕常亮
 *
 * 协议状态机全部在 WebView 的 JS 中；原生层只做“搬运工”，通过轮询 poll() 把收到的 UDP 报文交给 JS。
 */
public class UdpBridge {

    public static final int DISCOVERY_PORT = 47820;
    /** 中继 / 世界频道发现用的固定组播（广播）端口：所有设备（主控与分机）都监听，用于多跳中继发现与转发 */
    public static final int MESH_PORT = 47900;
    private static final int MAX_QUEUE = 400;
    private static final int MAX_PACKET = 16384;

    private final Activity activity;
    private final Context appContext;
    private final String mode;          // "master" | "member"
    private final ArrayDeque<String> inbox = new ArrayDeque<String>();
    private final Object lock = new Object();

    private DatagramSocket socket;
    private Thread rxThread;
    private DatagramSocket meshSocket;
    private Thread meshRxThread;
    private volatile boolean running = false;
    private volatile String udpError = "";
    private volatile boolean meshRunning = false;
    private volatile String meshError = "";
    private volatile boolean broadcastEnabled = false;
    private WifiManager.WifiLock wifiLock;
    private WifiManager.MulticastLock multicastLock;

    public UdpBridge(Activity activity, String mode) {
        this.activity = activity;
        this.appContext = activity.getApplicationContext();
        this.mode = "master".equals(mode) ? "master" : "member";
        startUdp();
        startMeshUdp();
        // 默认使用标准 Wi‑Fi 锁（非 HIGH_PERF），省电模式不会额外提高射频功耗；均衡模式可显式切回高性能
        enableWifiLock();
    }

    /* ---------------- UDP ---------------- */

    private void startUdp() {
        try {
            if ("master".equals(mode)) {
                socket = new DatagramSocket(null);
                socket.setReuseAddress(true);
                socket.bind(new InetSocketAddress(DISCOVERY_PORT));
            } else {
                socket = new DatagramSocket(null);
                socket.setReuseAddress(true);
                socket.bind(new InetSocketAddress(0));
            }
            socket.setBroadcast(true);
            broadcastEnabled = true;
            running = true;
            rxThread = new Thread(new Runnable() {
                @Override public void run() { rxLoop(socket, false); }
            }, "resilmesh-udp-rx");
            rxThread.setDaemon(true);
            rxThread.start();
        } catch (Exception e) {
            udpError = e.getClass().getSimpleName() + ": " + String.valueOf(e.getMessage());
            running = false;
            if (socket != null) { try { socket.close(); } catch (Exception ignored) {} socket = null; }
        }
    }

    /** 中继 / 世界频道广播套接字：所有设备绑定同一个固定端口 47900（带 reuseAddress，同机双开也能同时绑定） */
    private void startMeshUdp() {
        try {
            meshSocket = new DatagramSocket(null);
            meshSocket.setReuseAddress(true);
            meshSocket.bind(new InetSocketAddress(MESH_PORT));
            meshSocket.setBroadcast(true);
            meshRunning = true;
            meshRxThread = new Thread(new Runnable() {
                @Override public void run() { rxLoop(meshSocket, true); }
            }, "resilmesh-mesh-rx");
            meshRxThread.setDaemon(true);
            meshRxThread.start();
        } catch (Exception e) {
            meshError = e.getClass().getSimpleName() + ": " + String.valueOf(e.getMessage());
            meshRunning = false;
            if (meshSocket != null) { try { meshSocket.close(); } catch (Exception ignored) {} meshSocket = null; }
        }
    }

    private void rxLoop(DatagramSocket sock, boolean mesh) {
        byte[] buf = new byte[MAX_PACKET];
        while (mesh ? meshRunning : running) {
            try {
                DatagramPacket pkt = new DatagramPacket(buf, buf.length);
                sock.receive(pkt);
                int len = pkt.getLength();
                if (len <= 0 || len > MAX_PACKET) continue;
                String text = new String(pkt.getData(), pkt.getOffset(), len, StandardCharsets.UTF_8);
                JSONObject data;
                try { data = new JSONObject(text); } catch (Exception e) { continue; }
                String from = "0.0.0.0";
                int fromPort = 0;
                SocketAddress addr = pkt.getSocketAddress();
                if (addr instanceof InetSocketAddress) {
                    InetSocketAddress isa = (InetSocketAddress) addr;
                    InetAddress a = isa.getAddress();
                    from = a != null ? a.getHostAddress() : "0.0.0.0";
                    fromPort = isa.getPort();
                }
                JSONObject ev = new JSONObject();
                ev.put("ev", "udp");
                ev.put("from", from);
                ev.put("port", fromPort);
                ev.put("sock", mesh ? "mesh" : "room");
                ev.put("data", data);
                pushEvent(ev.toString());
            } catch (IOException e) {
                if (mesh ? !meshRunning : !running) break;
                // 单个报文异常不终止接收线程
            } catch (Exception e) {
                // JSON 等异常，忽略该包
            }
        }
    }

    private void pushEvent(String evJson) {
        synchronized (lock) {
            while (inbox.size() >= MAX_QUEUE) inbox.pollFirst();
            inbox.addLast(evJson);
        }
    }

    @JavascriptInterface
    public String poll() {
        synchronized (lock) {
            if (inbox.isEmpty()) return "";
            StringBuilder sb = new StringBuilder();
            sb.append('[');
            boolean first = true;
            while (!inbox.isEmpty()) {
                if (!first) sb.append(',');
                sb.append(inbox.pollFirst());
                first = false;
            }
            sb.append(']');
            return sb.toString();
        }
    }

    private String doSend(JSONObject req) {
        boolean useMesh = "mesh".equals(req.optString("sock", "room"));
        DatagramSocket out = useMesh ? meshSocket : socket;
        boolean alive = useMesh ? meshRunning : running;
        if (out == null || !alive) return useMesh ? "err:mesh_not_ready" : "err:udp_not_ready";
        String ip = req.optString("ip", "");
        int defaultPort = useMesh ? MESH_PORT : DISCOVERY_PORT;
        int port = req.optInt("port", defaultPort);
        if (port <= 0) port = defaultPort;
        Object dataObj = req.opt("data");
        if (ip == null || ip.length() == 0 || port <= 0 || port > 65535 || dataObj == null) return "err:bad_args";
        try {
            String payload = dataObj instanceof JSONObject ? ((JSONObject) dataObj).toString() : String.valueOf(dataObj);
            byte[] bytes = payload.getBytes(StandardCharsets.UTF_8);
            if (bytes.length > 8000) return "err:payload_too_large";
            InetAddress target = InetAddress.getByName(ip);
            boolean isBroadcast = isBroadcastAddress(ip, target);
            if (isBroadcast) {
                try { out.setBroadcast(true); if (out == socket) broadcastEnabled = true; } catch (Exception ignored) {}
            }
            DatagramPacket pkt = new DatagramPacket(bytes, bytes.length, target, port);
            out.send(pkt);
            return "ok";
        } catch (Exception e) {
            return "err:" + e.getClass().getSimpleName();
        }
    }

    private static boolean isBroadcastAddress(String ip, InetAddress target) {
        return "255.255.255.255".equals(ip) || ip.endsWith(".255") || target.isMulticastAddress();
    }

    /* ---------------- 设备信息 ---------------- */

    @JavascriptInterface
    public String info() {
        JSONObject o = new JSONObject();
        try {
            o.put("mode", mode);
            o.put("packageName", appContext.getPackageName());
            o.put("version", versionName());
            o.put("model", Build.MODEL == null ? "" : Build.MODEL);
            o.put("manufacturer", Build.MANUFACTURER == null ? "" : Build.MANUFACTURER);
            o.put("android", Build.VERSION.RELEASE == null ? "" : Build.VERSION.RELEASE);
            o.put("sdkInt", Build.VERSION.SDK_INT);
            o.put("localIps", new JSONArray(localIps()));
            o.put("udpReady", running && socket != null);
            o.put("udpError", udpError == null ? "" : udpError);
            o.put("port", socket != null && running ? socket.getLocalPort() : 0);
            o.put("meshReady", meshRunning && meshSocket != null);
            o.put("meshError", meshError == null ? "" : meshError);
            o.put("meshPort", meshRunning && meshSocket != null ? meshSocket.getLocalPort() : 0);

            Intent battery = appContext.registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
            if (battery != null) {
                int level = battery.getIntExtra(BatteryManager.EXTRA_LEVEL, -1);
                int scale = battery.getIntExtra(BatteryManager.EXTRA_SCALE, -1);
                if (level >= 0 && scale > 0) {
                    o.put("batteryPct", Math.round(level * 100f / scale));
                } else {
                    o.put("batteryPct", JSONObject.NULL);
                }
                int status = battery.getIntExtra(BatteryManager.EXTRA_STATUS, -1);
                boolean charging = status == BatteryManager.BATTERY_STATUS_CHARGING || status == BatteryManager.BATTERY_STATUS_FULL;
                int plugged = battery.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0);
                o.put("charging", charging || plugged != 0);
                int temp = battery.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, Integer.MIN_VALUE);
                if (temp == Integer.MIN_VALUE || temp <= 0 || temp > 1500) {
                    o.put("tempC", JSONObject.NULL);
                } else {
                    o.put("tempC", Math.round(temp / 10.0 * 10.0) / 10.0);
                }
            } else {
                o.put("batteryPct", JSONObject.NULL);
                o.put("charging", false);
                o.put("tempC", JSONObject.NULL);
            }
            // 系统省电模式（仅展示/参考，真正的降档由页面省电模式与低电量自动策略控制）
            try {
                PowerManager pm = (PowerManager) appContext.getSystemService(Context.POWER_SERVICE);
                o.put("systemSaver", pm != null && pm.isPowerSaveMode());
            } catch (Exception ignored) {
                o.put("systemSaver", false);
            }
        } catch (Exception e) {
            try { o.put("infoError", e.getClass().getSimpleName()); } catch (Exception ignored) {}
        }
        return o.toString();
    }

    private String versionName() {
        try {
            PackageInfo pi = appContext.getPackageManager().getPackageInfo(appContext.getPackageName(), 0);
            return pi.versionName == null ? "" : pi.versionName;
        } catch (Exception e) {
            return "";
        }
    }

    private List<String> localIps() {
        List<String> list = new ArrayList<String>();
        try {
            Enumeration<NetworkInterface> ifs = NetworkInterface.getNetworkInterfaces();
            if (ifs == null) return list;
            while (ifs.hasMoreElements()) {
                NetworkInterface ni = ifs.nextElement();
                if (ni == null || !ni.isUp() || ni.isLoopback()) continue;
                Enumeration<InetAddress> addrs = ni.getInetAddresses();
                while (addrs.hasMoreElements()) {
                    InetAddress a = addrs.nextElement();
                    if (a instanceof Inet4Address && !a.isLoopbackAddress() && !a.isLinkLocalAddress()) {
                        String ip = a.getHostAddress();
                        if (ip != null && !list.contains(ip)) list.add(ip);
                    }
                }
            }
        } catch (Exception ignored) {}
        // 排序：优先 192.168 / 10. / 172.16-31 私网地址，其次是其他
        Collections.sort(list, new java.util.Comparator<String>() {
            @Override public int compare(String a, String b) { return score(b) - score(a); }
            private int score(String ip) {
                if (ip.startsWith("192.168.")) return 3;
                if (ip.startsWith("10.")) return 2;
                if (ip.startsWith("172.")) return 1;
                return 0;
            }
        });
        return list;
    }

    /* ---------------- 命令分发 ---------------- */

    @JavascriptInterface
    public String cmd(String json) {
        if (json == null) return "err:empty";
        try {
            JSONObject req = new JSONObject(json);
            String cmd = req.optString("cmd", "");
            if ("send".equals(cmd)) {
                return doSend(req);
            } else if ("vibrate".equals(cmd)) {
                int ms = req.optInt("ms", 30);
                if (ms < 1) ms = 1;
                if (ms > 1500) ms = 1500;
                doVibrate(ms);
                return "ok";
            } else if ("toast".equals(cmd)) {
                final String text = req.optString("text", "");
                if (text.length() > 0) {
                    activity.runOnUiThread(new Runnable() {
                        @Override public void run() { Toast.makeText(appContext, text, Toast.LENGTH_SHORT).show(); }
                    });
                }
                return "ok";
            } else if ("setKeepScreenOn".equals(cmd)) {
                final boolean on = req.optBoolean("on", false);
                activity.runOnUiThread(new Runnable() {
                    @Override public void run() {
                        if (on) activity.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                        else activity.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                    }
                });
                return "ok";
            } else if ("setPowerMode".equals(cmd)) {
                // smart / ultra：标准 Wi‑Fi 锁；balanced：高性能 Wi‑Fi 锁（用户显式选择时才会提高射频功耗）
                String pm = req.optString("mode", "smart");
                int lockMode = "balanced".equals(pm)
                        ? WifiManager.WIFI_MODE_FULL_HIGH_PERF
                        : WifiManager.WIFI_MODE_FULL;
                acquireWifiLock(lockMode);
                return "ok";
            }
            return "err:unknown_cmd";
        } catch (Exception e) {
            return "err:" + e.getClass().getSimpleName();
        }
    }

    private void doVibrate(int ms) {
        try {
            Vibrator v = null;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                VibratorManager vm = (VibratorManager) appContext.getSystemService(Context.VIBRATOR_MANAGER_SERVICE);
                if (vm != null) v = vm.getDefaultVibrator();
            }
            if (v == null) v = (Vibrator) appContext.getSystemService(Context.VIBRATOR_SERVICE);
            if (v == null || !v.hasVibrator()) return;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                v.vibrate(VibrationEffect.createOneShot(ms, VibrationEffect.DEFAULT_AMPLITUDE));
            } else {
                v.vibrate(ms);
            }
        } catch (Exception ignored) {}
    }

    private void enableWifiLock() {
        acquireWifiLock(WifiManager.WIFI_MODE_FULL);
    }

    private void acquireWifiLock(int mode) {
        try {
            WifiManager wm = (WifiManager) appContext.getSystemService(Context.WIFI_SERVICE);
            if (wm == null) return;
            if (wifiLock != null) {
                try { if (wifiLock.isHeld()) wifiLock.release(); } catch (Exception ignored) {}
                wifiLock = null;
            }
            wifiLock = wm.createWifiLock(mode, "resilmesh:lan");
            wifiLock.setReferenceCounted(false);
            wifiLock.acquire();
            if (multicastLock == null) {
                multicastLock = wm.createMulticastLock("resilmesh:lan-discovery");
                multicastLock.setReferenceCounted(false);
                multicastLock.acquire();
            }
        } catch (Exception ignored) {}
    }

    public void destroy() {
        running = false;
        if (socket != null) { try { socket.close(); } catch (Exception ignored) {} socket = null; }
        if (rxThread != null) { try { rxThread.interrupt(); } catch (Exception ignored) {} rxThread = null; }
        meshRunning = false;
        if (meshSocket != null) { try { meshSocket.close(); } catch (Exception ignored) {} meshSocket = null; }
        if (meshRxThread != null) { try { meshRxThread.interrupt(); } catch (Exception ignored) {} meshRxThread = null; }
        if (wifiLock != null) { try { if (wifiLock.isHeld()) wifiLock.release(); } catch (Exception ignored) {} wifiLock = null; }
        if (multicastLock != null) { try { if (multicastLock.isHeld()) multicastLock.release(); } catch (Exception ignored) {} multicastLock = null; }
    }
}