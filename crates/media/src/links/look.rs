//! What there is behind a link, before downloading it.
use super::site::{Site, check, explain, within};
use super::tools::{LinkTools, Ready, fetch};
use crate::process;
use byfiles_core::{ConvertError, JobCtx, Result};
use serde::Serialize;
use serde_json::Value;
use std::ffi::OsString;

/// Enough for any list someone picks from by hand.
pub(super) const MAX_ITEMS: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub title: String,
    /// A list, even with a single video, as opposed to the link of a video.
    pub list: bool,
    /// There were more than `MAX_ITEMS`.
    pub more: bool,
    pub items: Vec<LinkItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkItem {
    pub url: String,
    /// Position inside a post with several videos, from one.
    pub index: Option<u32>,
    pub title: String,
    pub author: Option<String>,
    /// Seconds.
    pub duration: Option<f64>,
    /// Shorter side of the best picture, as in "1080p". Unknown for the videos of a list.
    pub height: Option<u32>,
    pub thumbnail: Option<String>,
    /// Being broadcast now, or not yet: it cannot be downloaded.
    pub live: bool,
}

pub(super) fn common_args(ready: &Ready) -> Vec<OsString> {
    let mut args: Vec<OsString> =
        ["--ignore-config", "--no-plugin-dirs", "--encoding", "utf-8", "--socket-timeout", "20", "--cache-dir"]
            .map(OsString::from)
            .into();
    args.push(ready.cache.clone().into());
    args.push("--js-runtimes".into());
    let mut deno = OsString::from("deno:");
    deno.push(&ready.deno);
    args.push(deno);
    args
}

pub fn look(tools: &LinkTools, link: &str, ctx: &JobCtx) -> Result<Found> {
    let (site, url) = check(link)?;
    let ready = tools.ready()?;
    let mut args = common_args(&ready);
    // A video opened from a list is that video.
    args.extend(["-J", "--flat-playlist", "--no-playlist", "-I"].map(OsString::from));
    args.extend([format!("1:{}", MAX_ITEMS + 1).into(), "--".into(), url.clone().into()]);
    let mut out = Vec::new();
    let result = process::run(&ready.ytdlp, &args, ctx, &mut |d| out.extend_from_slice(d))?;
    match serde_json::from_slice::<Value>(&out) {
        Ok(json) if json.is_object() => understand(site, &url, &json),
        _ => Err(explain(&result.errors)),
    }
}

fn understand(site: Site, url: &str, json: &Value) -> Result<Found> {
    let title = text(json, "title").unwrap_or_default();
    let Some(entries) = json["entries"].as_array() else {
        let item = item(site, json, url.into(), None);
        return Ok(Found { title: item.title.clone(), list: false, more: false, items: vec![item] });
    };
    let mut items = Vec::new();
    // Deleted and private videos of a list come empty.
    for (i, entry) in entries.iter().enumerate().filter(|(_, e)| e.is_object()) {
        if json["_type"] == "playlist" && entry["_type"] == "url" {
            let removed = matches!(entry["title"].as_str(), Some("[Private video]" | "[Deleted video]"));
            // Only what the sites themselves would be asked for.
            if let Some((_, link)) = entry["url"].as_str().filter(|_| !removed).and_then(|u| check(u).ok()) {
                items.push(item(site, entry, link, None));
            }
        } else {
            let index = entry["playlist_index"].as_u64().map_or(i + 1, |n| n as usize);
            items.push(item(site, entry, url.into(), Some(index as u32)));
        }
    }
    let more = items.len() > MAX_ITEMS;
    items.truncate(MAX_ITEMS);
    if items.is_empty() {
        return Err(ConvertError::Link("linkNoVideo", "the list is empty".into()));
    }
    Ok(Found { title, list: true, more, items })
}

fn item(site: Site, json: &Value, url: String, index: Option<u32>) -> LinkItem {
    let sides = |v: &Value| Some(v["width"].as_u64()?.min(v["height"].as_u64()?) as u32);
    let formats = json["formats"].as_array().map(Vec::as_slice).unwrap_or_default();
    let id = text(json, "id").unwrap_or_default();
    let simple = !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b));
    let thumbnail = match site {
        // Small, and always there.
        Site::YouTube if simple => Some(format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg")),
        _ => text(json, "thumbnail")
            .or_else(|| text(json["thumbnails"].as_array()?.iter().rev().find(|t| t["url"].is_string())?, "url")),
    };
    LinkItem {
        title: text(json, "title").unwrap_or_else(|| if id.is_empty() { "video".into() } else { id }),
        author: text(json, "channel").or_else(|| text(json, "uploader")),
        duration: json["duration"].as_f64().filter(|d| *d > 0.0),
        height: formats.iter().filter_map(sides).max().or_else(|| sides(json)),
        live: matches!(json["live_status"].as_str(), Some("is_live" | "is_upcoming" | "post_live")),
        thumbnail,
        url,
        index,
    }
}

