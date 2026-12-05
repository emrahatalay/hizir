//! MPEG-DASH manifest parsing: representations of the first period with their init segment
//! and media segments (`SegmentTemplate` with `$Number$`/`$Time$` and `SegmentTimeline`,
//! `SegmentList`, or a single `BaseURL` file).

use std::fmt::Write;

use roxmltree::{Document, Node};
use url::Url;

use super::Part;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Track {
    Video,
    Audio,
    Other,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Manifest {
    /// `type="dynamic"`: a live stream.
    pub live: bool,
    /// Seconds.
    pub duration: f64,
    pub representations: Vec<Representation>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Representation {
    pub id: String,
    pub track: Track,
    pub mime: String,
    pub codecs: Option<String>,
    pub bandwidth: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub frame_rate: Option<f32>,
    /// `ContentProtection` (DRM) on the representation or its adaptation set.
    pub protected: bool,
    pub init: Option<Part>,
    pub segments: Vec<Part>,
}

impl Representation {
    /// Extension of the concatenated segments.
    pub fn extension(&self) -> &'static str {
        match (self.track, self.mime.as_str()) {
            (_, mime) if mime.ends_with("webm") => "webm",
            (Track::Audio, _) => "m4a",
            _ => "mp4",
        }
    }

    /// One plain file without byte ranges: downloadable as an ordinary URL.
    pub fn single_file(&self) -> Option<&Url> {
        match (&self.init, self.segments.as_slice()) {
            (None, [part]) if part.range.is_none() => Some(&part.url),
            _ => None,
        }
    }
}

/// Upper bound on generated segments, against absurd durations in hostile manifests.
const MAX_SEGMENTS: usize = 100_000;

pub fn parse(text: &str, base: &Url) -> Result<Manifest, String> {
    let document = Document::parse(text).map_err(|error| format!("invalid MPD: {error}"))?;
    let mpd = document.root_element();
    if mpd.tag_name().name() != "MPD" {
        return Err("not an MPD manifest".into());
    }
    let live = mpd.attribute("type") == Some("dynamic");
    let base = base_url(mpd, base)?;
    let period = child(mpd, "Period").ok_or("MPD without Period")?;
    let duration = period
        .attribute("duration")
        .or_else(|| mpd.attribute("mediaPresentationDuration"))
        .and_then(parse_duration)
        .unwrap_or(0.0);
    if live {
        // Live streams are rejected; their segment lists are not worth expanding.
        return Ok(Manifest {
            live,
            duration,
            representations: Vec::new(),
        });
    }
    let period_base = base_url(period, &base)?;

    let mut representations = Vec::new();
    for set in children(period, "AdaptationSet") {
        let set_base = base_url(set, &period_base)?;
        let set_protected = child(set, "ContentProtection").is_some();
        for node in children(set, "Representation") {
            let rep_base = base_url(node, &set_base)?;
            let attr = |name: &str| node.attribute(name).or_else(|| set.attribute(name));
            let mime = attr("mimeType").unwrap_or_default().to_string();
            let content_type = set.attribute("contentType").unwrap_or_default();
            let track = if mime.starts_with("video") || content_type == "video" {
                Track::Video
            } else if mime.starts_with("audio") || content_type == "audio" {
                Track::Audio
            } else {
                Track::Other
            };
            let id = node.attribute("id").unwrap_or_default().to_string();
            let bandwidth = node
                .attribute("bandwidth")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let context = Context {
                id: &id,
                bandwidth,
                base: &rep_base,
                duration,
            };
            let (init, segments) = segments(node, set, period, &context)?;
            representations.push(Representation {
                track,
                mime,
                codecs: attr("codecs").map(str::to_string),
                bandwidth,
                width: attr("width").and_then(|value| value.parse().ok()),
                height: attr("height").and_then(|value| value.parse().ok()),
                frame_rate: attr("frameRate").and_then(parse_frame_rate),
                protected: set_protected || child(node, "ContentProtection").is_some(),
                init,
                segments,
                id,
            });
        }
    }
    if representations.is_empty() {
        return Err("MPD without representations".into());
    }
    Ok(Manifest {
        live,
        duration,
        representations,
    })
}

struct Context<'a> {
    id: &'a str,
    bandwidth: u64,
    base: &'a Url,
    duration: f64,
}

type Segments = (Option<Part>, Vec<Part>);

