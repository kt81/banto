#!/usr/bin/env python3
"""MEASUREMENT ONLY, never merged (branch e2e/agy-advisers-mac): banto with an agy Director,
an agy Worker and an agy Goinkyo and Planner, every one of them talking to a stand-in
Gemini endpoint on the loopback that answers by instruction lines
(`crates/banto/tests/e2e/scenarios/agy_advisers.rs`).

Where it runs: a GitHub-hosted runner, where it installs agy by the publisher's script into
the runner's disposable home, or a Mac through `tools/macrun`, whose stand-in home it runs in
with the agy already installed there (`--agy <path>`; nothing is installed). Anywhere else
it refuses. Nothing leaves the machine: agy is pointed at the stub with a dummy key, and every
other connection goes to a proxy that refuses it.

The stub. Each request is put to one member by the briefing banto injects into it
("You are the Goinkyo of banto brigade" and so on; `x` for a conversation with none: the
bootstrap one, a sub-agent). A line `STUB-CALL <role>-<id>` anywhere in what is not the
model's own (typed lines, injected steps, tool answers, the request file read back) is an
instruction to the member of that role; each id is carried out once, in the order the lines
appear, one call per model step. The call is the entry `<role>-<id>` of `calls.json`, which
the scenario writes: `{"call": {"name", "args"}}` sent as written, or `{"tools", "values"}`
filled in against the parameters agy declared. With no instruction left, two rules stand in
for a model's own judgement: a Goinkyo's or Planner's first line makes it read the request
file its briefing names, and banto's "Call the check_messages tool now" makes any member call
it. After a tool answer with nothing left to do the reply is `STUB-DONE <id>`; otherwise
`stub-agy-turn-ok`.
"""
import faulthandler
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

IS_WIN = os.name == "nt"
HOME = pathlib.Path(os.path.expanduser("~"))
# Re-entrant: answer() runs under it and writes its records through log(), which takes it
# again. A plain Lock stopped the stub on its first model request, and the script after it.
LOCK = threading.RLock()
REPLY = "stub-agy-turn-ok"
SIGNATURE = "c3R1Yi10aG91Z2h0LXNpZ25hdHVyZQ=="
STATE = {"decls": {}, "seen_decls": set(), "issued": [], "auto": 0, "responded": set()}
OUT = None

ROLE_MARKS = [
    ("g", "You are the Goinkyo of banto brigade"),
    ("p", "You are the Planner of banto brigade"),
    ("d", "You are the Director of banto brigade"),
    ("w", "a Worker in banto brigade"),
]
FIRST_PROMPTS = {
    "g": "Read the request file named in your banto briefing, then answer it.",
    "p": "Read the request file named in your banto briefing, then start planning.",
}
NUDGE = "Call the check_messages tool now"
INSTRUCTION = re.compile(r"STUB-CALL\s+([dgpwx]-[A-Za-z0-9_-]+)")
GOINKYO_REQUEST = re.compile(r"filed its request at (.+?) \S read that first")
PLANNER_REQUEST = re.compile(r"request is in the file (.+?\.txt)\. Read it")
# `STUB-SLEEP <role>-<id>-<seconds>` in a request of that role's member: each of its model
# requests waits, unanswered, until <seconds> after the first one that carried the line, so
# that the member's turn stays open (agy shows "Generating…") for that long. A retry agy might
# send meanwhile waits for the same deadline. The wait is outside LOCK: other members go on.
SLEEP = re.compile(r"STUB-SLEEP\s+([dgpwx])-([A-Za-z0-9]+)-(\d+)")


def refuse_unless_allowed():
    runner = os.environ.get("GITHUB_ACTIONS") == "true" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
    macrun = sys.platform == "darwin" and str(HOME).replace("\\", "/").endswith("banto-remote-run/home")
    if not (runner or macrun):
        sys.exit("refusing: this measurement runs only on a GitHub-hosted runner or in macrun's stand-in home")
    return "runner" if runner else "macrun"


def log(name, obj):
    with LOCK, open(OUT / name, "a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")


def say(msg):
    print(msg, flush=True)
    with LOCK, open(OUT / "steps.log", "a", encoding="utf-8") as f:
        f.write(msg + "\n")


# ---- declarations and filling a call -------------------------------------------------------
def kind(schema):
    t = schema.get("type") if isinstance(schema, dict) else None
    if isinstance(t, list):
        t = next((x for x in t if x != "null"), t[0] if t else None)
    return (t or "").lower()


