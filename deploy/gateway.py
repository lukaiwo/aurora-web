#!/usr/bin/env python3
"""Aurora web gateway: reverse proxy + direct-download manager.

The Rust server keeps owning the UI, IPC, SSE and the /stream proxy. This gateway sits in
front of it on the public port and adds `/api/direct/*`:

  GET  /api/direct/list    -> { tasks, baseDir, aria2Ready, aria2Error }
  POST /api/direct/add     -> { task }          body {"link": "..."}
  POST /api/direct/pause   -> { ok: true }      body {"id": "..."}
  POST /api/direct/resume  -> { ok: true }      body {"id": "..."}
  POST /api/direct/remove  -> { ok: true }      body {"id": "..."}

It manages a local aria2c JSON-RPC process for http(s)/ftp/magnet links (including 迅雷
thunder:// links decoded to their real URL) and stores completed downloads under
DIRECT_DOWNLOAD_DIR (default /data/direct). ed2k is reported as unsupported because aria2
cannot download it. Everything else is proxied byte-for-byte to TORRENTPLAYER_UPSTREAM_PORT.
"""

from __future__ import annotations

import base64
import http.client
import json
import os
import re
import secrets
import shutil
import subprocess
import threading
import time
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, unquote, urlparse

UPSTREAM_HOST = os.environ.get("TORRENTPLAYER_UPSTREAM_HOST", "127.0.0.1")
UPSTREAM_PORT = int(os.environ.get("TORRENTPLAYER_UPSTREAM_PORT", "8788"))
GATEWAY_ADDR = os.environ.get("TORRENTPLAYER_GATEWAY_ADDR", "0.0.0.0:8787")
BASE_DIR = os.path.abspath(os.environ.get("DIRECT_DOWNLOAD_DIR", "/data/direct"))
ARIA2_BIN = os.environ.get("ARIA2C_PATH", "aria2c")
ARIA2_PORT = int(os.environ.get("ARIA2_RPC_PORT", "6800"))
STATE_FILE = os.path.join(BASE_DIR, "tasks.json")
MAX_BODY = 1024 * 1024

HOP_BY_HOP = {
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
}

TASKS_LOCK = threading.RLock()
TASKS: list[dict] = []
LAST_SAVED_KEY: str | None = None


def log(message: str) -> None:
    print(f"[gateway] {message}", flush=True)


class LinkError(ValueError):
    """A user-facing link validation error."""


class Aria2Error(RuntimeError):
    """aria2 JSON-RPC returned an error."""


class Aria2Unavailable(RuntimeError):
    """aria2c is missing or could not be started."""


def friendly_aria2_error(code: object, message: str) -> str:
    """Turns aria2's errorCode/message into a short user-facing message."""
    try:
        number = int(code)  # type: ignore[arg-type]
    except (TypeError, ValueError):
        number = 0
    hints = {
        2: "连接超时",
        3: "资源不存在（可能 404，或链接已失效）",
        6: "网络错误，无法连接下载地址",
        8: "服务器不支持断点续传",
        9: "磁盘空间不足",
        12: "下载被中断",
        13: "文件已存在",
    }
    hint = hints.get(number)
    clean = (message or "").strip()
    if hint and clean:
        return f"{hint}（{clean}）"
    return hint or clean or f"下载失败（错误代码 {number or '未知'}）"


def clean_title(text: str, fallback: str) -> str:
    value = re.sub(r"\s+", " ", (text or "")).strip()
    if len(value) > 120:
        value = value[:117] + "…"
    return value or fallback


def url_title(url: str) -> str:
    parsed = urlparse(url)
    name = unquote(os.path.basename(parsed.path.rstrip("/")))
    if name and name not in (".", ".."):
        return clean_title(name, parsed.netloc or "download")
    label = parsed.netloc + parsed.path
    return clean_title(label.strip("/") or url, "download")


def magnet_title(link: str) -> str:
    query = parse_qs(urlparse(link).query)
    names = query.get("dn")
    if names and names[0].strip():
        return clean_title(names[0], "磁力下载")
    match = re.search(r"urn:btih:([0-9a-zA-Z]+)", link)
    if match:
        return f"磁力 {match.group(1)[:16]}…"
    return "磁力下载"


