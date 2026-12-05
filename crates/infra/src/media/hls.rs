//! HLS playlist parsing (RFC 8216): master playlists (variants, audio renditions) and media
//! playlists (segments, init map, byte ranges, encryption, end marker).

use url::Url;

use super::Part;

#[derive(Debug, Clone, PartialEq)]
pub enum Playlist {
    Master(Master),
    Media(MediaPlaylist),
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Master {
    pub variants: Vec<Variant>,
    pub audio: Vec<Rendition>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Variant {
    pub uri: Url,
    pub bandwidth: u64,
    pub resolution: Option<(u32, u32)>,
    pub frame_rate: Option<f32>,
    pub codecs: Option<String>,
    /// `GROUP-ID` of the audio renditions this variant plays with.
    pub audio_group: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rendition {
    pub group: String,
    /// `None` means the audio is muxed into the variant streams.
    pub uri: Option<Url>,
    pub name: String,
    pub default: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaPlaylist {
    pub init: Option<Part>,
    pub segments: Vec<Part>,
    /// Any `EXT-X-KEY` with a method other than `NONE`.
    pub encrypted: bool,
    /// `EXT-X-ENDLIST` or `EXT-X-PLAYLIST-TYPE:VOD`: not a live stream.
    pub ended: bool,
    /// Sum of `EXTINF` durations in seconds.
    pub duration: f64,
}

impl MediaPlaylist {
    /// fMP4 (CMAF) segments concatenate into an MP4; otherwise they are MPEG-TS.
    pub fn is_fmp4(&self) -> bool {
        self.init.is_some()
            || self.segments.first().is_some_and(|part| {
                matches!(super::url_extension(&part.url).as_str(), "m4s" | "mp4")
            })
    }
}

pub fn parse(text: &str, base: &Url) -> Result<Playlist, String> {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return Err("not an M3U8 playlist".into());
    }
    if text.contains("#EXT-X-STREAM-INF") {
        parse_master(lines, base).map(Playlist::Master)
    } else {
        parse_media(lines, base).map(Playlist::Media)
    }
}

fn parse_master<'a>(lines: impl Iterator<Item = &'a str>, base: &Url) -> Result<Master, String> {
    let mut master = Master::default();
    let mut pending: Option<Vec<(String, String)>> = None;
    for line in lines {
        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            pending = Some(attributes(rest));
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MEDIA:") {
            let attrs = attributes(rest);
            if value(&attrs, "TYPE") != Some("AUDIO") {
                continue;
            }
            master.audio.push(Rendition {
                group: value(&attrs, "GROUP-ID").unwrap_or_default().to_string(),
                uri: value(&attrs, "URI")
                    .map(|uri| join(base, uri))
                    .transpose()?,
                name: value(&attrs, "NAME").unwrap_or_default().to_string(),
                default: value(&attrs, "DEFAULT") == Some("YES"),
            });
        } else if !line.starts_with('#')
            && let Some(attrs) = pending.take()
        {
            master.variants.push(Variant {
                uri: join(base, line)?,
                bandwidth: value(&attrs, "BANDWIDTH")
                    .and_then(|bandwidth| bandwidth.parse().ok())
                    .unwrap_or(0),
                resolution: value(&attrs, "RESOLUTION").and_then(|resolution| {
                    let (width, height) = resolution.split_once('x')?;
                    Some((width.parse().ok()?, height.parse().ok()?))
                }),
                frame_rate: value(&attrs, "FRAME-RATE").and_then(|rate| rate.parse().ok()),
                codecs: value(&attrs, "CODECS").map(str::to_string),
                audio_group: value(&attrs, "AUDIO").map(str::to_string),
            });
        }
    }
    if master.variants.is_empty() {
        return Err("master playlist without variants".into());
    }
    Ok(master)
}

fn parse_media<'a>(
    lines: impl Iterator<Item = &'a str>,
    base: &Url,
) -> Result<MediaPlaylist, String> {
    let mut playlist = MediaPlaylist::default();
    let mut range: Option<(u64, Option<u64>)> = None;
    let mut next_offset = 0u64;
    let mut last_uri: Option<Url> = None;
    let mut extinf = false;
    for line in lines {
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            extinf = true;
            let seconds = rest.split(',').next().unwrap_or("0");
            playlist.duration += seconds.trim().parse::<f64>().unwrap_or(0.0);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            range = Some(parse_byte_range(rest)?);
        } else if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            let attrs = attributes(rest);
            if value(&attrs, "METHOD").is_some_and(|method| method != "NONE") {
                playlist.encrypted = true;
            }
        } else if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            let attrs = attributes(rest);
            let uri = value(&attrs, "URI").ok_or("EXT-X-MAP without URI")?;
            let range = value(&attrs, "BYTERANGE")
                .map(parse_byte_range)
                .transpose()?
                .map(|(length, offset)| (offset.unwrap_or(0), length));
            playlist.init = Some(Part {
                url: join(base, uri)?,
                range,
            });
        } else if line == "#EXT-X-ENDLIST" || line == "#EXT-X-PLAYLIST-TYPE:VOD" {
            playlist.ended = true;
        } else if !line.starts_with('#') && extinf {
            extinf = false;
            let url = join(base, line)?;
            let part_range = range.take().map(|(length, offset)| {
                // Without an offset the range continues where the previous one of this URI ended.
                let start = offset.unwrap_or(if last_uri.as_ref() == Some(&url) {
                    next_offset
                } else {
                    0
                });
                next_offset = start + length;
                (start, length)
            });
            last_uri = Some(url.clone());
            playlist.segments.push(Part {
                url,
                range: part_range,
            });
        }
    }
    if playlist.segments.is_empty() {
        return Err("media playlist without segments".into());
    }
    Ok(playlist)
}

