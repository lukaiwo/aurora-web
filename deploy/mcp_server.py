#!/usr/bin/env python3
"""Aurora MCP server (stdio, stdlib only).

Exposes the Aurora download gateway to MCP clients (Claude Desktop, Cursor, WorkBuddy, ...):

  add_downloads     queue magnet / 迅雷 thunder:// / http(s) / ftp links, or detect 百度网盘 / 夸克网盘
                    share text (returns link + extraction code); accepts `links` array or `text` lines
  list_downloads    list tasks, optionally filtered by `status`
  pause_download    pause one task (`id`) or many (`ids`)
  resume_download   resume one task (`id`) or many (`ids`)
  remove_download   remove one task (`id`) or many (`ids`)
  get_status        gateway health (aria2 readiness, task counts, uptime)

Environment:
  AURORA_API_URL    gateway base URL (default http://127.0.0.1:8787)
  AURORA_API_TOKEN  bearer token matching the gateway's AURORA_API_TOKEN (or TORRENTPLAYER_WEB_TOKEN)
  AURORA_API_TIMEOUT seconds per request (default 30)

Run:  AURORA_API_URL=http://<gateway-host>:8787 AURORA_API_TOKEN=... python3 deploy/mcp_server.py
"""

from __future__ import annotations

import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request

API_URL = os.environ.get("AURORA_API_URL", "http://127.0.0.1:8787").rstrip("/")
API_TOKEN = os.environ.get("AURORA_API_TOKEN", "")
TIMEOUT = float(os.environ.get("AURORA_API_TIMEOUT", "30"))
SERVER_INFO = {"name": "aurora-mcp", "version": "1.0.0"}
SUPPORTED_PROTOCOLS = ("2024-11-05", "2025-03-26", "2025-06-18")
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))