def decode_thunder(link: str) -> str:
    """Decodes thunder://AA<base64(url)>ZZ into the underlying URL/magnet/ed2k link."""
    body = link.split("://", 1)[1].strip()
    body = re.sub(r"\s+", "", body)
    if not body:
        raise LinkError("迅雷链接为空。")
    padded = body + "=" * ((4 - len(body) % 4) % 4)
    try:
        raw = base64.b64decode(padded, altchars=b"-_", validate=False)
    except Exception as error:  # noqa: BLE001 - surface a friendly message
        raise LinkError(f"迅雷链接解码失败：{error}") from error
    text = raw.decode("utf-8", errors="replace").strip()
    if len(text) >= 4 and text.startswith("AA") and text.endswith("ZZ"):
        text = text[2:-2].strip()
    if not text:
        raise LinkError("迅雷链接解码结果为空。")
    return text


def parse_link(raw: str) -> dict:
    """Classifies a pasted link into a downloadable task description."""
    source = (raw or "").strip()
    if not source:
        raise LinkError("链接为空。")
    if len(source) > 8192:
        raise LinkError("链接过长。")
    lowered = source.lower()
    kind = None
    resolved = source
    if lowered.startswith("thunder://"):
        kind = "thunder"
        resolved = decode_thunder(source)
        lowered = resolved.lower()
    if lowered.startswith("ed2k://"):
        raise LinkError("暂不支持 ed2k 电驴链接（aria2 不支持该协议）。请改用 magnet 或 http(s) 直链。")
    if lowered.startswith("magnet:?"):
        protocol = "magnet"
        title = magnet_title(resolved)
    elif lowered.startswith("http://") or lowered.startswith("https://"):
        protocol = "http"
        title = url_title(resolved)
    elif lowered.startswith("ftp://"):
        protocol = "ftp"
        title = url_title(resolved)
    else:
        if kind == "thunder":
            raise LinkError(
                f"迅雷链接解码后不是可下载地址（{resolved[:80]}），仅支持包含 magnet / http(s) / ftp 的迅雷链接。"
            )
        raise LinkError(
            "无法识别链接。支持 thunder:// 迅雷链接、magnet 磁力、http(s)/ftp 直链；ed2k 暂不支持。"
        )
    return {
        "source": source,
        "kind": kind or protocol,
        "protocol": protocol,
        "resolved": resolved,
        "title": title,
    }


def dedupe_key(protocol: str, resolved: str) -> str:
    if protocol == "magnet":
        match = re.search(r"urn:btih:([0-9a-zA-Z]+)", resolved, flags=re.IGNORECASE)
        if match:
            return "btih:" + match.group(1).lower()
    return resolved


def save_tasks() -> None:
    """Writes the task list atomically; called with TASKS_LOCK held."""
    global LAST_SAVED_KEY
    try:
        os.makedirs(BASE_DIR, exist_ok=True)
        tmp = STATE_FILE + ".tmp"
        with open(tmp, "w", encoding="utf-8") as handle:
            json.dump(TASKS, handle, ensure_ascii=False, indent=1)
        os.replace(tmp, STATE_FILE)
        state_key = json.dumps(
            [(t.get("id"), t.get("status"), t.get("gid"), t.get("error")) for t in TASKS],
            ensure_ascii=False,
        )
        LAST_SAVED_KEY = state_key
    except OSError as error:
        log(f"could not save tasks: {error}")


def load_tasks() -> None:
    global TASKS
    try:
        with open(STATE_FILE, "r", encoding="utf-8") as handle:
            data = json.load(handle)
        if isinstance(data, list):
            TASKS = [t for t in data if isinstance(t, dict) and t.get("id")]
    except FileNotFoundError:
        TASKS = []
    except (OSError, ValueError) as error:
        log(f"could not load tasks: {error}")
        TASKS = []


