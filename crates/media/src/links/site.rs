//! Which links are accepted, and what the errors of yt-dlp mean.
use byfiles_core::{ConvertError, Result};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    YouTube,
    TikTok,
    Instagram,
}

/// The link, clean and always https, if it is from one of the sites.
pub fn check(link: &str) -> Result<(Site, String)> {
    let refuse = || ConvertError::Link("linkSite", "not a YouTube, TikTok or Instagram link".into());
    let link = link.trim();
    let full = if link.contains("://") { link.to_string() } else { format!("https://{link}") };
    let mut url = Url::parse(&full).map_err(|_| refuse())?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.port().is_some() {
        return Err(refuse());
    }
    let host = url.host_str().unwrap_or_default().trim_end_matches('.').to_string();
    let site = [
        ("youtube.com", Site::YouTube),
        ("youtu.be", Site::YouTube),
        ("youtube-nocookie.com", Site::YouTube),
        ("tiktok.com", Site::TikTok),
        ("instagram.com", Site::Instagram),
    ]
    .into_iter()
    .find(|(name, _)| within(&host, name))
    .ok_or_else(refuse)?
    .1;
    url.set_scheme("https").map_err(|_| refuse())?;
    Ok((site, url.into()))
}

pub fn within(host: &str, domain: &str) -> bool {
    host.strip_suffix(domain).is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
}

/// yt-dlp explains itself in sentences for people who use a terminal.
pub fn explain(errors: &[String]) -> ConvertError {
    let last = errors.iter().rev().find(|l| l.starts_with("ERROR")).or(errors.last());
    let detail = last.map(|l| l.trim_start_matches("ERROR:").trim().to_string()).unwrap_or_default();
    let text = detail.to_lowercase().replace('’', "'");
    let any = |words: &[&str]| words.iter().any(|w| text.contains(w));
    let code = if any(&["getaddrinfo", "failed to resolve", "timed out", "unable to connect", "network is unreachable"])
        || any(&["connection refused", "connection reset", "connection aborted", "internet connection"])
    {
        "offline"
    } else if any(&["drm"]) {
        "linkProtected"
    } else if any(&["not a bot", "error 429", "too many requests", "rate-limit", "rate limit", "is blocked"]) {
        "linkBlocked"
    } else if any(&[
        "no video in this post",
        "unsupported url",
        "no video formats",
        "requested format is not available",
    ]) {
        "linkNoVideo"
    } else if any(&["private", "log in", "login", "logged-in", "sign in", "cookies", "members", "confirm your age"]) {
        "linkLogin"
    } else if any(&[
        "unavailable",
        "not available",
        "removed",
        "does not exist",
        "error 404",
        "terminated",
        "incomplete",
    ]) {
        "linkGone"
    } else {
        "linkChanged"
    };
    ConvertError::Link(code, detail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_the_three_sites() {
        for (link, site) in [
            (" https://www.youtube.com/watch?v=aqz-KE-bpKQ ", Site::YouTube),
            ("youtu.be/aqz-KE-bpKQ", Site::YouTube),
            ("http://vm.tiktok.com/ZM1/", Site::TikTok),
            ("https://www.instagram.com/reel/Chunk8-jurw/", Site::Instagram),
        ] {
            let (found, clean) = check(link).unwrap();
            assert_eq!(found, site);
            assert!(clean.starts_with("https://"));
        }
        for link in [
            "",
            "hola",
            "https://example.com/youtube.com",
            "https://notyoutube.com/watch?v=1",
            "https://youtube.com.evil.net/",
            "https://youtube.com@evil.net/",
            "file:///C:/Windows/youtube.com",
            "https://127.0.0.1/",
            "--exec calc",
        ] {
            assert_eq!(check(link).unwrap_err().code(), "linkSite", "{link}");
        }
    }

    #[test]
    fn understands_real_errors() {
        for (line, code) in [
            ("ERROR: [youtube] aaaaaaaaaaa: This video is unavailable", "linkGone"),
            ("ERROR: [youtube] x: Sign in to confirm you’re not a bot. Use --cookies", "linkBlocked"),
            ("ERROR: [youtube] x: Private video. Sign in if you've been granted access", "linkLogin"),
            (
                "ERROR: [Instagram] C0: Instagram sent an empty media response. Check if this post is accessible in your browser without being logged-in.",
                "linkLogin",
            ),
            ("ERROR: [Instagram] C0: There is no video in this post", "linkNoVideo"),
            ("ERROR: [TikTok] 111: Your IP address is blocked from accessing this post", "linkBlocked"),
            (
                "ERROR: [generic] v: Unable to download webpage: Failed to resolve 'x' ([Errno 11001] getaddrinfo failed)",
                "offline",
            ),
            ("ERROR: [TikTok] 1: Unable to extract universal data for rehydration; please report", "linkChanged"),
            ("ERROR: unable to download video data: HTTP Error 403: Forbidden", "linkChanged"),
        ] {
            assert_eq!(explain(&["WARNING: x".into(), line.into()]).code(), code, "{line}");
        }
    }
}
