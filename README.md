# Aurora

**极光流媒体工作台** —— 自托管的种子搜索、边下边播与多协议下载中心。

Aurora 把「找资源 → 下载 / 播放」收进一个页面：搜磁力、贴迅雷链接、下 HTTP/FTP 直链、识别百度网盘 / 夸克分享链接，再交给内置播放器边下边播。

## 功能

- **聚合搜索**：按关键词检索公开索引源，按清晰度、做种数、体积、来源筛选排序，自动标出 Best pick。
- **边下边播**：基于 librqbit / 自研流式引擎，点 Play 即可起播并支持拖动进度条。
- **直链下载**：`thunder://` 迅雷链接自动解码，支持 `magnet:`、`http(s)://`、`ftp://`，可暂停、继续、移除，容器重启后自动恢复任务。
- **网盘链接识别**：粘贴百度网盘、夸克网盘分享文本自动提取链接与提取码，一键复制 / 打开网页（不绕过登录或会员解析）。
- **本地媒体库**：记录观看进度，按种子分组，随时续播。
- **网络与隐私**：支持直连、SOCKS5 代理、WireGuard 配置，无遥测、无账号。

## 快速开始（Docker）

```bash
cd deploy
docker compose up -d --build
# 默认监听 http://<host>:8787/
```

或手动构建：

```bash
docker build -f deploy/Dockerfile -t aurora-web:local .
docker run -d --name aurora-web --restart unless-stopped \
  -p 8787:8787 -v /path/to/data:/data aurora-web:local
```

- 数据目录：`/data`（`config/` 设置、`data/` 队列与媒体库、`local/downloads/` 种子下载、`direct/` 直链下载与任务记录）。
- 端口：8787（网关对外，内部后端监听 8788，aria2 RPC 监听 6800 仅本机）。
- 可选环境变量：`TORRENTPLAYER_WEB_TOKEN`（给 `/api` 加访问令牌）、`TORRENTPLAYER_ALLOWED_HOSTS`（额外允许的 Host）。

## 目录结构

| 路径 | 说明 |
| --- | --- |
| `ui/` | Svelte 5 + Vite + TypeScript 前端 |
| `src-tauri/` | Rust Web 后端（axum IPC / SSE / 流媒体代理） |
| `crates/` | 搜索引擎、种子引擎、流式读取、媒体探测、设置与媒体库等子 crate |
| `deploy/` | Dockerfile、compose、入口脚本与下载网关 `gateway.py` |
| `vendor/` | 第三方依赖的本地补丁（librqbit-dht / tracker-comms / tokio-wireguard） |

## 开发

```bash
# 前端
cd ui
npm install
npm run dev      # 开发服务器（/api 与 /stream 代理到 127.0.0.1:8787）
npm test
npm run build

# 后端（需要 Rust 1.90+）
cargo run -p torrentplayer-app
```

## 说明

- 百度网盘、夸克只做链接与提取码识别，不提供绕过登录或会员的解析下载。
- `ed2k://` 暂不支持（aria2 不支持该协议），请改用 magnet 或 http(s) 直链。
- 兼容性说明：内部 crate 名、二进制名、环境变量（`TORRENTPLAYER_*`）与默认安装路径保留旧标识，避免破坏既有部署与数据目录；界面与文案均已更名 Aurora。
- 本项目仅供个人学习与自托管使用，请遵守你所在地区的法律法规。

## License

[MIT](LICENSE) © 2026 lukaiwo