class Aria2:
    """Starts and talks to one local aria2c JSON-RPC server."""

    def __init__(self) -> None:
        self.proc: subprocess.Popen | None = None
        self.log_handle = None
        self.secret = secrets.token_hex(16)

    def call(self, method: str, *params: object, timeout: float = 8.0):
        rpc_method = method if method.startswith("aria2.") else f"aria2.{method}"
        payload = {
            "jsonrpc": "2.0",
            "id": "tp",
            "method": rpc_method,
            "params": [f"token:{self.secret}", *params],
        }
        body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        connection = http.client.HTTPConnection("127.0.0.1", ARIA2_PORT, timeout=timeout)
        try:
            connection.request(
                "POST",
                "/jsonrpc",
                body=body,
                headers={"Content-Type": "application/json"},
            )
            response = connection.getresponse()
            raw = response.read()
        except OSError as error:
            raise Aria2Unavailable(f"无法连接 aria2 RPC：{error}") from error
        finally:
            connection.close()
        try:
            data = json.loads(raw.decode("utf-8"))
        except ValueError as error:
            raise Aria2Error(f"aria2 RPC 返回无效响应：{error}") from error
        if "error" in data:
            error = data["error"]
            message = error.get("message", str(error)) if isinstance(error, dict) else str(error)
            raise Aria2Error(message)
        return data.get("result")

    def ensure_started(self) -> None:
        if self.proc is not None and self.proc.poll() is None:
            return
        binary = shutil.which(ARIA2_BIN)
        if not binary:
            raise Aria2Unavailable("未找到 aria2c，请确认镜像已安装 aria2。")
        os.makedirs(BASE_DIR, exist_ok=True)
        self.secret = secrets.token_hex(16)
        args = [
            binary,
            "--enable-rpc",
            "--rpc-listen-all=false",
            f"--rpc-listen-port={ARIA2_PORT}",
            f"--rpc-secret={self.secret}",
            f"--dir={BASE_DIR}",
            "--continue=true",
            "--max-concurrent-downloads=5",
            "--summary-interval=0",
            "--console-log-level=warn",
            "--log-level=warn",
            "--quiet=true",
            "--file-allocation=none",
            "--seed-time=0",
            "--bt-save-metadata=false",
            "--enable-dht=true",
            "--daemon=false",
            f"--stop-with-process={os.getpid()}",
            "--rpc-allow-origin-all=false",
        ]
        try:
            if self.log_handle is not None:
                self.log_handle.close()
            self.log_handle = open(os.path.join(BASE_DIR, ".aria2.log"), "ab", buffering=0)
            self.proc = subprocess.Popen(
                args,
                stdout=self.log_handle,
                stderr=self.log_handle,
                stdin=subprocess.DEVNULL,
                close_fds=True,
            )
        except OSError as error:
            raise Aria2Unavailable(f"aria2c 启动失败：{error}") from error
        deadline = time.monotonic() + 8.0
        last_error: Exception | None = None
        while time.monotonic() < deadline:
            if self.proc.poll() is not None:
                raise Aria2Unavailable(f"aria2c 启动后退出（退出码 {self.proc.returncode}）")
            try:
                self.call("getVersion", timeout=1.5)
                log(f"aria2c ready on 127.0.0.1:{ARIA2_PORT}")
                return
            except (Aria2Unavailable, Aria2Error) as error:
                last_error = error
                time.sleep(0.15)
        raise Aria2Unavailable(f"aria2c RPC 启动超时：{last_error}")

    def add_uri(self, uri: str, protocol: str, directory: str) -> str:
        options: dict[str, str] = {
            "dir": directory,
            "summary-interval": "0",
        }
        if protocol == "magnet":
            options.update(
                {
                    "seed-time": "0",
                    "bt-save-metadata": "false",
                    "follow-torrent": "true",
                    "enable-dht": "true",
                }
            )
        else:
            options.update(
                {
                    "continue": "true",
                    "auto-file-renaming": "false",
                    "allow-overwrite": "false",
                    "split": "8",
                    "max-connection-per-server": "8",
                    "min-split-size": "1M",
                    "file-allocation": "none",
                    "content-disposition-default-utf8": "true",
                }
            )
        gid = self.call("addUri", [uri], options, timeout=15.0)
        if not isinstance(gid, str):
            raise Aria2Error(f"aria2 未返回任务 ID：{gid!r}")
        return gid


ARIA2 = Aria2()


