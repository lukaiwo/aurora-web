# Aurora

**极光流媒体工作台 / Aurora Web Workbench** — self-hosted torrent search, streaming and multi-protocol downloads.

Aurora puts the whole workflow — *find → download → play* — on one page: search magnets, paste Thunder (迅雷) links, download HTTP/FTP direct links, and recognize Baidu Netdisk / Quark share links, then stream torrents while they download.

Aurora 把「找资源 → 下载 / 播放」收进一个页面：搜磁力、贴迅雷链接、下 HTTP/FTP 直链、识别百度网盘 / 夸克分享链接，再交给内置播放器边下边播。

## Features / 功能

- **Aggregated search / 聚合搜索**: query public indexers, filter by resolution, seeders, size and source; the best pick is flagged automatically. 按关键词检索公开索引源，按清晰度、做种数、体积、来源筛选排序，自动标出 Best pick。
- **Stream while downloading / 边下边播**: powered by librqbit and Aurora's own streaming engine — hit Play and seek. 点 Play 即可起播并支持拖动进度条。
- **Direct downloads / 直链下载**: decodes `thunder://` (迅雷) links and accepts `magnet:`, `http(s)://`, `ftp://`; pause, resume, remove, and tasks come back after a restart. 迅雷链接自动解码，支持 `magnet:`、`http(s)://`、`ftp://`，可暂停、继续、移除，重启后自动恢复任务。
- **Netdisk recognition / 网盘链接识别**: paste Baidu Netdisk (百度网盘) and Quark (夸克网盘) share text, extract link and access code, copy / open the page in one click (no login or membership bypass). 粘贴百度网盘、夸克网盘分享文本自动提取链接与提取码，一键复制 / 打开网页（不绕过登录或会员解析）。
- **Local library / 本地媒体库**: keeps watch progress grouped by torrent, resume anytime. 记录观看进度，按种子分组，随时续播。
- **Network & privacy / 网络与隐私**: Direct, SOCKS5 proxy, WireGuard config; no telemetry, no account. 支持直连、SOCKS5 代理、WireGuard 配置，无遥测、无账号。

## Quick start (Docker) / 快速开始

```bash
cd deploy
cp .env.example .env   # optional: set AURORA_API_TOKEN, TORRENTPLAYER_WEB_TOKEN, ...
docker compose up -d --build
# listens on http://<host>:8787/
```

Or build manually / 或手动构建：

```bash
docker build -f deploy/Dockerfile -t aurora-web:local .
docker run -d --name aurora-web --restart unless-stopped \
  -p 8787:8787 -v /path/to/data:/data aurora-web:local
```

- **Data / 数据目录**: `/data` (`config/` settings, `data/` queue & library, `local/downloads/` torrent downloads, `direct/` direct downloads & task records).
- **Ports / 端口**: 8787 public gateway, 8788 internal backend, 6800 aria2 RPC (loopback only).
- **Environment / 环境变量**: `TORRENTPLAYER_WEB_TOKEN` (Bearer token for `/api`), `TORRENTPLAYER_ALLOWED_HOSTS` (extra allowed Hosts), `AURORA_API_TOKEN` (Bearer token for the automation API / MCP; loopback-only when empty). See `deploy/.env.example`.
- **Container config / 容器配置**: `deploy/docker-compose.yml` ships a service named `aurora-web` with a `/healthz` healthcheck, JSON log rotation (`10m` × 3), `/data` volume and port 8787; `deploy/.env.example` holds the environment template. 含 `/healthz` 健康检查、日志轮转、`/data` 数据卷与 8787 端口映射。

## Automation API / 自动化 API

Base URL `http://<host>:8787`, JSON UTF-8 in and out. Scripts and CI can batch-create download queue entries, inspect progress and control tasks. 脚本 / CI 可批量创建下载队列、查询进度、控制任务。

### Authentication / 鉴权