pub(super) fn text(json: &Value, key: &str) -> Option<String> {
    let text = json[key].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    (!text.is_empty()).then_some(text)
}

/// The picture of a video. The address came from the site, so only its own servers are asked.
pub fn thumbnail(url: &str, ctx: &JobCtx) -> Result<Vec<u8>> {
    const SERVERS: [&str; 7] = [
        "ytimg.com",
        "tiktokcdn.com",
        "tiktokcdn-us.com",
        "tiktokcdn-eu.com",
        "tiktokv.com",
        "cdninstagram.com",
        "fbcdn.net",
    ];
    let parsed = url::Url::parse(url).ok().filter(|u| u.scheme() == "https");
    let host = parsed.as_ref().and_then(|u| u.host_str()).unwrap_or_default();
    if !SERVERS.iter().any(|s| within(host, s)) {
        return Err(ConvertError::Unsupported("picture from another site".into()));
    }
    let mut data = Vec::new();
    fetch(url, ctx, 6 << 20, &mut |d| {
        data.extend_from_slice(d);
        Ok(())
    })?;
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_video() {
        let json = json!({"_type": "video", "id": "aqz-KE-bpKQ", "title": "Big  Buck\nBunny", "channel": "Blender",
            "duration": 635, "live_status": "not_live", "height": 2160,
            "formats": [{"height": null, "width": null}, {"width": 3840, "height": 2160}, {"width": 640, "height": 360}]});
        let found = understand(Site::YouTube, "https://youtu.be/aqz-KE-bpKQ", &json).unwrap();
        assert!(!found.list && !found.more);
        let v = &found.items[0];
        assert_eq!((v.title.as_str(), v.author.as_deref()), ("Big Buck Bunny", Some("Blender")));
        assert_eq!((v.duration, v.height, v.live, v.index), (Some(635.0), Some(2160), false, None));
        assert_eq!(v.thumbnail.as_deref(), Some("https://i.ytimg.com/vi/aqz-KE-bpKQ/mqdefault.jpg"));
    }

    #[test]
    fn lists_and_posts_with_several() {
        let entry = |id: &str, url: &str| json!({"_type": "url", "id": id, "title": id, "url": url});
        let mut entries = vec![
            entry("a", "https://www.youtube.com/watch?v=a"),
            json!(null),
            entry("[Private video]", "https://www.youtube.com/watch?v=b"),
            entry("evil", "https://evil.net/"),
        ];
        let list = json!({"_type": "playlist", "title": "Mi lista", "entries": entries});
        let found = understand(Site::YouTube, "https://www.youtube.com/playlist?list=x", &list).unwrap();
        assert_eq!((found.title.as_str(), found.list, found.items.len()), ("Mi lista", true, 1));
        entries.extend((0..MAX_ITEMS).map(|i| entry(&format!("v{i}"), "https://www.youtube.com/watch?v=c")));
        let list = json!({"_type": "playlist", "entries": entries});
        let found = understand(Site::YouTube, "https://www.youtube.com/playlist?list=x", &list).unwrap();
        assert!(found.more && found.items.len() == MAX_ITEMS);

        let video = |n: u32| {
            json!({"id": n.to_string(), "title": "Video by nasa", "playlist_index": n, "url": "https://x.cdninstagram.com/v.mp4",
            "thumbnail": "https://x.cdninstagram.com/v.jpg", "width": 720, "height": 1280})
        };
        let post = json!({"_type": "playlist", "title": "Post by nasa", "entries": [video(1), video(3)]});
        let found = understand(Site::Instagram, "https://www.instagram.com/p/x/", &post).unwrap();
        let seen: Vec<_> = found.items.iter().map(|v| (v.index, v.height, v.url.as_str())).collect();
        let url = "https://www.instagram.com/p/x/";
        assert_eq!(seen, [(Some(1), Some(720), url), (Some(3), Some(720), url)]);
        let empty = json!({"_type": "playlist", "entries": []});
        assert_eq!(understand(Site::TikTok, url, &empty).unwrap_err().code(), "linkNoVideo");
    }

    #[test]
    fn pictures_only_from_their_servers() {
        for url in
            ["http://i.ytimg.com/a.jpg", "https://evil.net/i.ytimg.com", "https://notytimg.com/a", "file:///c:/a"]
        {
            assert_eq!(thumbnail(url, &JobCtx::silent()).unwrap_err().code(), "unsupported", "{url}");
        }
    }
}
