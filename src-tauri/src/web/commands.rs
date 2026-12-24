// SPDX-License-Identifier: MIT OR Apache-2.0

//! The command dispatch table: maps the IPC command names the UI already uses to the same
//! Rust functions Tauri registered, with JSON arguments decoded the way Tauri decoded them.
//!
//! Argument names are the camelCase spellings the frontend sends (Tauri converted them to
//! snake_case); each helper below reads one field with a clear error when it is missing or
//! wrong-typed. The three commands with a `Channel<T>` parameter lift the browser's
//! `__channel` id into the channel and publish messages on the SSE bus.

use std::sync::Arc;

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::error::{ErrorKind, IpcError};
use crate::tauri::{self, AppHandle, Channel};

use super::channel_id;

type CmdResult = Result<Value, IpcError>;

/// Decodes one argument from the call's JSON object.
fn arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<T, IpcError> {
    let value = args
        .get(name)
        .ok_or_else(|| IpcError::invalid(format!("Missing argument `{name}`.")))?;
    serde_json::from_value(value.clone())
        .map_err(|error| IpcError::invalid(format!("Invalid argument `{name}`: {error}")))
}

/// Like [`arg`], but an absent or null field becomes `None`.
fn opt_arg<T: DeserializeOwned>(args: &Value, name: &str) -> Result<Option<T>, IpcError> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| IpcError::invalid(format!("Invalid argument `{name}`: {error}"))),
    }
}

/// `LinkUse` has no `Deserialize`; it is returned from the typed command, not decoded.
fn json<T: serde::Serialize>(value: T) -> CmdResult {
    serde_json::to_value(value)
        .map_err(|error| IpcError::internal(&format!("could not serialize the result: {error}")))
}