- Send `Authorization: Bearer <AURORA_API_TOKEN>` (or `X-API-Token: <token>`). 请求头二选一。
- `AURORA_API_TOKEN` comes from the container environment (falls back to `TORRENTPLAYER_WEB_TOKEN` if unset). When both are empty, only loopback clients (`127.0.0.1` / `::1`) may use the API; remote callers receive `403`. 两个 token 都为空时仅允许本机回环访问，远程返回 403。
- `GET /healthz` and the bundled UI endpoints `/api/direct/*` do not require the API token. `/healthz` 与页面自用的 `/api/direct/*` 不需要 token。
- `POST` bodies must be JSON objects up to 1 MiB. 请求体须为 JSON 对象，上限 1 MiB。

### Errors / 错误响应

All errors return `{"error": "<message>"}` with an HTTP status: 失败统一返回 `{"error": "..."}`。

| Status | Meaning / 含义 |
| --- | --- |
| `400` | Invalid JSON, missing/empty `id`/`ids`/links, unreadable link, `ed2k://` or unsupported action / 参数或链接无效 |
| `401` | Missing or wrong token / 缺少或错误的 token |
| `403` | Remote caller while no API token is configured / 未配置 token 时远程调用 |
| `404` | Unknown task id or endpoint / 任务或接口不存在 |
| `405` | Wrong HTTP method / 方法不允许 |
| `500` | Local filesystem or unexpected gateway error / 网关本地错误 |
| `502` | aria2 RPC rejected the request / aria2 RPC 报错 |
| `503` | aria2c is missing or unreachable / aria2 不可用 |

### Endpoint summary / 接口总览

| Method & path | Auth | Body / query | Returns |
| --- | --- | --- | --- |
| `GET /healthz` | — | — | `{ ok, service, version, aria2Ready, tasks, active, uptime }` |
| `GET /api/downloads` | Bearer | `?status=active,waiting` (optional) | `{ tasks, counts, baseDir, aria2Ready, aria2Error }` |
| `POST /api/downloads/batch` | Bearer | `{"text": "..."}` or `{"links": [...]}` / `{"items": [...]}` | `{ added, duplicates, netdisk, errors, results, tasks }` |
| `POST /api/downloads/add` | Bearer | same as batch | batch result plus `task` when exactly one new task was created |
| `POST /api/downloads/pause` | Bearer | `{"id": "..."}` or `{"ids": [...]}` | single `{ ok, task }` or batch `{ ok, count, results }` |
| `POST /api/downloads/resume` | Bearer | `{"id": "..."}` or `{"ids": [...]}` | single `{ ok, task }` or batch `{ ok, count, results }` |
| `POST /api/downloads/remove` | Bearer | `{"id": "..."}` or `{"ids": [...]}` | single `{ ok }` or batch `{ ok, count, results }` |

### GET /healthz

No authentication. Used by the container healthcheck. 容器健康检查。

```json
{
  "ok": true,
  "service": "aurora-gateway",
  "version": "1.0",
  "aria2Ready": true,
  "tasks": 2,
  "active": 1,
  "uptime": 3600
}
```

| Field | Type | Meaning / 含义 |
| --- | --- | --- |
| `ok` | bool | Gateway HTTP server is up / 网关在线 |
| `aria2Ready` | bool | aria2c process is running / aria2 进程存活 |
| `tasks` | int | Total persisted tasks / 任务总数 |
| `active` | int | Tasks currently downloading / 下载中数量 |
| `uptime` | int | Seconds since the gateway started / 网关运行秒数 |

### GET /api/downloads

Query parameter `status` filters by comma-separated task statuses (`waiting`, `active`, `paused`, `complete`, `error`). 支持 `?status=active,waiting` 过滤。