fn segments(node: Node, set: Node, period: Node, context: &Context) -> Result<Segments, String> {
    // The nearest element wins; attributes missing on it are inherited from the outer levels.
    let templates: Vec<Node> = [node, set, period]
        .into_iter()
        .filter_map(|level| child(level, "SegmentTemplate"))
        .collect();
    if !templates.is_empty() {
        return template(&templates, context);
    }
    if let Some(list) = [node, set, period]
        .into_iter()
        .find_map(|level| child(level, "SegmentList"))
    {
        return segment_list(list, context.base);
    }
    // `SegmentBase` or nothing: one file whose init range is part of it.
    Ok((
        None,
        vec![Part {
            url: context.base.clone(),
            range: None,
        }],
    ))
}

fn template(levels: &[Node], context: &Context) -> Result<Segments, String> {
    let attr = |name: &str| levels.iter().find_map(|level| level.attribute(name));
    let number = |name: &str, default: u64| {
        attr(name)
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(default)
    };
    let timescale = number("timescale", 1).max(1);
    let start_number = number("startNumber", 1);
    let media = attr("media").ok_or("SegmentTemplate without media")?;
    let init = attr("initialization")
        .map(|pattern| {
            let path = expand(pattern, context, start_number, 0);
            join(context.base, &path).map(|url| Part { url, range: None })
        })
        .transpose()?;

    let mut segments = Vec::new();
    let mut push = |number: u64, time: u64| -> Result<(), String> {
        if segments.len() >= MAX_SEGMENTS {
            return Err("too many segments".into());
        }
        let path = expand(media, context, number, time);
        segments.push(Part {
            url: join(context.base, &path)?,
            range: None,
        });
        Ok(())
    };
    let timeline = levels
        .iter()
        .find_map(|level| child(*level, "SegmentTimeline"));
    if let Some(timeline) = timeline {
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let period_end = (context.duration * timescale as f64) as u64;
        let mut time = 0u64;
        let mut number = start_number;
        let entries: Vec<Node> = children(timeline, "S").collect();
        for (index, entry) in entries.iter().enumerate() {
            let value = |name: &str| {
                entry
                    .attribute(name)
                    .and_then(|value| value.parse::<i64>().ok())
            };
            if let Some(start) = value("t") {
                time = u64::try_from(start).unwrap_or(0);
            }
            let length = value("d")
                .and_then(|d| u64::try_from(d).ok())
                .filter(|d| *d > 0);
            let Some(length) = length else {
                return Err("SegmentTimeline entry without duration".into());
            };
            let repeat = value("r").unwrap_or(0);
            let count = if repeat < 0 {
                // Repeat until the next entry's start or the end of the period.
                let end = entries
                    .get(index + 1)
                    .and_then(|next| next.attribute("t"))
                    .and_then(|t| t.parse::<u64>().ok())
                    .unwrap_or(period_end);
                end.saturating_sub(time).div_ceil(length)
            } else {
                u64::try_from(repeat).unwrap_or(0) + 1
            };
            for _ in 0..count {
                push(number, time)?;
                time += length;
                number += 1;
            }
        }
    } else {
        let length = number("duration", 0);
        if length == 0 {
            return Err("SegmentTemplate without duration or timeline".into());
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            clippy::cast_precision_loss
        )]
        let total = (context.duration * timescale as f64).ceil() as u64;
        let count = total.div_ceil(length);
        if count == 0 {
            return Err("SegmentTemplate without a period duration".into());
        }
        for index in 0..count {
            push(start_number + index, index * length)?;
        }
    }
    Ok((init, segments))
}

fn segment_list(list: Node, base: &Url) -> Result<Segments, String> {
    let init = child(list, "Initialization")
        .map(|init| {
            let url = match init.attribute("sourceURL") {
                Some(source) => join(base, source)?,
                None => base.clone(),
            };
            let range = init.attribute("range").map(parse_range).transpose()?;
            Ok::<_, String>(Part { url, range })
        })
        .transpose()?;
    let segments = children(list, "SegmentURL")
        .map(|segment| {
            let url = match segment.attribute("media") {
                Some(media) => join(base, media)?,
                None => base.clone(),
            };
            let range = segment
                .attribute("mediaRange")
                .map(parse_range)
                .transpose()?;
            Ok(Part { url, range })
        })
        .collect::<Result<Vec<_>, String>>()?;
    if segments.is_empty() {
        return Err("SegmentList without segments".into());
    }
    Ok((init, segments))
}