/// Runs `command` with JSON `args` (and raw `bytes` for byte commands).
pub async fn dispatch(command: &str, args: Value, bytes: Vec<u8>) -> CmdResult {
    match command {
        // --- torrents and playback -------------------------------------------------------
        "app_info" => json(crate::commands::app_info()),
        "add_torrent_link" => {
            let link: String = arg(&args, "link")?;
            json(crate::commands::add_torrent_link(
                tauri::state(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                link,
            ).await?)
        }
        "add_torrent_file" => {
            json(crate::commands::add_torrent_file(
                tauri::state(),
                tauri::state(),
                tauri::state(),
                bytes,
            ).await?)
        }
        "start_stream" => {
            let torrent_id: usize = arg(&args, "torrentId")?;
            let file_index: usize = arg(&args, "fileIndex")?;
            json(crate::commands::start_stream(
                AppHandle::new(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                torrent_id,
                file_index,
            ).await?)
        }
        "report_playback" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            let position_secs: f64 = arg(&args, "positionSecs")?;
            let duration_secs: Option<f64> = opt_arg(&args, "durationSecs")?;
            crate::commands::report_playback(
                AppHandle::new(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                stream_id,
                position_secs,
                duration_secs,
            ).await?;
            Ok(Value::Null)
        }
        "record_player_metric" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            let kind = arg(&args, "kind")?;
            let millis: f64 = arg(&args, "millis")?;
            crate::commands::record_player_metric(tauri::state(), stream_id, kind, millis).await?;
            Ok(Value::Null)
        }
        "stream_stats" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            json(crate::commands::stream_stats(tauri::state(), stream_id).await?)
        }
        "stop_stream" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            crate::commands::stop_stream(
                AppHandle::new(),
                tauri::state(),
                tauri::state(),
                stream_id,
            ).await?;
            Ok(Value::Null)
        }
        "dev_autoplay" => json(crate::commands::dev_autoplay(tauri::state()).await?),
        "link_use" => json(crate::commands::link_use(tauri::state())),

        // --- streams: audio, conversion, subtitles, previews ----------------------------
        "stream_audio" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            json(crate::audio::stream_audio(tauri::state(), stream_id).await?)
        }
        "convert_audio" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            let start: f64 = arg(&args, "start")?;
            json(crate::convert::convert_audio(tauri::state(), stream_id, start).await?)
        }
        "stream_subtitles" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            json(crate::subtitles::stream_subtitles(tauri::state(), stream_id).await?)
        }
        "load_subtitles" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            let file_index: usize = arg(&args, "fileIndex")?;
            json(crate::subtitles::load_subtitles(tauri::state(), stream_id, file_index).await?)
        }
        "parse_subtitles" => json(crate::subtitles::parse_subtitles(bytes).await?),

        // --- search, details, prefetch, thumbnails, preload -----------------------------
        "search_torrents" => {
            let query: String = arg(&args, "query")?;
            let categories: Option<Vec<u32>> = opt_arg(&args, "categories")?;
            json(crate::search::search_torrents(
                tauri::state(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                query,
                categories,
            ).await?)
        }
        "search_torrents_progressive" => {
            let query: String = arg(&args, "query")?;
            let categories: Option<Vec<u32>> = opt_arg(&args, "categories")?;
            let channel: Channel<crate::search::SearchProgressDto> =
                Channel::with_id(channel_id_or_err(&args, "onProgress")?);
            json(crate::search::search_torrents_progressive(
                AppHandle::new(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                query,
                categories,
                channel,
            ).await?)
        }
        "cancel_search" => {
            crate::search::cancel_search(tauri::state());
            Ok(Value::Null)
        }
        "prefetch_torrents" => {
            let results = arg(&args, "results")?;
            let channel: Channel<crate::prefetch::PrefetchedDto> =
                Channel::with_id(channel_id_or_err(&args, "onReady")?);
            crate::prefetch::prefetch_torrents(
                tauri::state(),
                tauri::state(),
                tauri::state(),
                tauri::state(),
                results,
                channel,
            ).await?;
            Ok(Value::Null)
        }
        "fetch_thumbnails" => {
            let results = arg(&args, "results")?;
            let channel: Channel<crate::thumbnails::ThumbnailDto> =
                Channel::with_id(channel_id_or_err(&args, "onReady")?);
            crate::thumbnails::fetch_thumbnails(
                tauri::state(),
                tauri::state(),
                tauri::state(),
                results,
                channel,
            ).await?;
            Ok(Value::Null)
        }
        "preview_frame" => json(crate::thumbnails::preview_frame(tauri::state(), tauri::state()).await?),
        "preload_status" => json(crate::preload::preload_status(tauri::state())),
        "torrent_details" => {
            let info_hash: Option<String> = opt_arg(&args, "infoHash")?;
            let magnet: Option<String> = opt_arg(&args, "magnet")?;
            let download: Option<String> = opt_arg(&args, "download")?;
            let load: bool = arg(&args, "load")?;
            json(crate::details::torrent_details(
                tauri::state(),
                tauri::state(),
                info_hash,
                magnet,
                download,
                load,
            ).await?)
        }
        "open_link" => {
            let link: String = arg(&args, "link")?;
            crate::details::open_link(link)?;
            Ok(Value::Null)
        }

        // --- file explorer previews ------------------------------------------------------
        "preview_file" => {
            let torrent_id: usize = arg(&args, "torrentId")?;
            let file_index: usize = arg(&args, "fileIndex")?;
            json(crate::preview::preview_file(tauri::state(), tauri::state(), torrent_id, file_index).await?)
        }
        "stop_preview" => {
            crate::preview::stop_preview(tauri::state(), tauri::state());
            Ok(Value::Null)
        }

        // --- queue and background downloads ---------------------------------------------
        "load_queue" => json(crate::queue::load_queue(tauri::state()).await?),
        "save_queue" => {
            let queue = arg(&args, "queue")?;
            crate::queue::save_queue(tauri::state(), tauri::state(), queue).await?;
            Ok(Value::Null)
        }
        "preload_next" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            let next = arg(&args, "next")?;
            crate::queue::preload_next(tauri::state(), tauri::state(), stream_id, next).await?;
            Ok(Value::Null)
        }
        "queue_readiness" => {
            let items = arg(&args, "items")?;
            json(crate::queue::queue_readiness(tauri::state(), items).await?)
        }
        "queue_downloads" => json(crate::downloads::queue_downloads(tauri::state())),
        "file_save_status" => {
            let torrent_id: usize = arg(&args, "torrentId")?;
            let file_index: usize = arg(&args, "fileIndex")?;
            json(crate::downloads::file_save_status(tauri::state(), torrent_id, file_index).await?)
        }

        // --- library ---------------------------------------------------------------------
        "library_items" => json(crate::library::library_items(tauri::state()).await?),
        "remove_library_torrent" => {
            let info_hash: String = arg(&args, "infoHash")?;
            crate::library::remove_library_torrent(AppHandle::new(), tauri::state(), info_hash).await?;
            Ok(Value::Null)
        }

        // --- settings --------------------------------------------------------------------
        "get_settings" => json(crate::settings::get_settings(tauri::state())),
        "update_settings" => {
            let patch = arg(&args, "patch")?;
            json(crate::settings::update_settings(AppHandle::new(), tauri::state(), patch).await?)
        }
        "set_secret" => {
            let key = arg(&args, "key")?;
            let value: String = arg(&args, "value")?;
            json(crate::settings::set_secret(AppHandle::new(), tauri::state(), key, value).await?)
        }
        "clear_secret" => {
            let key = arg(&args, "key")?;
            json(crate::settings::clear_secret(AppHandle::new(), tauri::state(), key).await?)
        }
        "secret_status" => json(crate::settings::secret_status(tauri::state()).await?),
        "cache_usage" => json(crate::settings::cache_usage(AppHandle::new(), tauri::state()).await?),
        "clear_cache" => json(crate::settings::clear_cache(AppHandle::new()).await?),
        "choose_download_dir" => {
            let folder: Option<String> = opt_arg(&args, "folder")?;
            json(crate::settings::choose_download_dir(AppHandle::new(), tauri::state(), folder).await?)
        }

        // --- media tools -----------------------------------------------------------------
        "seek_thumbnail" => {
            let stream_id: u64 = arg(&args, "streamId")?;
            let position_secs: f64 = arg(&args, "positionSecs")?;
            let duration_secs: f64 = arg(&args, "durationSecs")?;
            json(crate::media::seek_thumbnail(
                tauri::state(),
                tauri::state(),
                tauri::state(),
                stream_id,
                position_secs,
                duration_secs,
            ).await?)
        }
        "media_tools" => json(crate::media::media_tools(tauri::state(), tauri::state()).await?),
        "choose_ffmpeg_dir" => {
            let folder: Option<String> = opt_arg(&args, "folder")?;
            json(crate::media::choose_ffmpeg_dir(
                AppHandle::new(),
                tauri::state(),
                tauri::state(),
                folder,
            ).await?)
        }

        // --- network ---------------------------------------------------------------------
        "public_ip" => json(crate::network::public_ip(tauri::state())),
        "network_status" => json(crate::network::network_status(tauri::state())),
        "recheck_network" => json(crate::network::recheck_network(tauri::state()).await?),
        "validate_wireguard_config" => {
            let text: String = arg(&args, "text")?;
            json(crate::network::validate_wireguard_config(text)?)
        }
        "import_wireguard_config" => {
            let text: String = arg(&args, "text")?;
            let name: Option<String> = opt_arg(&args, "name")?;
            json(crate::network::import_wireguard_config(AppHandle::new(), tauri::state(), text, name).await?)
        }
        "check_connection" => json(crate::network::check_connection(AppHandle::new(), tauri::state()).await?),

        other => Err(IpcError::new(
            ErrorKind::NotFound,
            format!("Unknown command `{other}`."),
        )),
    }
}

/// The channel id for one of the three channel-carrying commands.
fn channel_id_or_err(args: &Value, field: &str) -> Result<String, IpcError> {
    channel_id(args).ok_or_else(|| {
        IpcError::invalid(format!(
            "Missing `__channel` for the `onReady`/`onProgress` callback of `{field}`."
        ))
    })
}

/// Keeps the `Arc` import for tests that run multiple dispatches in parallel.
#[allow(dead_code)]
fn _assert_send_sync() {
    fn assert<T: Send + Sync>() {}
    assert::<Arc<()>>();
}