def apply_status(task: dict, state: dict) -> bool:
    """Copies live aria2 status into `task`; returns whether the persisted fields changed."""
    changed = False
    status = str(state.get("status") or task.get("status") or "waiting")
    total = int(state.get("totalLength") or 0)
    completed = int(state.get("completedLength") or 0)
    speed = int(state.get("downloadSpeed") or 0)
    connections = int(state.get("connections") or 0)
    error = None
    if status == "error":
        raw_message = str(state.get("errorMessage") or "")
        error = friendly_aria2_error(state.get("errorCode"), raw_message)
    elif status == "removed":
        status = "error"
        error = "任务已从下载器移除"
    if status == "complete" and total > 0:
        completed = total
        speed = 0
    files = []
    for entry in state.get("files") or []:
        if not isinstance(entry, dict):
            continue
        path = str(entry.get("path") or "")
        display = path
        if path.startswith(BASE_DIR + os.sep):
            display = path[len(BASE_DIR) + 1 :]
        files.append(
            {
                "path": display,
                "name": os.path.basename(path) or display,
                "length": int(entry.get("length") or 0),
                "completedLength": int(entry.get("completedLength") or 0),
            }
        )
    before = (
        task.get("status"),
        task.get("gid"),
        task.get("error"),
        task.get("totalLength"),
        task.get("files"),
    )
    task["status"] = status
    task["totalLength"] = total
    task["completedLength"] = completed
    task["downloadSpeed"] = speed
    task["connections"] = connections
    task["error"] = error
    if files:
        task["files"] = files
    after = (
        task.get("status"),
        task.get("gid"),
        task.get("error"),
        task.get("totalLength"),
        task.get("files"),
    )
    if before != after:
        changed = True
    return changed


def aria_states() -> dict[str, dict]:
    states: dict[str, dict] = {}
    for method, args in (
        ("tellActive", ()),
        ("tellWaiting", (0, 1000)),
        ("tellStopped", (0, 1000)),
    ):
        result = ARIA2.call(method, *args)
        if isinstance(result, list):
            for state in result:
                if isinstance(state, dict) and state.get("gid"):
                    states[str(state["gid"])] = state
    return states


def sync_tasks() -> tuple[bool, str | None]:
    """Refreshes every task from aria2 and resumes tasks interrupted by a restart."""
    ready = True
    aria_error = None
    try:
        ARIA2.ensure_started()
        states = aria_states()
    except (Aria2Unavailable, Aria2Error) as error:
        return False, str(error)
    changed = False
    for task in TASKS:
        gid = task.get("gid")
        state = states.get(str(gid)) if gid else None
        if state is not None:
            changed = apply_status(task, state) or changed
            continue
        if task.get("status") in ("waiting", "active", "paused"):
            if task.get("recover"):
                # Re-add after a gateway/aria2 restart; aria2 resumes partial files.
                try:
                    directory = task.get("dir") or os.path.join(BASE_DIR, task["id"])
                    os.makedirs(directory, exist_ok=True)
                    gid = ARIA2.add_uri(task["resolved"], task.get("protocol", "http"), directory)
                    task["gid"] = gid
                    task["recover"] = False
                    if task.get("pausedOnRecover"):
                        try:
                            ARIA2.call("forcePause", gid)
                        except (Aria2Error, Aria2Unavailable):
                            pass
                        task["pausedOnRecover"] = False
                        task["status"] = "paused"
                    changed = True
                except (Aria2Error, Aria2Unavailable) as error:
                    task["status"] = "error"
                    task["error"] = f"恢复任务失败：{error}"
                    task["recover"] = False
                    changed = True
            else:
                task["status"] = "error"
                task["error"] = "任务状态已丢失（下载器重启），请重新添加链接。"
                changed = True
    if changed:
        save_tasks()
    return ready, aria_error


def snapshot(do_sync: bool = True) -> dict:
    ready = True
    aria_error = None
    with TASKS_LOCK:
        if do_sync:
            ready, aria_error = sync_tasks()
        tasks = [json.loads(json.dumps(task, ensure_ascii=False)) for task in TASKS]
    tasks.sort(key=lambda t: (-int(t.get("createdAt") or 0)))
    return {
        "tasks": tasks,
        "baseDir": BASE_DIR,
        "aria2Ready": ready,
        "aria2Error": aria_error,
    }


def new_task_id() -> str:
    return uuid.uuid4().hex[:12]


def add_download(raw_link: str) -> dict:
    info = parse_link(raw_link)
    with TASKS_LOCK:
        key = dedupe_key(info["protocol"], info["resolved"])
        for existing in TASKS:
            same_key = dedupe_key(
                str(existing.get("protocol") or "http"), str(existing.get("resolved") or "")
            )
            if (
                same_key == key
                and existing.get("status") in ("waiting", "active", "paused")
            ):
                existing["duplicate"] = True
                return dict(existing)
        try:
            ARIA2.ensure_started()
        except Aria2Unavailable as error:
            raise Aria2Unavailable(str(error)) from error
        task_id = new_task_id()
        directory = os.path.join(BASE_DIR, task_id)
        os.makedirs(directory, exist_ok=True)
        try:
            gid = ARIA2.add_uri(info["resolved"], info["protocol"], directory)
        except (Aria2Error, Aria2Unavailable) as error:
            raise Aria2Error(f"添加下载失败：{error}") from error
        task = {
            "id": task_id,
            "source": info["source"],
            "kind": info["kind"],
            "protocol": info["protocol"],
            "resolved": info["resolved"],
            "title": info["title"],
            "status": "waiting",
            "gid": gid,
            "totalLength": 0,
            "completedLength": 0,
            "downloadSpeed": 0,
            "connections": 0,
            "error": None,
            "dir": directory,
            "files": [],
            "createdAt": int(time.time() * 1000),
        }
        TASKS.append(task)
        save_tasks()
        return dict(task)