```json
{
  "tasks": [
    {
      "id": "7872a8635393",
      "source": "thunder://QUFodHRwczovL21pcnJvcnMudHVuYS50c2luZ2h1YS5lZHUuY24v...",
      "kind": "thunder",
      "protocol": "http",
      "resolved": "https://mirrors.tuna.tsinghua.edu.cn/ubuntu/ls-lR.gz",
      "title": "ls-lR.gz",
      "status": "active",
      "gid": "96b307aa35451c74",
      "totalLength": 41143708,
      "completedLength": 5324800,
      "downloadSpeed": 4115393,
      "connections": 8,
      "error": null,
      "dir": "/data/direct/7872a8635393",
      "files": [
        { "path": "7872a8635393/ls-lR.gz", "name": "ls-lR.gz", "length": 41143708, "completedLength": 2097152 }
      ],
      "createdAt": 1798094491358
    }
  ],
  "counts": { "active": 1, "complete": 1 },
  "baseDir": "/data/direct",
  "aria2Ready": true,
  "aria2Error": null
}
```

`DownloadTask` fields / 任务字段:

| Field | Type | Meaning / 含义 |
| --- | --- | --- |
| `id` | string | 12-char task id used by pause/resume/remove |
| `source` | string | Original input (`thunder://...`, magnet or URL) / 原始输入 |
| `kind` | string | Input kind: `thunder` \| `magnet` \| `http` \| `ftp` |
| `protocol` | string | Resolved protocol: `magnet` \| `http` \| `ftp` |
| `resolved` | string | Real URL / magnet sent to aria2 (thunder decoded) / 解码后的实际地址 |
| `title` | string | Display name / 显示名称 |
| `status` | string | `waiting` \| `active` \| `paused` \| `complete` \| `error` |
| `gid` | string | aria2 GID / aria2 任务标识 |
| `totalLength` / `completedLength` | int | Bytes total / done / 总字节数与已完成字节数 |
| `downloadSpeed` | int | Bytes per second / 当前速度 |
| `connections` | int | Peer / HTTP connections / 连接数 |
| `error` | string \| null | Friendly failure message / 失败原因 |
| `dir` | string | Server-side folder for this task / 服务端保存目录 |
| `files` | array | `{ path, name, length, completedLength }` entries / 文件列表 |
| `createdAt` | int | Creation time, Unix milliseconds / 创建时间戳（毫秒） |

### POST /api/downloads/batch

Accepts any combination of these body fields (all optional, at least one required). 以下字段可任意组合，至少传一个：

| Field | Type | Notes / 说明 |
| --- | --- | --- |
| `text` | string | Newline-separated links or share texts; each line is parsed independently / 多行文本，逐行解析 |
| `links` | string[] | Each entry may be a link or a share text / 链接或分享文本数组 |
| `items` | array | Entries may be strings or objects with `link` / `url` / `source` / `text` |
| `link` | string | Single link convenience field / 单条链接快捷字段 |

Parsing rules / 解析规则:
- A line containing a 百度网盘 or 夸克网盘 share link is returned in `netdisk` with its extraction code and is **not** queued. 百度/夸克分享只识别（链接 + 提取码），不入队。
- Other lines are scanned for `thunder://`, `magnet:?`, `ed2k://`, `http(s)://`, `ftp://` tokens; punctuation around them is trimmed. 其余文本提取链接。
- `thunder://` is decoded to its real URL / magnet. 迅雷链接解码真实地址。
- `ed2k://` and lines without any link are reported under `errors` (per-item, the request still succeeds). ed2k 与无链接行逐条报错，请求仍返回 200。
- Duplicates (same magnet `btih` or same resolved URL while `waiting` / `active` / `paused`) are reported as `duplicate` without creating a new task. 重复任务返回 duplicate。

Request examples / 请求示例:

```bash
curl -X POST http://<host>:8787/api/downloads/batch \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"text":"magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel\nthunder://QUFodHRwczovL21pcnJvcnMudHVuYS50c2luZ2h1YS5lZHUuY24vdWJ1bnR1L2xzLWxSLmd6Wlo=\n链接: https://pan.baidu.com/s/1AbCdEfGhIjKlMnOpQrStUv 提取码: 8x8x"}'

curl -X POST http://<host>:8787/api/downloads/batch \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"links":["https://mirrors.tuna.tsinghua.edu.cn/ubuntu/ls-lR.gz"]}'
```

Response example / 响应示例:

```json
{
  "added": 1,
  "duplicates": 0,
  "netdisk": [
    {
      "status": "netdisk",
      "kind": "netdisk",
      "provider": "baidu",
      "name": "百度网盘",
      "url": "https://pan.baidu.com/s/1AbCdEfGhIjKlMnOpQrStUv",
      "code": "8x8x"
    }
  ],
  "errors": [
    { "status": "error", "link": "ed2k://|file|a|1|abc|", "error": "暂不支持 ed2k 电驴链接（aria2 不支持该协议）。请改用 magnet 或 http(s) 直链。" }
  ],
  "results": [
    { "status": "added", "link": "magnet:?xt=urn:btih:08ada5a7...", "task": { "id": "4c603091a135", "status": "waiting" } },
    { "status": "netdisk", "kind": "netdisk", "provider": "baidu", "name": "百度网盘", "url": "https://pan.baidu.com/s/1AbCdEfGhIjKlMnOpQrStUv", "code": "8x8x" },
    { "status": "error", "link": "ed2k://|file|a|1|abc|", "error": "暂不支持 ed2k 电驴链接（aria2 不支持该协议）。请改用 magnet 或 http(s) 直链。" }
  ],
  "tasks": [ { "id": "4c603091a135", "title": "Sintel", "status": "waiting" } ]
}
```

`results[].status` values / 结果状态:

| Status | Meaning / 含义 |
| --- | --- |
| `added` | New task queued, `task` is the created DownloadTask / 已新建任务 |
| `duplicate` | Same link already `waiting` / `active` / `paused`, `task` is the existing one / 已存在 |
| `netdisk` | Share link recognised; fields `provider`, `name`, `url`, `code` / 网盘已识别未入队 |
| `error` | This item failed; see `error` / 该条失败 |

`tasks` contains the current task list when at least one task was added or deduplicated, otherwise `[]`. 有新增或重复任务时返回当前任务列表，否则为空数组。

### POST /api/downloads/add

Same request body as `/api/downloads/batch`. The response is the same batch object, with an extra top-level `task` when exactly one **new** task was created (not present for duplicates, netdisk links or errors). 与 batch 相同；仅新建恰好一个任务时额外返回顶层 `task`。

```bash
curl -X POST http://<host>:8787/api/downloads/add \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"link":"https://mirrors.tuna.tsinghua.edu.cn/ubuntu/ls-lR.gz"}'
```

### POST /api/downloads/pause | resume | remove

Single task / 单任务请求:

```bash
curl -X POST http://<host>:8787/api/downloads/pause \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"id":"4c603091a135"}'
# -> {"ok": true, "task": { ... }}     (remove returns {"ok": true})
```

Batch / 批量请求:

```bash
curl -X POST http://<host>:8787/api/downloads/remove \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"ids":["4c603091a135","7872a8635393"]}'
```

```json
{
  "ok": true,
  "count": 2,
  "results": [
    { "id": "4c603091a135", "ok": true },
    { "id": "7872a8635393", "ok": false, "error": "任务不存在。" }
  ]
}
```

- `pause` on a `complete` / `error` task returns `400` for single mode or `ok: false` in batch mode. 已完成/失败任务不能暂停。
- `resume` unpauses a task and returns it to `waiting` / `active`. 继续任务。
- `remove` deletes the task record and aria2 entry; downloaded files on disk are left untouched. 移除任务不删除已下载文件。
- Batch `ok` is `true` only when every id succeeded; per-id results are always in `results`. 批量接口逐条返回结果，`ok` 仅在全部成功时为 true。

### Python example / Python 示例

```python
import json, os, urllib.request

BASE = os.environ.get("AURORA_API_URL", "http://127.0.0.1:8787")
TOKEN = os.environ["AURORA_API_TOKEN"]

def api(method, path, body=None):
    data = json.dumps(body).encode() if body is not None else None
    headers = {"Authorization": f"Bearer {TOKEN}", "Content-Type": "application/json"}
    req = urllib.request.Request(BASE + path, data=data, headers=headers, method=method)
    with urllib.request.urlopen(req, timeout=30) as resp:
        return json.loads(resp.read().decode())

result = api("POST", "/api/downloads/batch", {
    "text": "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel\n"
            "https://pan.quark.cn/s/0a1b2c3d4e5f 提取码: abcd",
})
print(result["added"], [item["url"] for item in result["netdisk"]])
for item in result["results"]:
    if item["status"] == "added":
        print(item["task"]["id"], item["task"]["title"])
```

