#!/usr/bin/env python3
"""Measurement only, never merged: agy against a stand-in Gemini endpoint, on a GitHub runner.

Installs agy by the publisher's own script, points it at a stub on 127.0.0.1 with a dummy API
key, and records what it asked the stub, what it wrote outside ~/.gemini, and where it tried
to connect. It refuses to run anywhere but a GitHub-hosted runner: agy has no setting that
moves its home, so on a person's machine this would write into their real ~/.gemini.

Bodies are never stored, only their shape (keys, types, short strings).
"""
import json
import os
import pathlib
import shutil
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

OUT = pathlib.Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else pathlib.Path("agy-out").resolve()
IS_WIN = os.name == "nt"
HOME = pathlib.Path(os.path.expanduser("~"))
REPLY = "stub-agy-turn-ok"
LOCK = threading.Lock()


def refuse_unless_runner():
    if os.environ.get("GITHUB_ACTIONS") != "true" or os.environ.get("RUNNER_ENVIRONMENT") != "github-hosted":
        sys.exit("refusing: this measurement runs only on a GitHub-hosted runner")


def log(name, obj):
    with LOCK, open(OUT / name, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")


def say(msg):
    print(msg, flush=True)
    with LOCK, open(OUT / "steps.log", "a", encoding="utf-8") as f:
        f.write(msg + "\n")


# ---- the shape of a body, not its text -------------------------------------------------
KEEP = {"role", "name", "model", "mimeType", "type", "finishReason", "mode"}


def skel(v, key=None):
    if isinstance(v, dict):
        return {k: skel(x, k) for k, x in list(v.items())[:40]}
    if isinstance(v, list):
        out = [skel(x, key) for x in v[:2]]
        if len(v) > 2:
            out.append(f"+{len(v) - 2} more")
        return out
    if isinstance(v, str):
        return v if (key in KEEP and len(v) <= 80) or len(v) <= 24 else f"<str {len(v)}>"
    return v


SECRET_HEADERS = {"x-goog-api-key", "authorization", "cookie"}
SHOWN_HEADERS = {"host", "content-type", "accept", "user-agent", "x-goog-api-client", "x-goog-user-project", "content-length"}


def reply_json(model="stub-model"):
    return {
        "candidates": [{"content": {"role": "model", "parts": [{"text": REPLY}]}, "finishReason": "STOP", "index": 0}],
        "usageMetadata": {"promptTokenCount": 10, "candidatesTokenCount": 5, "totalTokenCount": 15},
        "modelVersion": model,
    }


class Stub(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _handle(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        path, _, query = self.path.partition("?")
        try:
            shape = skel(json.loads(raw)) if raw else None
        except Exception:
            shape = f"<not json, {len(raw)} bytes>"
        headers = {}
        for k, v in self.headers.items():
            lk = k.lower()
            headers[k] = f"<present, {len(v)} chars>" if lk in SECRET_HEADERS else (v if lk in SHOWN_HEADERS else "...")
        q = "&".join(p if not p.lower().startswith("key=") else "key=<masked>" for p in query.split("&")) if query else ""
        status, ctype, body = 404, "application/json", None
        if self.command == "GET" and path.rstrip("/").endswith("/models"):
            status, body = 200, json.dumps({"models": [{"name": "models/stub-model", "supportedGenerationMethods": ["generateContent", "streamGenerateContent", "countTokens"]}]}).encode()
        elif ":streamGenerateContent" in path:
            if "alt=sse" in query:
                status, ctype = 200, "text/event-stream"
                body = ("data: " + json.dumps(reply_json()) + "\r\n\r\n").encode()
            else:
                status, body = 200, json.dumps([reply_json()]).encode()
        elif ":generateContent" in path:
            status, body = 200, json.dumps(reply_json()).encode()
        elif ":countTokens" in path:
            status, body = 200, json.dumps({"totalTokens": 5}).encode()
        else:
            body = json.dumps({"error": {"code": 404, "message": "stub: unknown path", "status": "NOT_FOUND"}}).encode()
        log("stub.jsonl", {"t": round(time.time(), 2), "method": self.command, "path": path, "query": q,
                           "headers": headers, "body_len": len(raw), "shape": shape, "status": status})
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    do_GET = do_POST = do_PUT = do_DELETE = _handle


class Proxy(BaseHTTPRequestHandler):
    """Records where a connection was headed and refuses it."""
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _refuse(self):
        log("proxy.jsonl", {"t": round(time.time(), 2), "method": self.command, "target": self.path.split("?")[0]})
        body = b"refused by the measurement proxy"
        self.send_response(403)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    do_CONNECT = do_GET = do_POST = do_PUT = do_HEAD = _refuse


def serve(handler):
    srv = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    srv.daemon_threads = True
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv, srv.server_address[1]


# ---- what a process connects to ---------------------------------------------------------
def sample_connections(stop):
    seen = set()
    while not stop.is_set():
        try:
            if IS_WIN:
                cmd = ["powershell", "-NoProfile", "-Command",
                       "Get-NetTCPConnection | Where-Object { $_.RemoteAddress -notin '127.0.0.1','::1','0.0.0.0','::' } | "
                       "ForEach-Object { '{0} {1}:{2} {3}' -f $_.State,$_.RemoteAddress,$_.RemotePort,(Get-Process -Id $_.OwningProcess -EA 0).ProcessName }"]
            else:
                cmd = ["lsof", "-nP", "-iTCP", "-iUDP"]
            out = subprocess.run(cmd, capture_output=True, text=True, timeout=20).stdout
            for line in out.splitlines():
                if IS_WIN:
                    entry = line.strip()
                else:
                    if "->" not in line or "127.0.0.1" in line or "[::1]" in line:
                        continue
                    p = line.split()
                    entry = f"{p[0]} {p[-2] if p[-1].startswith('(') else p[-1]}"
                if entry and entry not in seen:
                    seen.add(entry)
                    log("connections.jsonl", {"t": round(time.time(), 2), "entry": entry})
        except Exception as e:
            log("connections.jsonl", {"error": str(e)})
        stop.wait(1.5)


# ---- files under HOME -------------------------------------------------------------------
SKIP_DIRS = {".cargo", ".rustup", "hostedtoolcache", ".npm", ".cache", "actions-runner", "work", "agy-out"}
# macOS background noise (Spotlight, system preferences), found in a first run to drown the diff.
NOISE = ("Library/Metadata", "Library/Caches/com.apple", "Library/Preferences/com.apple", "Library/DuetExpertCenter",
         "Library/IdentityServices", "Library/Keychains", "Library/HomeKit", "Library/CoreFollowUp", "Library/Logs/DiagnosticReports",
         "appdata/local/microsoft", "appdata/local/temp", "appdata/roaming/microsoft", "appdata/local/packages",
         "appdata/local/application data", "ntuser", "appdata/local/pip", "appdata/local/npm-cache")


NOISE_L = tuple(n.lower() for n in NOISE)


def snapshot():
    snap = {}
    for root, dirs, files in os.walk(HOME):
        # A Windows profile holds junctions that point back up ("Application Data"), which
        # os.walk follows without end.
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS and not (IS_WIN and os.path.isjunction(os.path.join(root, d)))]
        for f in files:
            p = os.path.join(root, f)
            try:
                st = os.stat(p)
                snap[p] = (st.st_size, int(st.st_mtime))
            except OSError:
                pass
    return snap


def diff(before, after, label):
    new = sorted(p for p in after if p not in before)
    changed = sorted(p for p in after if p in before and before[p] != after[p])
    rel = lambda p: os.path.relpath(p, HOME).replace(os.sep, "/")
    new = [p for p in new if not rel(p).lower().startswith(NOISE_L)]
    changed = [p for p in changed if not rel(p).lower().startswith(NOISE_L)]
    lines = [f"== {label}: {len(new)} new, {len(changed)} changed under HOME =="]
    lines += ["+ " + rel(p) for p in new[:150]] + ["~ " + rel(p) for p in changed[:60]]
    if len(new) > 150:
        lines.append(f"... {len(new) - 150} more new")
    (OUT / f"files-{label}.txt").write_text("\n".join(lines) + "\n", encoding="utf-8")
    say("\n".join(lines[:60]))
    return new


# ---- running things ---------------------------------------------------------------------
KEEP_ENV = ["PATH", "HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR", "SystemRoot",
            "SystemDrive", "windir", "ComSpec", "PATHEXT", "USERNAME", "LANG", "TERM", "SHELL", "ProgramData",
            "ProgramFiles", "ProgramFiles(x86)", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE"]


def clean_env(extra=None):
    # Case-insensitive: Python shows Windows variable names upper-cased (SYSTEMROOT), and an agy
    # started without SystemRoot cannot resolve `localhost` ("getaddrinfow", first run).
    keep = {k.lower() for k in KEEP_ENV}
    env = {k: v for k, v in os.environ.items() if k.lower() in keep}
    env.update(extra or {})
    return env


def run(cmd, label, env, cwd, timeout=120, shell=False):
    say(f"$ [{label}] {cmd if isinstance(cmd, str) else ' '.join(cmd)}")
    t0 = time.time()
    p = subprocess.Popen(cmd, env=env, cwd=cwd, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                         stderr=subprocess.STDOUT, text=True, errors="replace", shell=shell)
    try:
        out, _ = p.communicate(timeout=timeout)
        code = p.returncode
    except subprocess.TimeoutExpired:
        if IS_WIN:
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], capture_output=True)
        else:
            p.kill()
        out, _ = p.communicate()
        code = "timeout"
    out = out or ""
    (OUT / f"run-{label}.txt").write_text(out, encoding="utf-8")
    say(f"   exit={code} in {time.time() - t0:.1f}s, {len(out)} chars of output")
    say("   | " + "\n   | ".join(out.strip().splitlines()[-25:]))
    return code, out


def find_agy():
    exe = "agy.exe" if IS_WIN else "agy"
    found = shutil.which("agy")
    if found:
        return found
    for d in [HOME / ".local" / "bin", HOME / ".agy" / "bin", HOME / "AppData" / "Local" / "agy",
              HOME / "AppData" / "Local" / "Programs" / "agy", HOME / "AppData" / "Local" / "Microsoft" / "WindowsApps"]:
        if (d / exe).is_file():
            return str(d / exe)
    for p in HOME.rglob(exe):
        return str(p)
    return None


def main():
    refuse_unless_runner()
    OUT.mkdir(parents=True, exist_ok=True)
    say(f"platform={sys.platform} home={HOME.name} python={sys.version.split()[0]}")
    stub, stub_port = serve(Stub)
    proxy, proxy_port = serve(Proxy)
    say(f"stub on 127.0.0.1:{stub_port}, refusing proxy on 127.0.0.1:{proxy_port}")

    before_install = snapshot()
    if IS_WIN:
        install = ("$ProgressPreference='SilentlyContinue'; irm https://antigravity.google/cli/install.ps1 -OutFile install.ps1; "
                   "powershell -ExecutionPolicy Bypass -File .\\install.ps1 --skip-path")
        cmd = ["powershell", "-NoProfile", "-Command", install]
        wd = str(HOME)
    else:
        cmd = ["bash", "-c", "curl -fsSL https://antigravity.google/cli/install.sh | bash"]
        wd = str(HOME)
    code, _ = run(cmd, "install", os.environ.copy(), wd, timeout=300)
    after_install = snapshot()
    new = diff(before_install, after_install, "install")
    agy = find_agy()
    if not agy:
        for p in new:
            if os.path.basename(p).lower() in ("agy", "agy.exe"):
                agy = p
    say(f"agy found at: {agy}")
    (OUT / "agy-path.txt").write_text(f"{agy}\n", encoding="utf-8")
    if not agy:
        say("RESULT: agy did not install")
        return 1
    base = clean_env({"PATH": os.path.dirname(agy) + os.pathsep + os.environ.get("PATH", "")})
    work = pathlib.Path(os.environ.get("RUNNER_TEMP", str(HOME))) / "agy-work"
    work.mkdir(exist_ok=True)

    run([agy, "--version"], "version", base, str(work), 60)
    run([agy, "--help"], "help", base, str(work), 60)

    api_env = dict(base)
    api_env.update({
        "GEMINI_API_KEY": "dummy-key-for-the-stub",
        "GOOGLE_GEMINI_BASE_URL": f"http://127.0.0.1:{stub_port}",
        "HTTP_PROXY": f"http://127.0.0.1:{proxy_port}", "HTTPS_PROXY": f"http://127.0.0.1:{proxy_port}",
        "http_proxy": f"http://127.0.0.1:{proxy_port}", "https_proxy": f"http://127.0.0.1:{proxy_port}",
        "NO_PROXY": "127.0.0.1,localhost", "no_proxy": "127.0.0.1,localhost",
    })
    stop = threading.Event()
    threading.Thread(target=sample_connections, args=(stop,), daemon=True).start()
    before = snapshot()

    stub_before = lambda: sum(1 for _ in open(OUT / "stub.jsonl", encoding="utf-8")) if (OUT / "stub.jsonl").exists() else 0
    # A: no provider set (control).
    n = stub_before()
    run([agy, "-p", "say anything"], "A-no-provider", api_env, str(work), 90)
    say(f"   stub requests: {stub_before() - n}")
    # B: the provider on the command line, settings.json untouched.
    n = stub_before()
    code, out = run([agy, "--settings", '{"modelProvider":"gemini"}', "-p", "say anything"], "B-settings-flag", api_env, str(work), 120)
    got_b = stub_before() - n
    say(f"   stub requests: {got_b}")
    # C: the provider in settings.json (the documented way), only if B reached nothing.
    if got_b == 0:
        s = HOME / ".gemini" / "antigravity-cli" / "settings.json"
        s.parent.mkdir(parents=True, exist_ok=True)
        existing = json.loads(s.read_text(encoding="utf-8")) if s.exists() else {}
        existing["modelProvider"] = "gemini"
        s.write_text(json.dumps(existing, indent=2), encoding="utf-8")
        say(f"wrote modelProvider into the disposable settings.json ({'existing' if existing else 'new'})")
        n = stub_before()
        run([agy, "-p", "say anything"], "C-settings-file", api_env, str(work), 120)
        say(f"   stub requests: {stub_before() - n}")
    if os.environ.get("RUN_BANTO") == "1":
        # Stage 2: the same agy in a banto pane, the stub and proxy above still serving.
        log("stub.jsonl", {"marker": "stage 2: banto pane"})
        env = os.environ.copy()
        env.update({"BANTO_AGY_MEASURE_OUT": str(OUT), "BANTO_AGY_STUB_PORT": str(stub_port),
                    "BANTO_AGY_PROXY_PORT": str(proxy_port), "BANTO_AGY_BIN": agy})
        repo = pathlib.Path(__file__).resolve().parents[2]
        run(["cargo", "test", "-p", "banto", "--test", "e2e", "agy_in_a_pane", "--", "--ignored", "--nocapture"],
            "banto-pane", env, str(repo), timeout=2400)
    stop.set()
    time.sleep(0.5)
    diff(before, snapshot(), "run")
    say("DONE")
    return 0


if __name__ == "__main__":
    sys.exit(main())