/// Substitutes `$RepresentationID$`, `$Bandwidth$`, `$Number$`, `$Time$` (with optional
/// `%0Nd` width) and `$$`.
fn expand(pattern: &str, context: &Context, number: u64, time: u64) -> String {
    let mut output = String::with_capacity(pattern.len() + 16);
    let mut rest = pattern;
    while let Some(start) = rest.find('$') {
        output.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('$') else {
            output.push_str(&rest[start..]);
            return output;
        };
        let token = &after[..end];
        let (name, width) = match token.split_once('%') {
            Some((name, format)) => (
                name,
                format
                    .trim_start_matches('0')
                    .trim_end_matches('d')
                    .parse::<usize>()
                    .unwrap_or(0),
            ),
            None => (token, 0),
        };
        match name {
            "" => output.push('$'),
            "RepresentationID" => output.push_str(context.id),
            "Bandwidth" => write!(output, "{:0width$}", context.bandwidth).unwrap_or_default(),
            "Number" => write!(output, "{number:0width$}").unwrap_or_default(),
            "Time" => write!(output, "{time:0width$}").unwrap_or_default(),
            _ => {
                output.push('$');
                output.push_str(token);
                output.push('$');
            }
        }
        rest = &after[end + 1..];
    }
    output.push_str(rest);
    output
}

/// `start-end` (inclusive) → `(offset, length)`.
fn parse_range(text: &str) -> Result<(u64, u64), String> {
    let invalid = || format!("invalid range: {text}");
    let (start, end) = text.split_once('-').ok_or_else(invalid)?;
    let start: u64 = start.trim().parse().map_err(|_| invalid())?;
    let end: u64 = end.trim().parse().map_err(|_| invalid())?;
    if end < start {
        return Err(invalid());
    }
    Ok((start, end - start + 1))
}

/// ISO 8601 duration such as `PT1H2M3.5S` or `P1DT2H` → seconds.
pub fn parse_duration(text: &str) -> Option<f64> {
    let rest = text.strip_prefix('P')?;
    let mut seconds = 0.0;
    let mut in_time = false;
    let mut number = String::new();
    for character in rest.chars() {
        match character {
            'T' => in_time = true,
            '0'..='9' | '.' => number.push(character),
            unit => {
                let value: f64 = number.parse().ok()?;
                number.clear();
                seconds += value
                    * match (unit, in_time) {
                        ('Y', false) => 365.0 * 86_400.0,
                        ('M', false) => 30.0 * 86_400.0,
                        ('W', false) => 7.0 * 86_400.0,
                        ('D', false) => 86_400.0,
                        ('H', true) => 3_600.0,
                        ('M', true) => 60.0,
                        ('S', true) => 1.0,
                        _ => return None,
                    };
            }
        }
    }
    number.is_empty().then_some(seconds)
}

fn parse_frame_rate(text: &str) -> Option<f32> {
    match text.split_once('/') {
        Some((numerator, denominator)) => {
            let denominator: f32 = denominator.parse().ok()?;
            (denominator > 0.0).then(|| numerator.parse::<f32>().ok().map(|n| n / denominator))?
        }
        None => text.parse().ok(),
    }
}

fn base_url(node: Node, parent: &Url) -> Result<Url, String> {
    match child(node, "BaseURL").and_then(|base| base.text()) {
        Some(text) => join(parent, text.trim()),
        None => Ok(parent.clone()),
    }
}

fn child<'a, 'input>(node: Node<'a, 'input>, name: &str) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|child| child.is_element() && child.tag_name().name() == name)
}

fn children<'a, 'input: 'a>(
    node: Node<'a, 'input>,
    name: &'a str,
) -> impl Iterator<Item = Node<'a, 'input>> + 'a {
    node.children()
        .filter(move |child| child.is_element() && child.tag_name().name() == name)
}

