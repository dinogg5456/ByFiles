use super::args::Args;
use super::options::Settings;
use super::probe::{Probe, Stream};

/// Codecs each container takes as they are.
fn fits(to: &str, codec: &str) -> bool {
    match to {
        "mp3" => codec == "mp3",
        "aac" => codec == "aac",
        "flac" => codec == "flac",
        "ogg" => matches!(codec, "vorbis" | "opus"),
        "wav" => matches!(codec, "pcm_u8" | "pcm_s16le" | "pcm_s24le" | "pcm_s32le" | "pcm_f32le"),
        _ => false,
    }
}

/// Extracts or converts the main audio track.
pub fn build(args: &mut Args, probe: &Probe, track: &Stream, to: &str, s: &Settings, copy: bool) {
    args.map(track);
    let cover = probe.cover().filter(|_| !s.strip && matches!(to, "mp3" | "aac" | "flac"));
    if let Some(cover) = cover {
        args.map(cover).add("-c:v copy -disposition:v:0 attached_pic");
    }
    let lossless = matches!(to, "wav" | "flac");
    let same_rate = s.bitrate.is_none() || lossless;
    if copy && same_rate && !s.is_trimmed() && fits(to, &track.codec) {
        args.add("-c:a copy");
    } else {
        if let Some(filter) = s.trim_filter(true) {
            args.add("-filter:a").push(filter);
        }
        encoder(args, "a", to, track, s.bitrate);
    }
    args.metadata(s.strip);
    // Ogg keeps its tags in the track; the other containers only read the global ones.
    if !s.strip && probe.format.tags.is_empty() && !track.tags.is_empty() && to != "ogg" {
        args.add("-map_metadata").push(format!("0:s:{}", track.index));
    }
    args.add(match to {
        "mp3" => "-id3v2_version 3 -f mp3",
        "aac" => "-movflags +faststart -f ipod",
        "flac" => "-f flac",
        "wav" => "-rf64 auto -f wav",
        _ => "-f ogg",
    });
}

/// `spec` is the output stream specifier, such as "a:1".
pub fn encoder(args: &mut Args, spec: &str, to: &str, track: &Stream, bitrate: Option<u32>) {
    let rate = track.sample_rate();
    let channels = track.channels.max(1);
    let codec = |args: &mut Args, name: &str| {
        args.push(format!("-c:{spec}")).push(name);
    };
    let kbps = |args: &mut Args, default: u32, max: u32| {
        let value = bitrate.unwrap_or(default).min(max);
        args.push(format!("-b:{spec}")).push(format!("{value}k"));
    };
    match to {
        "mp3" => {
            codec(args, "libmp3lame");
            kbps(args, if channels == 1 { 128 } else { 192 }, 320);
            if channels > 2 {
                args.push(format!("-ac:{spec}")).push("2");
            }
            if rate > 48_000 {
                args.push(format!("-ar:{spec}")).push("48000");
            }
        }
        "ogg" => {
            codec(args, "libvorbis");
            // Vorbis refuses bitrates outside the range of each rate and channel count.
            let wanted = bitrate.unwrap_or(96 * channels);
            let value = wanted.clamp(48 * channels, 200 * channels);
            args.push(format!("-b:{spec}")).push(format!("{value}k"));
            match rate {
                48_001.. => args.push(format!("-ar:{spec}")).push("48000"),
                ..32_000 => args.push(format!("-ar:{spec}")).push("44100"),
                _ => args,
            };
        }
        "opus" => {
            codec(args, "libopus");
            kbps(args, 64 * channels, 256 * channels.min(2));
            // libopus rejects the "side" 5.1 layout that AC-3 and DTS use.
            args.push(format!("-filter:{spec}"));
            args.push("aformat=channel_layouts=mono|stereo|5.1|7.1");
        }
        "wav" | "flac" => {
            let deep = track.bits() > 16;
            let format = match (to, track.codec.as_str(), deep) {
                ("wav", "pcm_f32le" | "pcm_f64le" | "pcm_f32be", _) => "pcm_f32le",
                ("wav", _, true) => "pcm_s24le",
                ("wav", _, false) => "pcm_s16le",
                _ => "flac",
            };
            codec(args, format);
            if to == "flac" {
                let sample = if deep { "s32" } else { "s16" };
                args.push(format!("-sample_fmt:{spec}")).push(sample);
            }
        }
        _ => {
            codec(args, "aac");
            kbps(args, if channels > 2 { 384 } else { 96 * channels }, 512);
            if rate > 48_000 {
                args.push(format!("-ar:{spec}")).push("48000");
            }
        }
    }
}