### Legacy UI endpoints / 页面自用接口

The bundled frontend calls these without a token; they mirror the older API and stay available for compatibility. 前端页面免 token 调用：

| Method & path | Body | Returns |
| --- | --- | --- |
| `GET /api/direct/list` | — | `{ tasks, baseDir, aria2Ready, aria2Error }` |
| `POST /api/direct/add` | `{"link": "..."}` | `{ task }` |
| `POST /api/direct/pause` / `resume` | `{"id": "..."}` | `{ ok, task }` |
| `POST /api/direct/remove` | `{"id": "..."}` | `{ ok }` |

## MCP support / MCP 支持

`deploy/mcp_server.py` is a zero-dependency MCP server over stdio (Python 3.10+). It speaks JSON-RPC 2.0 with newline-delimited messages (Content-Length framing is also accepted) and implements `initialize`, `tools/list`, `tools/call` and `ping`. Supported protocol versions: `2024-11-05`, `2025-03-26`, `2025-06-18` (echoes the client version when supported). 零依赖 stdio MCP 服务，支持上述协议版本。

### Environment / 环境变量

| Variable | Default | Meaning / 说明 |
| --- | --- | --- |
| `AURORA_API_URL` | `http://127.0.0.1:8787` | Gateway base URL / 网关地址 |
| `AURORA_API_TOKEN` | *(empty)* | Bearer token sent with API calls / 与网关一致的 token |
| `AURORA_API_TIMEOUT` | `30` | Per-request timeout in seconds / 请求超时秒数 |

### Tools / 工具

| Tool | Arguments | Calls | Returns |
| --- | --- | --- | --- |
| `add_downloads` | `links?: string[]`, `text?: string` (at least one) | `POST /api/downloads/batch` | Batch result JSON (`added`, `duplicates`, `netdisk`, `errors`, `results`, `tasks`) |
| `list_downloads` | `status?: string` (e.g. `"active,waiting"`) | `GET /api/downloads` | `{ tasks, counts, baseDir, aria2Ready, aria2Error }` |
| `pause_download` | `id?: string` or `ids?: string[]` | `POST /api/downloads/pause` | Single `{ ok, task }` or batch `{ ok, count, results }` |
| `resume_download` | `id?: string` or `ids?: string[]` | `POST /api/downloads/resume` | Single `{ ok, task }` or batch `{ ok, count, results }` |
| `remove_download` | `id?: string` or `ids?: string[]` | `POST /api/downloads/remove` | Single `{ ok }` or batch `{ ok, count, results }` |
| `get_status` | — | `GET /healthz` | Health object |

Tool results wrap the JSON as MCP `content: [{"type":"text","text":"..."}]`. Failures return `isError: true` with text `Error: <message>` (for example an unreachable gateway or a wrong token). 失败时 `isError: true` 并附错误信息。

### Client config / 客户端配置

Copy `deploy/mcp.example.json` into your MCP client config and adjust paths/env. 复制并按需修改：

```json
{
  "mcpServers": {
    "aurora": {
      "command": "python3",
      "args": ["/path/to/aurora-web/deploy/mcp_server.py"],
      "env": {
        "AURORA_API_URL": "http://127.0.0.1:8787",
        "AURORA_API_TOKEN": "same-token-as-deploy-env"
      }
    }
  }
}
```

Example prompts / 示例指令:
- “把这三个磁力链接加到 Aurora 下载队列” → `add_downloads` with `links` → returns queued tasks and any netdisk/errors.
- “看看 Aurora 还在下什么” → `list_downloads` with `status: "active"`.
- “暂停任务 4c603091a135” → `pause_download` with `id`.

## Download test examples / 下载测试示例

