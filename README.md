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

Batch-create download queue entries from scripts or CI. Send `Authorization: Bearer <AURORA_API_TOKEN>` (or `X-API-Token`); when the token is empty only loopback clients are accepted. 脚本 / CI 批量创建下载队列：

```bash
# Batch queue: newline text or links array; detects magnet / 迅雷 thunder:// / http(s) / ftp
# and recognises 百度网盘 / 夸克网盘 share text (returned with link + extraction code, not queued).
curl -X POST http://<host>:8787/api/downloads/batch \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"text":"magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel\nthunder://QUFodHRwczovL21pcnJvcnMudHVuYS50c2luZ2h1YS5lZHUuY24vdWJ1bnR1L2xzLWxSLmd6Wlo=\nhttps://pan.baidu.com/s/1AbCdEfGhIjKlMnOpQrStUv 提取码: 8x8x"}'

# Array form / 数组形式
curl -X POST http://<host>:8787/api/downloads/batch \
  -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"links":["https://mirrors.tuna.tsinghua.edu.cn/ubuntu/ls-lR.gz"]}'

curl -H "Authorization: Bearer $AURORA_API_TOKEN" http://<host>:8787/api/downloads
curl -H "Authorization: Bearer $AURORA_API_TOKEN" "http://<host>:8787/api/downloads?status=active,waiting"
curl -X POST -H "Authorization: Bearer $AURORA_API_TOKEN" -H "Content-Type: application/json" \
  -d '{"ids":["<task-id>"]}' http://<host>:8787/api/downloads/pause   # resume / remove likewise
curl http://<host>:8787/healthz
```

| Method & path | Body | Returns |
| --- | --- | --- |
| `GET /api/downloads` | — | `{ tasks, counts, baseDir, aria2Ready, aria2Error }` (`?status=` filter) |
| `POST /api/downloads/batch` | `{"text": "..."}` or `{"links": [...]}` / `{"items": [...]}` | `{ added, duplicates, netdisk, errors, results, tasks }` |
| `POST /api/downloads/add` | same as batch | batch result plus `task` when exactly one task was created |
| `POST /api/downloads/pause` / `resume` / `remove` | `{"id": "..."}` or `{"ids": [...]}` | `{ ok, task? }` or `{ ok, count, results }` |
| `GET /healthz` | — | `{ ok, service, aria2Ready, tasks, active, uptime }` |

Response notes / 返回说明: `results[].status` is `added`, `duplicate`, `netdisk` or `error`; `errors[]` lists failed lines; `netdisk[]` holds `{provider, name, url, code}` for 百度网盘 / 夸克网盘 shares. 网盘条目只识别不入队。

## MCP support / MCP 支持

`deploy/mcp_server.py` is a zero-dependency MCP server over stdio (Python 3.10+). Tools: `add_downloads`, `list_downloads`, `pause_download`, `resume_download`, `remove_download`, `get_status`. Copy `deploy/mcp.example.json` into your MCP client config and set `AURORA_API_URL` + `AURORA_API_TOKEN`:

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

Example prompt / 示例指令: “把这三个磁力链接加到 Aurora 下载队列” → the model calls `add_downloads` and reports the queued tasks / 模型调用 `add_downloads` 并返回入队结果。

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