def schema_of(decl):
    return decl.get("parametersJsonSchema") or decl.get("parameters") or {}


def record_decls(model, tools):
    decls = [d for group in tools or [] for d in (group or {}).get("functionDeclarations") or []]
    if not decls:
        return 0
    for d in decls:
        STATE["decls"][d.get("name")] = schema_of(d)
    names = tuple(sorted(d.get("name", "?") for d in decls))
    if names not in STATE["seen_decls"]:
        STATE["seen_decls"].add(names)
        log("decls.jsonl", {"t": round(time.time(), 2), "model": model, "names": list(names)})
    return len(decls)


def guess(lp, values):
    rules = [
        (lambda: "commandline" in lp or lp in ("command", "cmd"), "command"),
        (lambda: lp in ("cwd", "dir", "workdir") or "directory" in lp, "cwd"),
        (lambda: "summary" in lp or "explanation" in lp or "description" in lp, "summary"),
        (lambda: lp == "target" or lp.startswith("old") or lp.startswith("search"), "old"),
        (lambda: lp.startswith("new") or "replacement" in lp, "new"),
        (lambda: "content" in lp or lp in ("code", "text"), "content"),
        (lambda: lp in ("prompt", "task", "message"), "prompt"),
        (lambda: lp in ("typename", "type_name", "subagent", "agent"), "type"),
        (lambda: lp in ("role",), "role"),
        (lambda: "path" in lp or lp.endswith("file") or lp in ("file", "filename"), "path"),
        (lambda: "overwrite" in lp, "overwrite"),
    ]
    for test, key in rules:
        if test() and key in values:
            return values[key]
    return None


def default_for(lp, t):
    if t == "boolean":
        return False
    if t in ("integer", "number"):
        return 10000 if "wait" in lp else (60 if "timeout" in lp else 0)
    if t == "object":
        return {}
    if t == "array":
        return []
    return "probe"


def fits(v, t):
    if t == "boolean":
        return isinstance(v, bool)
    if t in ("integer", "number"):
        return isinstance(v, (int, float)) and not isinstance(v, bool)
    if t == "array":
        return isinstance(v, list)
    return True


def fill(schema, values, depth=0):
    required = set(schema.get("required") or [])
    args = {}
    for name, sub in (schema.get("properties") or {}).items():
        sub = sub if isinstance(sub, dict) else {}
        t = kind(sub)
        v = guess(name.lower(), values)
        if v is not None and not fits(v, t):
            v = None
        if v is not None and sub.get("enum") and v not in sub["enum"]:
            v = None
        items = sub.get("items")
        if v is None and t == "array" and isinstance(items, dict) and items.get("properties") and depth < 2 and name in required:
            v = [fill(items, values, depth + 1)]
        if v is None and name in required:
            v = sub["enum"][0] if sub.get("enum") else default_for(name.lower(), t)
        if v is None:
            continue
        if t == "string" and not isinstance(v, str):
            v = json.dumps(v)
        args[name] = v
    return args