Paste any of these into the home input or **Downloads → Add link**. 可粘贴到首页输入框或 Downloads 页输入框测试。

| Type / 类型 | Example / 示例 |
| --- | --- |
| Magnet · public test torrent / 磁力（公开测试种子） | `magnet:?xt=urn:btih:dd8255ecdc7ca55fb0bbf81323d87062db1f6d1c&dn=Big+Buck+Bunny&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce` |
| Magnet · open movie / 磁力（开源电影 Sintel） | `magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce` |
| Thunder (迅雷) `thunder://` | `thunder://QUFodHRwczovL21pcnJvcnMudHVuYS50c2luZ2h1YS5lZHUuY24vdWJ1bnR1L2xzLWxSLmd6Wlo=` — decodes to `https://mirrors.tuna.tsinghua.edu.cn/ubuntu/ls-lR.gz`（清华镜像站） |
| Direct HTTP / 直链 | `https://mirrors.tuna.tsinghua.edu.cn/ubuntu/ls-lR.gz` |
| Baidu Netdisk format / 百度网盘（格式示例） | `链接: https://pan.baidu.com/s/1AbCdEfGhIjKlMnOpQrStUv 提取码: 8x8x` — replace with a real share link / 仅示例，请替换成真实分享链接 |
| Quark Netdisk format / 夸克网盘（格式示例） | `https://pan.quark.cn/s/0a1b2c3d4e5f 提取码: abcd` — format only / 仅格式示例，请替换成真实分享链接 |

Notes / 说明:

- Magnet examples are well-known public test torrents (Big Buck Bunny / Sintel from WebTorrent); the Thunder example points at a file on the Tsinghua open-source mirror. 磁力示例为 WebTorrent 公开测试种子，迅雷示例指向清华开源镜像站文件，均用于合法测试。
- Netdisk entries only extract the link and access code; no login bypass or paid-share parsing. 网盘条目只提取链接与提取码，不绕过登录或会员解析。
- `ed2k://` is not supported (aria2 cannot handle it); use a magnet or an `http(s)` direct link instead. `ed2k://` 暂不支持，请改用 magnet 或 `http(s)` 直链。

## Project layout / 目录结构

| Path / 路径 | Description / 说明 |
| --- | --- |
| `ui/` | Svelte 5 + Vite + TypeScript frontend / 前端 |
| `src-tauri/` | Rust web backend (axum IPC / SSE / streaming proxy) / Rust Web 后端 |
| `crates/` | Search engine, torrent swarm, streaming reader, media probe, settings, library / 搜索引擎、种子引擎、流式读取、媒体探测、设置与媒体库 |
| `deploy/` | Dockerfile, compose, `.env.example`, entrypoint, gateway `gateway.py` and MCP server `mcp_server.py` / 部署、网关与 MCP |
| `vendor/` | Locally patched third-party crates (librqbit-dht / tracker-comms / tokio-wireguard) / 第三方补丁依赖 |

## Development / 开发

```bash
# Frontend / 前端
cd ui
npm install
npm run dev      # /api and /stream proxy to 127.0.0.1:8787
npm test
npm run build

# Backend (Rust 1.90+) / 后端
cargo run -p torrentplayer-app
```

## Notes / 说明

- Baidu Netdisk and Quark are recognized only (link + access code); no bypass of login or membership is provided. 百度网盘、夸克只做链接与提取码识别，不提供绕过登录或会员的解析下载。
- For personal study and self-hosting only; obey the laws and regulations of your region. 本项目仅供个人学习与自托管使用，请遵守你所在地区的法律法规。
- Compatibility: internal crate names, binary name, environment variables (`TORRENTPLAYER_*`) and the default install path keep the legacy identifiers so existing deployments and data directories keep working; the UI and docs use the Aurora name. 兼容性：内部 crate 名、二进制名、环境变量（`TORRENTPLAYER_*`）与默认安装路径保留旧标识，避免破坏既有部署与数据目录；界面与文案均已更名 Aurora。

## License

[MIT](LICENSE) © 2026 lukaiwo