/// `length[@offset]`
fn parse_byte_range(text: &str) -> Result<(u64, Option<u64>), String> {
    let text = text.trim_matches('"');
    let (length, offset) = match text.split_once('@') {
        Some((length, offset)) => (length, Some(offset)),
        None => (text, None),
    };
    let length = length
        .parse()
        .map_err(|_| format!("invalid byte range: {text}"))?;
    let offset = offset
        .map(str::parse)
        .transpose()
        .map_err(|_| format!("invalid byte range: {text}"))?;
    Ok((length, offset))
}

/// `KEY=VALUE,KEY="quoted, value"` pairs.
fn attributes(text: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        let Some((key, after)) = rest.split_once('=') else {
            break;
        };
        let (value, remaining) = if let Some(quoted) = after.strip_prefix('"') {
            let end = quoted.find('"').unwrap_or(quoted.len());
            let remaining = quoted.get(end + 1..).unwrap_or("");
            (
                &quoted[..end],
                remaining.strip_prefix(',').unwrap_or(remaining),
            )
        } else {
            match after.split_once(',') {
                Some((value, remaining)) => (value, remaining),
                None => (after, ""),
            }
        };
        pairs.push((key.trim().to_ascii_uppercase(), value.to_string()));
        rest = remaining;
    }
    pairs
}

fn value<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| value.as_str())
}

fn join(base: &Url, reference: &str) -> Result<Url, String> {
    base.join(reference)
        .map_err(|error| format!("invalid URI {reference}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://cdn.test/video/master.m3u8?token=1").unwrap()
    }

    #[test]
    fn master_with_variants_and_audio_group() {
        let text = r#"#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aac",NAME="English, main",DEFAULT=YES,URI="audio/en.m3u8"
#EXT-X-STREAM-INF:BANDWIDTH=5000000,RESOLUTION=1920x1080,FRAME-RATE=29.970,CODECS="avc1.640028,mp4a.40.2",AUDIO="aac"
hd/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360
https://other.test/sd.m3u8
"#;
        let Playlist::Master(master) = parse(text, &base()).unwrap() else {
            panic!("expected a master playlist");
        };
        assert_eq!(master.variants.len(), 2);
        let hd = &master.variants[0];
        assert_eq!(hd.uri.as_str(), "https://cdn.test/video/hd/index.m3u8");
        assert_eq!(hd.resolution, Some((1920, 1080)));
        assert_eq!(hd.codecs.as_deref(), Some("avc1.640028,mp4a.40.2"));
        assert_eq!(hd.audio_group.as_deref(), Some("aac"));
        assert_eq!(
            master.variants[1].uri.as_str(),
            "https://other.test/sd.m3u8"
        );
        assert_eq!(master.audio[0].name, "English, main");
        assert!(master.audio[0].default);
        assert_eq!(
            master.audio[0].uri.as_ref().map(Url::as_str),
            Some("https://cdn.test/video/audio/en.m3u8")
        );
    }

    #[test]
    fn media_playlist_segments_map_ranges_and_flags() {
        let text = r#"#EXTM3U
#EXT-X-TARGETDURATION:6
#EXT-X-MAP:URI="init.mp4",BYTERANGE="720@0"
#EXTINF:6.0,
#EXT-X-BYTERANGE:1000@720
all.mp4
#EXTINF:4.5,
#EXT-X-BYTERANGE:500
all.mp4
#EXT-X-ENDLIST
"#;
        let Playlist::Media(media) = parse(text, &base()).unwrap() else {
            panic!("expected a media playlist");
        };
        assert!(media.ended && !media.encrypted && media.is_fmp4());
        assert_eq!(media.init.as_ref().unwrap().range, Some((0, 720)));
        assert_eq!(media.segments[0].range, Some((720, 1000)));
        assert_eq!(
            media.segments[1].range,
            Some((1720, 500)),
            "continues after the previous range"
        );
        assert!((media.duration - 10.5).abs() < f64::EPSILON);
    }

    #[test]
    fn encryption_and_live_are_detected() {
        let text = "#EXTM3U\n#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\n#EXTINF:2,\na.ts\n";
        let Playlist::Media(media) = parse(text, &base()).unwrap() else {
            panic!("expected a media playlist");
        };
        assert!(media.encrypted);
        assert!(!media.ended, "no ENDLIST means live");
        assert!(!media.is_fmp4());
    }

    #[test]
    fn rejects_non_playlists() {
        assert!(parse("<html>", &base()).is_err());
    }
}