def calls():
    try:
        return json.loads((OUT / "calls.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return {}


def build(cid):
    spec = calls().get(cid)
    if spec is None:
        return None, None, f"no entry {cid} in calls.json"
    if "call" in spec:
        return spec["call"]["name"], spec["call"]["args"], "as written"
    declared = [n for n in spec["tools"] if n in STATE["decls"]]
    name = declared[0] if declared else spec["tools"][0]
    return name, fill(STATE["decls"].get(name) or {}, spec["values"]), "filled" if declared else "not declared"


# ---- reading a request ---------------------------------------------------------------------
def part_text(p):
    if not isinstance(p, dict):
        return ""
    if isinstance(p.get("text"), str):
        return p["text"]
    if "functionResponse" in p:
        return json.dumps(p["functionResponse"].get("response"), ensure_ascii=False)
    return ""


def entry_text(e):
    return "\n".join(part_text(p) for p in e.get("parts") or [])


def is_step(role, p):
    """A part the model wrote: a call, or text that says something. A tool's answer is never
    one, whatever its entry's role, and neither is an empty or thought-only part."""
    if role != "model" or not isinstance(p, dict) or "functionResponse" in p:
        return False
    return "functionCall" in p or (bool((p.get("text") or "").strip()) and not p.get("thought"))


def split(contents):
    """The parts in order as (role, part), and the index after the model's last step. Read
    entry by entry, the Goinkyo under the gemini-4 model showed no tool answer after its
    first read_file, while the same chain under gemini-3.1-pro did; each request's `shape`
    in stub.jsonl records the layout agy sent."""
    parts = [(e.get("role"), p) for e in contents if isinstance(e, dict) for p in e.get("parts") or []]
    last = max((i for i, (role, p) in enumerate(parts) if is_step(role, p)), default=-1)
    return parts, last + 1


def shape(contents):
    """Roles and part keys of the last entries, with no text: what agy sent, by layout."""
    out = []
    for e in contents[-5:]:
        if not isinstance(e, dict):
            continue
        keys = []
        for p in e.get("parts") or []:
            if isinstance(p, dict):
                k = sorted(p.keys())
                if isinstance(p.get("text"), str):
                    k.append(f"len={len(p['text'])}")
                keys.append(",".join(k))
        out.append([e.get("role"), keys])
    return out


def role_of(raw):
    for role, mark in ROLE_MARKS:
        if mark in raw:
            return role
    return "x"


def candidate(parts, model):
    return {"candidates": [{"content": {"role": "model", "parts": parts}, "finishReason": "STOP", "index": 0}],
            "usageMetadata": {"promptTokenCount": 10, "candidatesTokenCount": 5, "totalTokenCount": 15},
            "modelVersion": model or "stub-model"}


def declared(tools):
    """Each declared tool's name, to its declaration."""
    return {d.get("name"): d for group in tools or [] for d in (group or {}).get("functionDeclarations") or []}


def mcp_form(name, args, names):
    """agy 1.6.1 offers an MCP server's tools either behind one `call_mcp_tool` or each as
    `mcp_<server>_<tool>`, and which one a member is given varied by run and by OS. A call
    written in the one form is sent in the form this request declared. The second form adds
    required arguments of agy's own (`toolSummary`), which agy refuses a call without; one
    left out gets the stub's default for its type."""
    if name != "call_mcp_tool" or name in names or not isinstance(args, dict):
        return name, args
    own = f"mcp_{args.get('ServerName')}_{args.get('ToolName')}"
    if own not in names:
        return name, args
    schema = schema_of(names[own] or {})
    sent = dict(args.get("Arguments") or {})
    for key in schema.get("required") or []:
        sub = (schema.get("properties") or {}).get(key)
        sent.setdefault(key, default_for(key.lower(), kind(sub)))
    return own, sent


def issue(cid, name, args, how, role, model, names=()):
    name, args = mcp_form(name, args, names)
    STATE["issued"].append(cid)
    log("tools.jsonl", {"t": round(time.time(), 2), "event": "called", "call": cid, "role": role,
                        "name": name, "args": args, "how": how, "model": model})
    return [{"functionCall": {"name": name, "args": args, "id": f"stub-{cid}"}, "thoughtSignature": SIGNATURE}]


def log_responses(contents, role):
    for e in contents:
        for p in e.get("parts") or []:
            fr = p.get("functionResponse") if isinstance(p, dict) else None
            if not fr:
                continue
            fid = fr.get("id") or f"{fr.get('name')}@{len(STATE['responded'])}"
            if fid in STATE["responded"]:
                continue
            STATE["responded"].add(fid)
            response = json.dumps(fr.get("response"), ensure_ascii=False)
            cid = fid[5:] if isinstance(fid, str) and fid.startswith("stub-") else fid
            log("tools.jsonl", {"t": round(time.time(), 2), "event": "responded", "call": cid, "role": role,
                                "name": fr.get("name"), "response": response[:20000], "response_len": len(response)})


SPILL = re.compile(r"((?:[A-Za-z]:[\\/]|/)[^\s\"'<>|]*?\.system_generated[^\s\"'<>|]*?output\.txt)")


def strings_in(value):
    if isinstance(value, str):
        yield value
    elif isinstance(value, dict):
        for v in value.values():
            yield from strings_in(v)
    elif isinstance(value, list):
        for v in value:
            yield from strings_in(v)


def answer(raw, body, model):
    contents = body.get("contents") or []
    n = record_decls(model, body.get("tools"))
    if not n or "flash-lite" in (model or ""):
        return [{"text": REPLY}], {"kind": "side"}
    role = role_of(raw)
    names = declared(body.get("tools"))
    log_responses(contents, role)
    # agy keeps a long tool result out of the model's context: the response is a short
    # notice naming a file under `.system_generated/steps/<n>/output.txt` (measured on
    # Windows at 16 KB; 388 to 476 bytes came inline). What a model would do next is read
    # that file, before anything else it was asked.
    parts, after = split(contents)
    tail_parts = parts[after:]
    for _, part in tail_parts:
        fr = part.get("functionResponse") if isinstance(part, dict) else None
        if fr:
            for s in strings_in(fr.get("response")):
                for path in SPILL.findall(s):
                    if path in STATE.setdefault("spills", []):
                        continue
                    STATE["spills"].append(path)
                    STATE["auto"] += 1
                    cid = f"{role}-spill-read-{STATE['auto']}"
                    args = fill(STATE["decls"].get("read_file") or {}, {"path": path})
                    log("spills.jsonl", {"t": round(time.time(), 2), "role": role, "after": fr.get("id"),
                                         "notice": s[:2000], "path": path})
                    return issue(cid, "read_file", args, "spill", role, model), {"kind": "call", "role": role, "call": cid, "name": "read_file"}
    theirs = [part_text(p) for r, p in parts if not is_step(r, p) and (r != "model" or "functionResponse" in p)]
    wanted = [m for s in theirs for m in INSTRUCTION.findall(s) if m.startswith(role + "-")]
    # A sub-agent may carry its parent's briefing, and so its role; what it was asked is the
    # plain text after the last model step, never a tool answer.
    plain = "\n".join(p["text"] for r, p in tail_parts
                      if r != "model" and isinstance(p, dict) and isinstance(p.get("text"), str))
    wanted += [m for m in INSTRUCTION.findall(plain) if m.startswith("x-") and m not in wanted]
    for cid in wanted:
        if cid not in STATE["issued"]:
            name, args, how = build(cid)
            if name is None:
                STATE["issued"].append(cid)
                return [{"text": f"STUB-UNKNOWN {cid}: {how}"}], {"kind": "unknown", "role": role, "call": cid}
            return issue(cid, name, args, how, role, model, names), {"kind": "call", "role": role, "call": cid, "name": name}
    tail_text = "\n".join(part_text(p) for r, p in tail_parts if r != "model" or "functionResponse" in p)
    responded = [p["functionResponse"] for _, p in tail_parts if isinstance(p, dict) and "functionResponse" in p]
    if not responded:
        first = FIRST_PROMPTS.get(role)
        if first and first in tail_text:
            pattern = GOINKYO_REQUEST if role == "g" else PLANNER_REQUEST
            found = pattern.search(raw_text_of(body))
            if found:
                STATE["auto"] += 1
                cid = f"{role}-auto-read-{STATE['auto']}"
                path = found.group(1).strip()
                name, args = "read_file", fill(STATE["decls"].get("read_file") or {}, {"path": path})
                return issue(cid, name, args, "first line", role, model), {"kind": "call", "role": role, "call": cid, "name": name}
        if NUDGE in tail_text:
            STATE["auto"] += 1
            cid = f"{role}-auto-check-{STATE['auto']}"
            args = {"ServerName": "banto", "ToolName": "check_messages", "Arguments": {}}
            return issue(cid, "call_mcp_tool", args, "nudge", role, model, names), {"kind": "call", "role": role, "call": cid, "name": "call_mcp_tool"}
        return [{"text": REPLY}], {"kind": "text", "role": role, "tail": tail_text[-300:]}
    last = responded[-1].get("id") or responded[-1].get("name")
    last = last[5:] if isinstance(last, str) and last.startswith("stub-") else last
    return [{"text": f"STUB-DONE {last}"}], {"kind": "done", "role": role, "call": last}


def raw_text_of(body):
    """Every text of the request, the system instruction's too, unescaped."""
    entries = [body.get("systemInstruction")] + list(body.get("contents") or [])
    return "\n".join(entry_text(e) for e in entries if isinstance(e, dict))


def hold_back(body, model, entry):
    """Waits out a `STUB-SLEEP` line meant for this request's member (see SLEEP)."""
    if not body.get("tools") or "flash-lite" in (model or ""):
        return
    raw = json.dumps(body, ensure_ascii=False)
    role = role_of(raw)
    deadline = 0
    with LOCK:
        for r, ident, secs in SLEEP.findall(raw):
            if r != role:
                continue
            key = f"{r}-{ident}"
            until = STATE.setdefault("sleep_until", {})
            if key not in until:
                until[key] = time.time() + int(secs)
                log("tools.jsonl", {"t": round(time.time(), 2), "event": "sleep", "call": key, "role": role,
                                    "until": round(until[key], 2)})
            deadline = max(deadline, until[key])
    wait = deadline - time.time()
    if wait > 0:
        entry["slept_from"] = round(time.time(), 2)
        time.sleep(wait)
        entry["slept_to"] = round(time.time(), 2)


class Stub(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *a):
        pass

    def _handle(self):
        n = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(n) if n else b""
        path, _, query = self.path.partition("?")
        m = re.search(r"/models/([^/:]+)", path)
        model = m.group(1) if m else None
        try:
            body = json.loads(raw) if raw else {}
        except ValueError:
            body = {}
        entry = {"t": round(time.time(), 2), "method": self.command, "path": path, "model": model, "body_len": len(raw)}
        status, ctype, payload = 404, "application/json", None
        try:
            if self.command == "GET" and path.rstrip("/").endswith("/models"):
                status = 200
                payload = json.dumps({"models": [{"name": "models/stub-model", "supportedGenerationMethods":
                                                  ["generateContent", "streamGenerateContent", "countTokens"]}]}).encode()
            elif ":streamGenerateContent" in path or ":generateContent" in path:
                text = raw.decode("utf-8", "replace")
                hold_back(body if isinstance(body, dict) else {}, model, entry)
                # json.loads keeps the briefing's own characters; the raw body may escape them.
                with LOCK:
                    parts, what = answer(json.dumps(body, ensure_ascii=False) if body else text, body if isinstance(body, dict) else {}, model)
                entry.update(what)
                entry["shape"] = shape(body.get("contents") or []) if isinstance(body, dict) else []
                entry["contents"] = len(body.get("contents") or []) if isinstance(body, dict) else 0
                reply = candidate(parts, model)
                status = 200
                if ":streamGenerateContent" in path and "alt=sse" in query:
                    ctype = "text/event-stream"
                    payload = ("data: " + json.dumps(reply) + "\r\n\r\n").encode()
                elif ":streamGenerateContent" in path:
                    payload = json.dumps([reply]).encode()
                else:
                    payload = json.dumps(reply).encode()
            elif ":countTokens" in path:
                status, payload = 200, json.dumps({"totalTokens": 5}).encode()
        except Exception as e:  # a broken stub must still say why
            entry["stub_error"] = repr(e)
            status = 500
        if payload is None:
            payload = json.dumps({"error": {"code": status, "message": "stub", "status": "NOT_FOUND"}}).encode()
        entry["status"] = status
        log("stub.jsonl", entry)
        self.send_response(status)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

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


def run(cmd, label, env, cwd, timeout=120, tail=30):
    say(f"$ [{label}] {' '.join(cmd[:2])} ...")
    t0 = time.time()
    # The output goes to a file and only the process is waited for: through a pipe, a
    # grandchild left running (an agy, its updater) holds the write end, and reading to
    # the end of it never returns.
    log_path = OUT / f"run-{label}.txt"
    with open(log_path, "wb") as sink:
        p = subprocess.Popen(cmd, env=env, cwd=cwd, stdin=subprocess.DEVNULL, stdout=sink,
                             stderr=subprocess.STDOUT)
        try:
            code = p.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            if IS_WIN:
                subprocess.run(["taskkill", "/T", "/F", "/PID", str(p.pid)], capture_output=True)
            else:
                p.kill()
            p.wait()
            code = "timeout"
    out = log_path.read_bytes().decode("utf-8", errors="replace")
    say(f"   exit={code} in {time.time() - t0:.1f}s")
    if tail:
        say("   | " + "\n   | ".join(out.strip().splitlines()[-tail:]))
    return code, out


def keep_logs(budget=60):
    """agy's own logs, walked without following links (a `**` glob follows them before
    Python 3.13, and a link back up the tree never ends) and for at most `budget` seconds."""
    dest = OUT / "agy-logs"
    dest.mkdir(exist_ok=True)
    root = HOME / ".gemini" / "antigravity-cli"
    deadline = time.time() + budget
    kept = 0
    for d, _, files in os.walk(root, followlinks=False):
        if time.time() > deadline:
            say(f"keeping agy's logs stopped after {budget}s")
            break
        for name in files:
            if name.endswith(".log") and kept < 200:
                try:
                    shutil.copy2(os.path.join(d, name), dest / f"{kept:03d}-{name}")
                    kept += 1
                except OSError as e:
                    say(f"could not keep {name}: {e!r}")
    say(f"agy logs kept: {kept}")


def find_agy():
    exe = "agy.exe" if IS_WIN else "agy"
    found = shutil.which("agy")
    if found:
        return found
    for d in [HOME / ".local" / "bin", HOME / "AppData" / "Local" / "agy" / "bin", HOME / "AppData" / "Local" / "agy"]:
        if (d / exe).is_file():
            return str(d / exe)
    for p in HOME.rglob(exe):
        return str(p)
    return None


def main():
    global OUT
    where = refuse_unless_allowed()
    args = sys.argv[1:]
    agy = None
    if "--agy" in args:
        at = args.index("--agy")
        agy = args[at + 1]
        del args[at:at + 2]
    tests = [a for a in args[1:]] or ["agy_goinkyo_against_the_stub"]
    OUT = pathlib.Path(args[0]).resolve()
    OUT.mkdir(parents=True, exist_ok=True)
    say(f"where={where} platform={sys.platform} python={sys.version.split()[0]} tests={tests}")
    _, stub_port = serve(Stub)
    _, proxy_port = serve(Proxy)
    say(f"stub on 127.0.0.1:{stub_port}, refusing proxy on 127.0.0.1:{proxy_port}")
    repo = pathlib.Path(__file__).resolve().parents[2]

    if agy is None:
        if where != "runner":
            say("RESULT: outside a runner the agy to run is named with --agy; nothing is installed")
            return 2
        if IS_WIN:
            install = ("$ProgressPreference='SilentlyContinue'; irm https://antigravity.google/cli/install.ps1 -OutFile install.ps1; "
                       "powershell -ExecutionPolicy Bypass -File .\\install.ps1 --skip-path")
            cmd = ["powershell", "-NoProfile", "-Command", install]
        else:
            cmd = ["bash", "-c", "curl -fsSL https://antigravity.google/cli/install.sh | bash"]
        run(cmd, "install", os.environ.copy(), str(HOME), timeout=300)
        agy = find_agy()
    say(f"agy found: {bool(agy)}")
    if not agy:
        say("RESULT: no agy")
        return 1
    # The proxy is in front of agy's own --version too: an updater it might start is refused.
    quiet = os.environ.copy()
    quiet.update({"HTTP_PROXY": f"http://127.0.0.1:{proxy_port}", "HTTPS_PROXY": f"http://127.0.0.1:{proxy_port}",
                  "http_proxy": f"http://127.0.0.1:{proxy_port}", "https_proxy": f"http://127.0.0.1:{proxy_port}"})
    run([agy, "--version"], "version", quiet, str(HOME), 60)

    env = os.environ.copy()
    env.update({
        "BANTO_AGY_OUT": str(OUT),
        "BANTO_AGY_BIN": agy,
        "BANTO_AGY_STUB_PORT": str(stub_port),
        "BANTO_AGY_PROXY_PORT": str(proxy_port),
        "BANTO_TOOLS_PYTHON": sys.executable,
        "BANTO_TOOLS_OUTSIDE": str(pathlib.Path(os.environ.get("RUNNER_TEMP", str(HOME))) / "agy advisers outside"),
        "BANTO_AGY_WHERE": where,
    })
    status = 0
    # If the script itself hangs, every thread's stack goes to stderr and the script ends,
    # so the upload step still runs and the job does not wait out its own timeout.
    # The long hold waits an hour and more on its own.
    budget = {test: 7800 if "long" in test else 4200 for test in tests}
    faulthandler.dump_traceback_later(sum(budget.values()) + 300, exit=True)
    for test in tests:
        code, _ = run(["cargo", "test", "-p", "banto", "--test", "e2e", test, "--", "--ignored", "--nocapture",
                       "--test-threads=1"], test, env, str(repo), timeout=budget[test], tail=60)
        if code != 0:
            status = 1
    faulthandler.cancel_dump_traceback_later()
    faulthandler.dump_traceback_later(180, exit=True)
    say("keeping agy's logs ...")
    try:
        keep_logs()
    except Exception as e:
        say(f"keeping agy's logs failed: {e!r}")
    refused = (OUT / "proxy.jsonl").read_text(encoding="utf-8").splitlines() if (OUT / "proxy.jsonl").exists() else []
    say(f"proxy refusals: {len(refused)}; targets: {sorted(set(json.loads(r)['target'] for r in refused))[:20]}")
    say(f"DONE status={status}")
    return status


if __name__ == "__main__":
    sys.exit(main())