TOOLS = [
    {
        "name": "add_downloads",
        "description": (
            "Queue downloads in Aurora. Accepts an array `links` or newline-separated `text`; each entry may be a "
            "magnet link, a 迅雷 thunder:// link, an http(s)/ftp direct link, or 百度网盘 / 夸克网盘 share text. "
            "Netdisk shares are recognised (URL + extraction code) and returned in `netdisk`, not downloaded. "
            "Set `dir` to save into another folder whitelisted via AURORA_ALLOWED_DOWNLOAD_DIRS on the gateway. "
            "Returns counts plus per-item results."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "links": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "Links or share texts to queue.",
                },
                "text": {
                    "type": "string",
                    "description": "Newline-separated links or share texts to queue.",
                },
                "dir": {
                    "type": "string",
                    "description": (
                        "Absolute target folder on the gateway. Must be listed in "
                        "AURORA_ALLOWED_DOWNLOAD_DIRS (or the default DIRECT_DOWNLOAD_DIR)."
                    ),
                },
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "list_downloads",
        "description": (
            "List Aurora download tasks with status, progress, speed and files. Optional status filter. "
            "The response includes `baseDir` (default save folder) and `allowedDirs` (all folders accepted by `add_downloads.dir`)."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "status": {
                    "type": "string",
                    "description": "Comma-separated status filter: waiting, active, paused, complete, error.",
                }
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "pause_download",
        "description": "Pause one download (`id`) or several (`ids`).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "Task id to pause."},
                "ids": {"type": "array", "items": {"type": "string"}, "description": "Task ids to pause."},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "resume_download",
        "description": "Resume one paused download (`id`) or several (`ids`).",
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "Task id to resume."},
                "ids": {"type": "array", "items": {"type": "string"}, "description": "Task ids to resume."},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "remove_download",
        "description": "Remove one download task (`id`) or several (`ids`) from Aurora.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "Task id to remove."},
                "ids": {"type": "array", "items": {"type": "string"}, "description": "Task ids to remove."},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "get_status",
        "description": "Check the Aurora gateway health: aria2 readiness, task counts and uptime.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
]


class ApiError(RuntimeError):
    """The gateway returned an error or could not be reached."""

    def __init__(self, message: str, status: int | None = None) -> None:
        super().__init__(message)
        self.status = status


def api_request(method: str, path: str, body: dict | None = None, auth: bool = True) -> dict:
    url = API_URL + path
    data = json.dumps(body, ensure_ascii=False).encode("utf-8") if body is not None else None
    headers = {"Accept": "application/json", "User-Agent": "aurora-mcp/1.0"}
    if data is not None:
        headers["Content-Type"] = "application/json; charset=utf-8"
    if auth and API_TOKEN:
        headers["Authorization"] = f"Bearer {API_TOKEN}"
    request = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with OPENER.open(request, timeout=TIMEOUT) as response:
            raw = response.read().decode("utf-8", errors="replace")
            return json.loads(raw) if raw.strip() else {}
    except urllib.error.HTTPError as error:
        raw = error.read().decode("utf-8", errors="replace")
        try:
            payload = json.loads(raw)
            message = payload.get("error") or payload.get("message") or raw
        except ValueError:
            message = raw or str(error)
        raise ApiError(f"HTTP {error.code}: {message}", error.code) from error
    except urllib.error.URLError as error:
        raise ApiError(f"cannot reach Aurora gateway at {API_URL}: {error.reason}") from error
    except TimeoutError as error:
        raise ApiError(f"timed out talking to Aurora gateway at {API_URL}") from error


def task_action(action: str, arguments: dict) -> dict:
    ids = arguments.get("ids")
    single = arguments.get("id")
    if isinstance(ids, list) and ids:
        return api_request("POST", f"/api/downloads/{action}", {"ids": [str(value) for value in ids]})
    if isinstance(single, str) and single.strip():
        return api_request("POST", f"/api/downloads/{action}", {"id": single.strip()})
    raise ValueError("provide `id` (string) or `ids` (array of strings)")


def call_tool(name: str, arguments: dict) -> dict:
    if name == "add_downloads":
        payload: dict = {}
        if isinstance(arguments.get("links"), list) and arguments["links"]:
            payload["links"] = [str(item) for item in arguments["links"]]
        if isinstance(arguments.get("text"), str) and arguments["text"].strip():
            payload["text"] = arguments["text"]
        if isinstance(arguments.get("dir"), str) and arguments["dir"].strip():
            payload["dir"] = arguments["dir"].strip()
        if not payload:
            raise ValueError("provide `links` (array) or `text` (newline-separated string)")
        return api_request("POST", "/api/downloads/batch", payload)
    if name == "list_downloads":
        query = ""
        status = arguments.get("status")
        if isinstance(status, str) and status.strip():
            query = "?" + urllib.parse.urlencode({"status": status.strip()})
        return api_request("GET", "/api/downloads" + query)
    if name == "pause_download":
        return task_action("pause", arguments)
    if name == "resume_download":
        return task_action("resume", arguments)
    if name == "remove_download":
        return task_action("remove", arguments)
    if name == "get_status":
        return api_request("GET", "/healthz", auth=False)
    raise ValueError(f"unknown tool: {name}")


def text_result(payload: object, is_error: bool = False) -> dict:
    if isinstance(payload, str):
        text = payload
    else:
        text = json.dumps(payload, ensure_ascii=False, indent=2)
    return {"content": [{"type": "text", "text": text}], "isError": is_error}


def handle_jsonrpc(message: dict) -> dict | None:
    method = message.get("method")
    request_id = message.get("id")
    params = message.get("params") if isinstance(message.get("params"), dict) else {}
    is_notification = "id" not in message

    if method == "notifications/initialized" or method == "notifications/cancelled":
        return None
    if method == "initialize":
        requested = params.get("protocolVersion")
        protocol = requested if requested in SUPPORTED_PROTOCOLS else SUPPORTED_PROTOCOLS[0]
        result = {
            "protocolVersion": protocol,
            "capabilities": {"tools": {"listChanged": False}},
            "serverInfo": SERVER_INFO,
            "instructions": (
                "Aurora is a self-hosted torrent / 迅雷 / 网盘 / direct-link download workbench. "
                "Use add_downloads to queue links, list_downloads to inspect the queue, "
                "and pause/resume/remove_download to manage tasks."
            ),
        }
        return {"jsonrpc": "2.0", "id": request_id, "result": result}
    if method == "ping":
        return None if is_notification else {"jsonrpc": "2.0", "id": request_id, "result": {}}
    if method == "tools/list":
        return {"jsonrpc": "2.0", "id": request_id, "result": {"tools": TOOLS}}
    if method == "tools/call":
        name = params.get("name")
        arguments = params.get("arguments") if isinstance(params.get("arguments"), dict) else {}
        if not isinstance(name, str):
            return {
                "jsonrpc": "2.0",
                "id": request_id,
                "error": {"code": -32602, "message": "tools/call needs a tool name"},
            }
        try:
            result = call_tool(name, arguments)
            return {"jsonrpc": "2.0", "id": request_id, "result": text_result(result)}
        except (ApiError, ValueError) as error:
            return {"jsonrpc": "2.0", "id": request_id, "result": text_result(f"Error: {error}", True)}
    if method in ("resources/list", "prompts/list"):
        key = method.split("/", 1)[0]
        return {"jsonrpc": "2.0", "id": request_id, "result": {key: []}}
    if is_notification:
        return None
    return {
        "jsonrpc": "2.0",
        "id": request_id,
        "error": {"code": -32601, "message": f"Method not found: {method}"},
    }


def read_messages():
    """Yields decoded JSON objects from stdin (newline-delimited JSON or Content-Length framed)."""
    stream = sys.stdin.buffer
    while True:
        line = stream.readline()
        if not line:
            return
        stripped = line.strip()
        if not stripped:
            continue
        if stripped.lower().startswith(b"content-length:"):
            try:
                length = int(stripped.split(b":", 1)[1].strip())
            except ValueError:
                continue
            while True:
                header = stream.readline()
                if not header or header in (b"\r\n", b"\n"):
                    break
            payload = stream.read(length)
            if not payload:
                return
            raw = payload
        else:
            raw = stripped
        try:
            value = json.loads(raw.decode("utf-8", errors="replace"))
        except ValueError as error:
            print(f"[aurora-mcp] ignoring invalid JSON: {error}", file=sys.stderr, flush=True)
            continue
        yield value


def write_message(payload: dict) -> None:
    sys.stdout.write(json.dumps(payload, ensure_ascii=False, separators=(",", ":")) + "\n")
    sys.stdout.flush()


def main() -> None:
    print(f"[aurora-mcp] serving stdio -> {API_URL} (token {'set' if API_TOKEN else 'unset'})", file=sys.stderr, flush=True)
    for message in read_messages():
        if isinstance(message, list):
            replies = [reply for item in message if isinstance(item, dict) for reply in [handle_jsonrpc(item)] if reply]
            if replies:
                write_message(replies)  # type: ignore[arg-type]
            continue
        if not isinstance(message, dict):
            continue
        reply = handle_jsonrpc(message)
        if reply is not None:
            write_message(reply)


if __name__ == "__main__":
    try:
        main()
    except (KeyboardInterrupt, BrokenPipeError):
        pass