def find_task(task_id: str) -> dict | None:
    for task in TASKS:
        if task.get("id") == task_id:
            return task
    return None


def pause_task(task_id: str) -> dict:
    with TASKS_LOCK:
        task = find_task(task_id)
        if not task:
            raise KeyError(task_id)
        gid = task.get("gid")
        if not gid or task.get("status") in ("complete", "error"):
            raise LinkError("当前状态无法暂停。")
        try:
            ARIA2.call("forcePause", gid)
        except (Aria2Error, Aria2Unavailable) as error:
            raise Aria2Error(f"暂停失败：{error}") from error
        task["status"] = "paused"
        save_tasks()
        return dict(task)


def resume_task(task_id: str) -> dict:
    with TASKS_LOCK:
        task = find_task(task_id)
        if not task:
            raise KeyError(task_id)
        gid = task.get("gid")
        if not gid or task.get("status") in ("complete", "error"):
            raise LinkError("当前状态无法继续。")
        try:
            ARIA2.call("unpause", gid)
        except (Aria2Error, Aria2Unavailable) as error:
            raise Aria2Error(f"继续下载失败：{error}") from error
        task["status"] = "waiting"
        save_tasks()
        return dict(task)


def remove_task(task_id: str) -> None:
    with TASKS_LOCK:
        task = find_task(task_id)
        if not task:
            raise KeyError(task_id)
        gid = task.get("gid")
        if gid:
            for method in ("forceRemove", "removeDownloadResult"):
                try:
                    ARIA2.call(method, gid)
                except (Aria2Error, Aria2Unavailable):
                    pass
        TASKS[:] = [t for t in TASKS if t.get("id") != task_id]
        save_tasks()


def init_tasks() -> None:
    os.makedirs(BASE_DIR, exist_ok=True)
    load_tasks()
    # Any task that was running when the gateway stopped is re-added on the first sync.
    for task in TASKS:
        if task.get("status") in ("waiting", "active", "paused"):
            task["recover"] = True
            task["pausedOnRecover"] = task.get("status") == "paused"
    log(f"loaded {len(TASKS)} direct download task(s) from {STATE_FILE}")