fn join(base: &Url, reference: &str) -> Result<Url, String> {
    base.join(reference)
        .map_err(|error| format!("invalid URL {reference}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Url {
        Url::parse("https://cdn.test/movie/manifest.mpd").unwrap()
    }

    #[test]
    fn template_with_number_and_inherited_attributes() {
        let text = r#"<?xml version="1.0"?>
<MPD xmlns="urn:mpeg:dash:schema:mpd:2011" type="static" mediaPresentationDuration="PT10S">
  <Period>
    <AdaptationSet mimeType="video/mp4" codecs="avc1.64001f">
      <SegmentTemplate timescale="1000" duration="4000" startNumber="1"
          initialization="$RepresentationID$/init.mp4" media="$RepresentationID$/seg-$Number%03d$.m4s"/>
      <Representation id="720p" bandwidth="3000000" width="1280" height="720" frameRate="30000/1001"/>
    </AdaptationSet>
    <AdaptationSet mimeType="audio/mp4" lang="en">
      <ContentProtection schemeIdUri="urn:uuid:edef8ba9-79d6-4ace-a3c8-27dcd51d21ed"/>
      <Representation id="a" bandwidth="128000" codecs="mp4a.40.2">
        <SegmentTemplate duration="5" media="a/$Number$.m4s"/>
      </Representation>
    </AdaptationSet>
  </Period>
</MPD>"#;
        let manifest = parse(text, &base()).unwrap();
        assert!(!manifest.live);
        let video = &manifest.representations[0];
        assert_eq!(video.track, Track::Video);
        assert_eq!(video.height, Some(720));
        assert!((video.frame_rate.unwrap() - 29.97).abs() < 0.01);
        assert_eq!(video.extension(), "mp4");
        assert_eq!(
            video.init.as_ref().unwrap().url.as_str(),
            "https://cdn.test/movie/720p/init.mp4"
        );
        let urls: Vec<&str> = video
            .segments
            .iter()
            .map(|part| part.url.as_str())
            .collect();
        assert_eq!(
            urls,
            [
                "https://cdn.test/movie/720p/seg-001.m4s",
                "https://cdn.test/movie/720p/seg-002.m4s",
                "https://cdn.test/movie/720p/seg-003.m4s",
            ]
        );
        let audio = &manifest.representations[1];
        assert!(audio.protected);
        assert_eq!(audio.extension(), "m4a");
        assert_eq!(audio.segments.len(), 2);
    }

    #[test]
    fn timeline_with_repeats_and_time() {
        let text = r#"<MPD type="static" mediaPresentationDuration="PT8S"><Period>
  <AdaptationSet contentType="video" mimeType="video/mp4">
    <Representation id="v" bandwidth="1">
      <SegmentTemplate timescale="10" media="t/$Time$.m4s" initialization="i.mp4">
        <SegmentTimeline><S t="0" d="20" r="2"/><S d="10" r="-1"/></SegmentTimeline>
      </SegmentTemplate>
    </Representation>
  </AdaptationSet></Period></MPD>"#;
        let manifest = parse(text, &base()).unwrap();
        let names: Vec<&str> = manifest.representations[0]
            .segments
            .iter()
            .map(|part| part.url.path().rsplit('/').next().unwrap())
            .collect();
        assert_eq!(names, ["0.m4s", "20.m4s", "40.m4s", "60.m4s", "70.m4s"]);
    }

    #[test]
    fn segment_list_and_single_file() {
        let text = r#"<MPD mediaPresentationDuration="PT4S"><Period><BaseURL>media/</BaseURL>
  <AdaptationSet mimeType="video/mp4">
    <Representation id="list" bandwidth="1">
      <BaseURL>v.mp4</BaseURL>
      <SegmentList><Initialization range="0-99"/>
        <SegmentURL mediaRange="100-199"/><SegmentURL mediaRange="200-299"/></SegmentList>
    </Representation>
  </AdaptationSet>
  <AdaptationSet mimeType="audio/webm">
    <Representation id="single" bandwidth="1"><BaseURL>a.webm</BaseURL>
      <SegmentBase><Initialization range="0-10"/></SegmentBase></Representation>
  </AdaptationSet></Period></MPD>"#;
        let manifest = parse(text, &base()).unwrap();
        let list = &manifest.representations[0];
        assert_eq!(list.init.as_ref().unwrap().range, Some((0, 100)));
        assert_eq!(list.segments[1].range, Some((200, 100)));
        assert_eq!(
            list.segments[1].url.as_str(),
            "https://cdn.test/movie/media/v.mp4"
        );
        let single = &manifest.representations[1];
        assert_eq!(single.extension(), "webm");
        assert_eq!(
            single.single_file().map(Url::as_str),
            Some("https://cdn.test/movie/media/a.webm")
        );
    }

    #[test]
    fn live_and_durations() {
        let text = r#"<MPD type="dynamic"><Period><AdaptationSet mimeType="video/mp4">
          <Representation id="v" bandwidth="1"><SegmentTemplate media="$Number$.m4s" duration="2"/></Representation>
        </AdaptationSet></Period></MPD>"#;
        assert!(parse(text, &base()).unwrap().live);
        assert_eq!(parse_duration("PT1H2M3.5S"), Some(3723.5));
        assert_eq!(parse_duration("P1DT1S"), Some(86_401.0));
        assert_eq!(parse_duration("1H"), None);
    }
}
