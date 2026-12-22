#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
ResilMesh Android 双包构建脚本（无 Gradle 手工链）
  aapt2 compile/link → javac → d8 → zip classes.dex → zipalign → apksigner

用法：
  python3 build.py            # 构建并签名主控 + 分机两个 APK
  python3 build.py master     # 只构建主控
  python3 build.py member     # 只构建分机

工具链自动探测（Windows / Linux / macOS）：
  JAVA_HOME     可选；未设置时从 PATH 或常见 JDK 17+ 安装目录查找
  ANDROID_SDK   可选；也支持 ANDROID_HOME / ANDROID_SDK_ROOT，或自动查找常见 SDK 目录
  需含 platforms/android-34+ 的 android.jar 与 build-tools（aapt2/d8/zipalign/apksigner）
"""
import os, sys, shutil, subprocess, time, zipfile

ROOT = os.path.dirname(os.path.abspath(__file__))
IS_WIN = os.name == "nt"
EXE_SUFFIX = ".exe" if IS_WIN else ""


def _first_existing(paths):
    for p in paths:
        if p and os.path.exists(p):
            return p
    return None


def _javac_in(java_home):
    if not java_home:
        return None
    cand = os.path.join(java_home, "bin", "javac" + EXE_SUFFIX)
    return cand if os.path.exists(cand) else None


def find_java_home():
    env = os.environ.get("JAVA_HOME")
    if _javac_in(env):
        return env
    jc = shutil.which("javac")
    if jc:
        return os.path.dirname(os.path.dirname(os.path.realpath(jc)))
    candidates = []
    if IS_WIN:
        program_files = os.environ.get("ProgramFiles", r"C:\Program Files")
        local_app = os.environ.get("LOCALAPPDATA", "")
        for base in (
            os.path.join(program_files, "Android", "Android Studio", "jbr"),
            os.path.join(program_files, "Java"),
            os.path.join(local_app, "Programs", "Eclipse Adoptium"),
            os.path.join(local_app, "Programs", "Microsoft"),
            r"D:\KazumiDev\jdk",
            r"D:\android-tools",
            r"C:\Program Files\Microsoft",
        ):
            if not os.path.isdir(base):
                continue
            if _javac_in(base):
                candidates.append(base)
            try:
                for name in sorted(os.listdir(base), reverse=True):
                    p = os.path.join(base, name)
                    if os.path.isdir(p) and _javac_in(p):
                        candidates.append(p)
            except OSError:
                pass
    else:
        for base in ("/usr/lib/jvm", os.path.expanduser("~/.sdkman/candidates/java")):
            try:
                for name in sorted(os.listdir(base), reverse=True):
                    p = os.path.join(base, name)
                    if os.path.isdir(p) and _javac_in(p):
                        candidates.append(p)
            except OSError:
                pass
        for p in ("/home/user/android-tools", "/opt"):
            if not os.path.isdir(p):
                continue
            try:
                for name in sorted(os.listdir(p), reverse=True):
                    if "jdk" in name.lower() or "java" in name.lower():
                        cand = os.path.join(p, name)
                        if _javac_in(cand):
                            candidates.append(cand)
            except OSError:
                pass
    return candidates[0] if candidates else None


def _tool_in(build_tools_dir, name):
    exts = (name + EXE_SUFFIX, name + ".bat", name + ".cmd", name) if IS_WIN else (name, name + ".bat", name + ".cmd")
    for fn in exts:
        p = os.path.join(build_tools_dir, fn)
        if os.path.exists(p):
            return p
    return None


def _valid_build_tools(d):
    return all(_tool_in(d, n) for n in ("aapt2", "d8", "zipalign", "apksigner"))


def find_android_sdk():
    def has_sdk(sdk):
        return bool(sdk and os.path.isdir(os.path.join(sdk, "platforms")) and os.path.isdir(os.path.join(sdk, "build-tools")))

    for env_name in ("ANDROID_SDK", "ANDROID_HOME", "ANDROID_SDK_ROOT"):
        val = os.environ.get(env_name)
        if has_sdk(val):
            return val
    aapt = shutil.which("aapt2")
    if aapt:
        # <sdk>/build-tools/<ver>/aapt2[.exe]
        sdk = os.path.dirname(os.path.dirname(os.path.dirname(os.path.realpath(aapt))))
        if has_sdk(sdk):
            return sdk
    candidates = []
    if IS_WIN:
        local_app = os.environ.get("LOCALAPPDATA", "")
        candidates = [
            os.path.join(local_app, "Android", "Sdk"),
            r"D:\android-sdk",
            r"D:\Android\Sdk",
            r"C:\Android\Sdk",
            os.path.expanduser(r"~\AppData\Local\Android\Sdk"),
        ]
    else:
        candidates = [
            "/home/user/android-sdk",
            "/opt/android-sdk",
            "/usr/local/lib/android/sdk",
            os.path.expanduser("~/Android/Sdk"),
            os.path.expanduser("~/Library/Android/sdk"),
        ]
    for c in candidates:
        if has_sdk(c):
            return c
    return None


def _version_key(name):
    parts = []
    for p in name.replace("-", ".").split("."):
        try:
            parts.append(int(p))
        except ValueError:
            parts.append(0)
    return tuple(parts)


def resolve_android_platforms(sdk):
    bt_root = os.path.join(sdk, "build-tools")
    bt_versions = [d for d in os.listdir(bt_root) if _valid_build_tools(os.path.join(bt_root, d))]
    if not bt_versions:
        raise SystemExit("未在 %s 找到可用的 build-tools（需要 aapt2/d8/zipalign/apksigner）" % bt_root)
    bt_version = sorted(bt_versions, key=_version_key, reverse=True)[0]
    bt_dir = os.path.join(bt_root, bt_version)

    pf_root = os.path.join(sdk, "platforms")
    available = []
    for d in os.listdir(pf_root):
        jar = os.path.join(pf_root, d, "android.jar")
        if d.startswith("android-") and os.path.exists(jar):
            try:
                api = int(d.split("-", 1)[1])
            except ValueError:
                continue
            available.append((api, d, jar))
    if not available:
        raise SystemExit("未在 %s 找到带 android.jar 的平台（需要 android-34 或更高）" % pf_root)
    # 优先 android-34；没有则用已安装的最高版本（编译目标仍锁定 targetSdk 34）
    exact = [x for x in available if x[0] == 34]
    chosen = exact[0] if exact else sorted(available, key=lambda x: x[0], reverse=True)[0]
    if chosen[0] < 34:
        raise SystemExit("Android 平台版本过低：需要 android-34 或更高，当前 %s" % chosen[1])
    tools = {n: _tool_in(bt_dir, n) for n in ("aapt2", "d8", "zipalign", "apksigner")}
    return bt_version, tools, os.path.basename(chosen[1]), chosen[2]


JAVA_HOME = find_java_home()
ANDROID_SDK = find_android_sdk()
if not JAVA_HOME or not _javac_in(JAVA_HOME):
    raise SystemExit("未找到 JDK（需要 JDK 17+）。请安装 JDK 或设置 JAVA_HOME 环境变量。")
if not ANDROID_SDK:
    raise SystemExit("未找到 Android SDK。请设置 ANDROID_SDK 或 ANDROID_HOME，并安装 platform android-34+ 与 build-tools。")

BUILD_TOOLS_VERSION, TOOLS, PLATFORM_NAME, ANDROID_JAR = resolve_android_platforms(ANDROID_SDK)
AAPT2 = TOOLS["aapt2"]
D8 = TOOLS["d8"]
ZIPALIGN = TOOLS["zipalign"]
APKSIGNER = TOOLS["apksigner"]
JAVAC = os.path.join(JAVA_HOME, "bin", "javac" + EXE_SUFFIX)
KEYTOOL = os.path.join(JAVA_HOME, "bin", "keytool" + EXE_SUFFIX)

VERSION_NAME = "0.4.2"
VERSION_CODE = "402"
MIN_SDK = "26"
TARGET_SDK = "34"

KEYSTORE = os.path.join(ROOT, "keystore", "resilmesh-release.jks")
KS_PASS = "resilmesh2026"
KS_ALIAS = "resilmesh"

FLAVORS = {
    "master": {
        "pkg": "com.resilmesh.master",
        "out": "ResilMesh-Master-v%s.apk" % VERSION_NAME,
    },
    "member": {
        "pkg": "com.resilmesh.member",
        "out": "ResilMesh-Member-v%s.apk" % VERSION_NAME,
    },
}

ENV = dict(os.environ)
ENV["JAVA_HOME"] = JAVA_HOME
ENV["PATH"] = os.path.join(JAVA_HOME, "bin") + os.pathsep + os.path.dirname(D8) + os.pathsep + ENV.get("PATH", "")
# 本地构建不应走外部代理
for k in ("HTTP_PROXY", "HTTPS_PROXY", "http_proxy", "https_proxy", "ALL_PROXY", "all_proxy"):
    ENV.pop(k, None)


def run(cmd, cwd=None, quiet=False, check=True):
    cmd = [str(c) for c in cmd]
    if IS_WIN and cmd[0].lower().endswith((".bat", ".cmd")):
        cmd = [os.environ.get("COMSPEC", "cmd.exe"), "/c"] + cmd
    if not quiet:
        print("  $", " ".join(cmd[:6]) + (" …" if len(cmd) > 6 else ""))
    p = subprocess.run(cmd, cwd=cwd, env=ENV, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    if p.returncode != 0:
        print(p.stdout)
        if check:
            raise SystemExit("命令失败（exit %d）：%s" % (p.returncode, cmd[0]))
    return p


def ensure_keystore():
    os.makedirs(os.path.dirname(KEYSTORE), exist_ok=True)
    if os.path.exists(KEYSTORE):
        return
    print("[keystore] 生成测试签名密钥（仅用于演练，请勿用于正式发布）…")
    run([KEYTOOL, "-genkeypair", "-v",
         "-keystore", KEYSTORE, "-alias", KS_ALIAS,
         "-keyalg", "RSA", "-keysize", "2048", "-validity", "10000",
         "-storepass", KS_PASS, "-keypass", KS_PASS,
         "-dname", "CN=ResilMesh Test, OU=Emergency Mesh, O=ResilMesh Project, L=Guangzhou, ST=Guangdong, C=CN"],
        quiet=True)


def build(flavor):
    cfg = FLAVORS[flavor]
    src = os.path.join(ROOT, flavor)
    common = os.path.join(ROOT, "common", "java")
    build_dir = os.path.join(ROOT, "build", flavor)
    if os.path.exists(build_dir):
        shutil.rmtree(build_dir)
    for sub in ("res", "gen", "classes", "dex"):
        os.makedirs(os.path.join(build_dir, sub), exist_ok=True)
    dist_dir = os.path.join(ROOT, "dist")
    os.makedirs(dist_dir, exist_ok=True)

    t0 = time.time()
    print("== 构建 %s（%s）==" % (flavor, cfg["pkg"]))

    # 1. 资源编译
    res_zip = os.path.join(build_dir, "res.zip")
    run([AAPT2, "compile", "--dir", os.path.join(src, "res"), "-o", res_zip])

    # 2. 资源链接 + 资产打包 + 清单合并 → 基础 APK（无 dex）
    base_apk = os.path.join(build_dir, "base.apk")
    run([AAPT2, "link",
         "-o", base_apk,
         "-I", ANDROID_JAR,
         "--manifest", os.path.join(src, "AndroidManifest.xml"),
         "-R", res_zip,
         "-A", os.path.join(src, "assets"),
         "--java", os.path.join(build_dir, "gen"),
         "--min-sdk-version", MIN_SDK,
         "--target-sdk-version", TARGET_SDK,
         "--version-code", VERSION_CODE,
         "--version-name", VERSION_NAME,
         "--auto-add-overlay"])

    # 3. 编译 Java
    java_files = []
    for base, _dirs, files in os.walk(common):
        for fn in files:
            if fn.endswith(".java"):
                java_files.append(os.path.join(base, fn))
    classes_dir = os.path.join(build_dir, "classes")
    run([JAVAC, "-encoding", "UTF-8", "-source", "8", "-target", "8",
         "-Xlint:-options", "-nowarn",
         "-bootclasspath", ANDROID_JAR, "-classpath", ANDROID_JAR,
         "-d", classes_dir] + sorted(java_files))

    # 4. d8 → classes.dex
    class_files = []
    for base, _dirs, files in os.walk(classes_dir):
        for fn in files:
            if fn.endswith(".class"):
                class_files.append(os.path.join(base, fn))
    dex_dir = os.path.join(build_dir, "dex")
    run([D8, "--release", "--min-api", MIN_SDK, "--lib", ANDROID_JAR,
         "--output", dex_dir] + sorted(class_files))

    # 5. 把 classes.dex 加进 APK 根部
    with zipfile.ZipFile(base_apk, "a", zipfile.ZIP_DEFLATED) as z:
        z.write(os.path.join(dex_dir, "classes.dex"), "classes.dex")

    # 6. zipalign（必须在签名前）
    aligned_apk = os.path.join(build_dir, "aligned.apk")
    run([ZIPALIGN, "-f", "-p", "4", base_apk, aligned_apk])

    # 7. apksigner 签名（v1+v2+v3）
    out_apk = os.path.join(dist_dir, cfg["out"])
    run([APKSIGNER, "sign",
         "--ks", KEYSTORE, "--ks-key-alias", KS_ALIAS,
         "--ks-pass", "pass:" + KS_PASS, "--key-pass", "pass:" + KS_PASS,
         "--v1-signing-enabled", "true", "--v2-signing-enabled", "true", "--v3-signing-enabled", "true",
         "--out", out_apk, aligned_apk])

    # 8. 校验
    p = run([APKSIGNER, "verify", "--verbose", "--print-certs", out_apk], quiet=True)
    verified = "Verifies" in p.stdout and "Verified using v2 scheme (APK Signature Scheme v2): true" in p.stdout
    p2 = run([AAPT2, "dump", "badging", out_apk], quiet=True)
    badging = p2.stdout
    lines = [ln for ln in badging.splitlines() if ln.startswith("package:") or ln.startswith("application-label:") or ln.startswith("launchable-activity:") or ln.startswith("sdkVersion:") or ln.startswith("targetSdkVersion:") or ln.startswith("uses-permission:")]
    size_mb = os.path.getsize(out_apk) / 1024.0 / 1024.0
    print("  ✓ 产出 %s（%.2f MB，用时 %.1fs）" % (os.path.relpath(out_apk, ROOT), size_mb, time.time() - t0))
    for ln in lines:
        print("    " + ln)
    print("    签名校验：" + ("通过（v1+v2+v3）" if verified else "需人工检查"))
    if not verified:
        print(p.stdout)
        raise SystemExit("APK 签名校验失败")
    return out_apk


def main():
    if hasattr(sys.stdout, "reconfigure"):
        try:
            sys.stdout.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass
    print("[toolchain] JDK: %s" % JAVA_HOME)
    print("[toolchain] Android SDK: %s · build-tools %s · platform %s" % (ANDROID_SDK, BUILD_TOOLS_VERSION, PLATFORM_NAME))
    ensure_keystore()
    targets = sys.argv[1:] or ["master", "member"]
    for t in targets:
        if t not in FLAVORS:
            raise SystemExit("未知 flavor：%s（可选 master / member）" % t)
    outs = []
    for t in targets:
        outs.append(build(t))
    print("\n全部完成：")
    for o in outs:
        print("  " + os.path.relpath(o, ROOT) + "  (%.2f MB)" % (os.path.getsize(o) / 1024.0 / 1024.0))


if __name__ == "__main__":
    main()