class GatewayHandler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "AuroraGateway/1.0"

    def log_message(self, fmt: str, *args) -> None:  # noqa: A003 - stdlib signature
        if self.path.startswith("/api/direct/"):
            log(f"{self.command} {self.path} -> {args[1] if len(args) > 1 else ''}")

    # --- helpers ---------------------------------------------------------------------

    def _read_json_body(self) -> dict:
        try:
            length = int(self.headers.get("Content-Length") or "0")
        except ValueError as error:
            raise LinkError("请求体长度无效。") from error
        if length < 0 or length > MAX_BODY:
            raise LinkError("请求体过大。")
        data = self.rfile.read(length) if length else b"{}"
        try:
            value = json.loads(data.decode("utf-8"))
        except (UnicodeDecodeError, ValueError) as error:
            raise LinkError(f"请求 JSON 无效：{error}") from error
        if not isinstance(value, dict):
            raise LinkError("请求 JSON 必须是对象。")
        return value

    def _send_json(self, status: int, payload: object) -> None:
        data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        self.send_response(status)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)
        self.close_connection = True

    def _handle_direct(self) -> bool:
        path = urlparse(self.path).path
        if not path.startswith("/api/direct/"):
            return False
        if path == "/api/direct/list":
            if self.command not in ("GET", "POST"):
                self._send_json(405, {"error": "Method not allowed"})
                return True
            self._send_json(200, snapshot())
            return True
        if self.command != "POST":
            self._send_json(405, {"error": "Method not allowed"})
            return True
        try:
            body = self._read_json_body()
            if path == "/api/direct/add":
                task = add_download(str(body.get("link") or ""))
                self._send_json(200, {"task": task})
            elif path == "/api/direct/pause":
                self._send_json(200, {"ok": True, "task": pause_task(str(body.get("id") or ""))})
            elif path == "/api/direct/resume":
                self._send_json(200, {"ok": True, "task": resume_task(str(body.get("id") or ""))})
            elif path == "/api/direct/remove":
                remove_task(str(body.get("id") or ""))
                self._send_json(200, {"ok": True})
            else:
                self._send_json(404, {"error": "Unknown direct API endpoint"})
        except KeyError:
            self._send_json(404, {"error": "任务不存在。"})
        except LinkError as error:
            self._send_json(400, {"error": str(error)})
        except Aria2Unavailable as error:
            self._send_json(503, {"error": str(error)})
        except Aria2Error as error:
            self._send_json(502, {"error": str(error)})
        except OSError as error:
            log(f"direct API failed: {error}")
            self._send_json(500, {"error": f"下载器错误：{error}"})
        return True

    # --- reverse proxy ---------------------------------------------------------------

    def _proxy(self) -> None:
        try:
            length = int(self.headers.get("Content-Length") or "0")
        except ValueError:
            length = 0
        body = self.rfile.read(length) if length > 0 else None
        connection = http.client.HTTPConnection(UPSTREAM_HOST, UPSTREAM_PORT, timeout=None)
        try:
            connection.putrequest(
                self.command,
                self.path,
                skip_host=True,
                skip_accept_encoding=True,
            )
            for key, value in self.headers.items():
                lower = key.lower()
                if lower in HOP_BY_HOP or lower in ("content-length", "accept-encoding"):
                    continue
                connection.putheader(key, value)
            if body is not None:
                connection.putheader("Content-Length", str(len(body)))
            connection.putheader("Connection", "close")
            connection.endheaders(body)
            response = connection.getresponse()
        except OSError as error:
            connection.close()
            self._send_json(502, {"error": f"backend unavailable: {error}"})
            return
        try:
            self.send_response(response.status, response.reason)
            upstream_length = response.getheader("Content-Length")
            for key, value in response.getheaders():
                lower = key.lower()
                if lower in HOP_BY_HOP or lower in ("content-length", "connection"):
                    continue
                self.send_header(key, value)
            if upstream_length is not None:
                self.send_header("Content-Length", upstream_length)
            self.send_header("Connection", "close")
            self.end_headers()
            self.close_connection = True
            if self.command == "HEAD":
                return
            while True:
                chunk = response.read1(131072)
                if not chunk:
                    break
                try:
                    self.wfile.write(chunk)
                    self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
                    break
        finally:
            try:
                response.close()
            except Exception:  # noqa: BLE001 - best-effort cleanup
                pass
            connection.close()

    # --- HTTP methods ----------------------------------------------------------------

    def do_GET(self) -> None:  # noqa: N802 - stdlib naming
        if not self._handle_direct():
            self._proxy()

    def do_HEAD(self) -> None:  # noqa: N802
        if not self._handle_direct():
            self._proxy()

    def do_POST(self) -> None:  # noqa: N802
        if not self._handle_direct():
            self._proxy()

    def do_PUT(self) -> None:  # noqa: N802
        if not self._handle_direct():
            self._proxy()

    def do_DELETE(self) -> None:  # noqa: N802
        if not self._handle_direct():
            self._proxy()

    def do_OPTIONS(self) -> None:  # noqa: N802
        if not self._handle_direct():
            self._proxy()

    def do_PATCH(self) -> None:  # noqa: N802
        if not self._handle_direct():
            self._proxy()


class GatewayServer(ThreadingHTTPServer):
    daemon_threads = True
    allow_reuse_address = True


def parse_gateway_addr(value: str) -> tuple[str, int]:
    host, _, port = value.rpartition(":")
    if not host:
        return "0.0.0.0", int(port or "8787")
    return host or "0.0.0.0", int(port or "8787")


def main() -> None:
    host, port = parse_gateway_addr(GATEWAY_ADDR)
    init_tasks()
    try:
        ARIA2.ensure_started()
    except Aria2Unavailable as error:
        log(f"aria2 not ready at start-up: {error}")
    server = GatewayServer((host, port), GatewayHandler)
    log(f"listening on {host}:{port}, upstream {UPSTREAM_HOST}:{UPSTREAM_PORT}, downloads {BASE_DIR}")
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
