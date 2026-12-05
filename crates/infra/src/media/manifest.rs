//! Turns an HLS or DASH manifest the browser saw into a quality list.

use std::collections::HashMap;

use async_trait::async_trait;
use hizir_core::{
    domain::{
        ChoiceKind, Header, MediaChoice, MediaError, MediaKind, MediaOption, MediaPlan, MediaQuery,
        MediaStream, ResolvedMedia,
    },
    ports::MediaResolver,
};
use tokio::task::JoinSet;
use url::Url;

use super::{
    codec_names, combined_extension, dash, dash_stream_url, estimate_size, fetch_text, hls,
    hls_stream_url, media_error, quality_label, url_extension,
};
use crate::HttpFetcher;

#[derive(Debug, Clone)]
pub struct ManifestResolver {
    http: HttpFetcher,
}

impl ManifestResolver {
    pub fn new(http: HttpFetcher) -> Self {
        Self { http }
    }

    async fn hls(&self, query: &MediaQuery) -> Result<Vec<MediaOption>, MediaError> {
        let text = fetch_text(&self.http, &query.url, &query.headers)
            .await
            .map_err(media_error)?;
        match hls::parse(&text, &query.url).map_err(MediaError::Unsupported)? {
            hls::Playlist::Media(media) => {
                check_playlist(&media)?;
                let stream = HlsStream::new(&query.url, &media);
                let plan = stream.single_plan(&query.headers)?;
                Ok(vec![MediaOption {
                    choice: choice(
                        "hls-0",
                        ChoiceKind::Video,
                        plan.output_extension.to_uppercase(),
                        None,
                        None,
                    ),
                    plan,
                }])
            }
            hls::Playlist::Master(master) => self.hls_master(master, &query.headers).await,
        }
    }

    #[allow(clippy::too_many_lines)] // one pass over variants, renditions and their playlists
    async fn hls_master(
        &self,
        master: hls::Master,
        headers: &[Header],
    ) -> Result<Vec<MediaOption>, MediaError> {
        let mut variants = master.variants;
        variants.sort_by_key(|variant| std::cmp::Reverse(variant.bandwidth));
        // One entry per height (the best bitrate of it); variants without one stay apart.
        let mut seen = Vec::new();
        variants.retain(|variant| match variant.resolution {
            Some((_, height)) if seen.contains(&height) => false,
            Some((_, height)) => {
                seen.push(height);
                true
            }
            None => true,
        });

        // Every playlist (variants and the audio renditions they use) is read once, concurrently.
        let audio: HashMap<&str, &hls::Rendition> = master
            .audio
            .iter()
            .filter(|rendition| rendition.uri.is_some())
            .fold(HashMap::new(), |mut groups, rendition| {
                let entry = groups.entry(rendition.group.as_str()).or_insert(rendition);
                if rendition.default && !entry.default {
                    *entry = rendition;
                }
                groups
            });
        let mut urls: Vec<Url> = variants.iter().map(|variant| variant.uri.clone()).collect();
        urls.extend(audio.values().filter_map(|rendition| rendition.uri.clone()));
        let playlists = self.media_playlists(urls, headers).await;

        let mut options = Vec::new();
        let mut live = false;
        let mut encrypted = false;
        let mut usable = |url: &Url| match playlists.get(url) {
            Some(Ok(media)) if media.encrypted => {
                encrypted = true;
                None
            }
            Some(Ok(media)) if !media.ended => {
                live = true;
                None
            }
            Some(Ok(media)) => Some(HlsStream::new(url, media)),
            _ => None,
        };
        let audio_streams: HashMap<&str, (HlsStream, &hls::Rendition)> = audio
            .iter()
            .filter_map(|(group, rendition)| {
                let stream = usable(rendition.uri.as_ref()?)?;
                Some((*group, (stream, *rendition)))
            })
            .collect();
        for (index, variant) in variants.iter().enumerate() {
            let Some(video) = usable(&variant.uri) else {
                continue;
            };
            let separate_audio = variant
                .audio_group
                .as_deref()
                .and_then(|group| audio_streams.get(group));
            let plan = match separate_audio {
                Some((audio, _)) => MediaPlan {
                    output_extension: combined_extension(video.extension, audio.extension)
                        .replace("mkv", "mp4"),
                    streams: vec![video.stream(headers)?, audio.stream(headers)?],
                    mux: true,
                },
                None => video.single_plan(headers)?,
            };
            let height = variant.resolution.map(|(_, height)| height);
            let label = format!(
                "{} {}",
                quality_label(height, variant.frame_rate.map(f64::from), variant.bandwidth),
                plan.output_extension.to_uppercase()
            );
            options.push(MediaOption {
                choice: choice(
                    &format!("hls-{index}"),
                    ChoiceKind::Video,
                    label,
                    variant
                        .codecs
                        .as_deref()
                        .and_then(|codecs| codec_names(codecs.split(','))),
                    estimate_size(variant.bandwidth, video.duration),
                ),
                plan,
            });
        }
        if let Some((audio, rendition)) = audio_streams.values().next() {
            let plan = audio.single_plan(headers)?;
            let label = [
                rendition.name.as_str(),
                &plan.output_extension.to_uppercase(),
            ]
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
            options.push(MediaOption {
                choice: choice("hls-audio", ChoiceKind::Audio, label, None, None),
                plan,
            });
        }
        if options.is_empty() {
            return Err(if live {
                MediaError::Live
            } else if encrypted {
                MediaError::Encrypted
            } else {
                MediaError::Unsupported("no playable variant".into())
            });
        }
        Ok(options)
    }

    async fn media_playlists(
        &self,
        urls: Vec<Url>,
        headers: &[Header],
    ) -> HashMap<Url, Result<hls::MediaPlaylist, MediaError>> {
        let mut tasks = JoinSet::new();
        for url in urls {
            let http = self.http.clone();
            let headers = headers.to_vec();
            tasks.spawn(async move {
                let result = match fetch_text(&http, &url, &headers).await {
                    Ok(text) => match hls::parse(&text, &url) {
                        Ok(hls::Playlist::Media(media)) => Ok(media),
                        Ok(hls::Playlist::Master(_)) => {
                            Err(MediaError::Unsupported("nested master playlist".into()))
                        }
                        Err(error) => Err(MediaError::Unsupported(error)),
                    },
                    Err(error) => Err(media_error(error)),
                };
                (url, result)
            });
        }
        let mut playlists = HashMap::new();
        while let Some(joined) = tasks.join_next().await {
            if let Ok((url, result)) = joined {
                playlists.insert(url, result);
            }
        }
        playlists
    }

    #[allow(clippy::too_many_lines)] // video list, audio pairing and the audio-only entry
    async fn dash(&self, query: &MediaQuery) -> Result<Vec<MediaOption>, MediaError> {
        let text = fetch_text(&self.http, &query.url, &query.headers)
            .await
            .map_err(media_error)?;
        let manifest = dash::parse(&text, &query.url).map_err(MediaError::Unsupported)?;
        if manifest.live {
            return Err(MediaError::Live);
        }
        let usable = |track| {
            manifest
                .representations
                .iter()
                .filter(move |rep| rep.track == track && !rep.protected)
        };
        let mut videos: Vec<&dash::Representation> = usable(dash::Track::Video).collect();
        let audios: Vec<&dash::Representation> = usable(dash::Track::Audio).collect();
        if videos.is_empty() && audios.is_empty() {
            return Err(
                if manifest.representations.iter().any(|rep| rep.protected) {
                    MediaError::Encrypted
                } else {
                    MediaError::Unsupported("no playable representation".into())
                },
            );
        }
        // Best first; MP4 before WebM at the same height for compatibility; one per height.
        videos.sort_by_key(|rep| {
            (
                std::cmp::Reverse(rep.height.unwrap_or(0)),
                rep.extension() == "webm",
                std::cmp::Reverse(rep.bandwidth),
            )
        });
        videos.dedup_by_key(|rep| rep.height);
        let best_audio = |preferred: &str| {
            audios
                .iter()
                .copied()
                .max_by_key(|rep| (rep.extension() == preferred, rep.bandwidth))
        };

        let mut options = Vec::new();
        for (index, video) in videos.iter().enumerate() {
            let audio = best_audio(if video.extension() == "webm" {
                "webm"
            } else {
                "m4a"
            });
            let mut streams = vec![dash_stream(&query.url, video, &query.headers)?];
            let (output_extension, bandwidth, codecs) = match audio {
                Some(audio) => {
                    streams.push(dash_stream(&query.url, audio, &query.headers)?);
                    (
                        combined_extension(video.extension(), audio.extension()),
                        video.bandwidth + audio.bandwidth,
                        [video.codecs.as_deref(), audio.codecs.as_deref()],
                    )
                }
                None => (
                    video.extension(),
                    video.bandwidth,
                    [video.codecs.as_deref(), None],
                ),
            };
            let label = format!(
                "{} {}",
                quality_label(
                    video.height,
                    video.frame_rate.map(f64::from),
                    video.bandwidth
                ),
                output_extension.to_uppercase()
            );
            options.push(MediaOption {
                choice: choice(
                    &format!("dash-{index}"),
                    ChoiceKind::Video,
                    label,
                    codec_names(codecs.into_iter().flatten().flat_map(|c| c.split(','))),
                    estimate_size(bandwidth, manifest.duration),
                ),
                plan: MediaPlan {
                    mux: streams.len() > 1,
                    streams,
                    output_extension: output_extension.to_string(),
                },
            });
        }
        if let Some(audio) = best_audio("m4a") {
            options.push(MediaOption {
                choice: choice(
                    "dash-audio",
                    ChoiceKind::Audio,
                    format!(
                        "{} kbps {}",
                        audio.bandwidth / 1000,
                        audio.extension().to_uppercase()
                    ),
                    audio
                        .codecs
                        .as_deref()
                        .and_then(|codecs| codec_names(codecs.split(','))),
                    estimate_size(audio.bandwidth, manifest.duration),
                ),
                plan: MediaPlan {
                    streams: vec![dash_stream(&query.url, audio, &query.headers)?],
                    output_extension: audio.extension().to_string(),
                    mux: false,
                },
            });
        }
        Ok(options)
    }
}

#[async_trait]
impl MediaResolver for ManifestResolver {
    fn supports(&self, kind: MediaKind) -> bool {
        matches!(kind, MediaKind::Hls | MediaKind::Dash)
    }

    async fn resolve(&self, query: &MediaQuery) -> Result<ResolvedMedia, MediaError> {
        let options = match query.kind {
            MediaKind::Hls => self.hls(query).await?,
            MediaKind::Dash => self.dash(query).await?,
            kind => return Err(MediaError::Unsupported(format!("{kind:?}"))),
        };
        Ok(ResolvedMedia {
            title: query
                .title
                .clone()
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| title_from_url(&query.url)),
            options,
        })
    }
}

fn check_playlist(media: &hls::MediaPlaylist) -> Result<(), MediaError> {
    if media.encrypted {
        Err(MediaError::Encrypted)
    } else if !media.ended {
        Err(MediaError::Live)
    } else {
        Ok(())
    }
}

/// A usable HLS media playlist.
struct HlsStream {
    url: Url,
    /// `mp4`/`m4a` for fMP4, `aac` for packed audio, otherwise `ts`.
    extension: &'static str,
    duration: f64,
}

impl HlsStream {
    fn new(url: &Url, media: &hls::MediaPlaylist) -> Self {
        let first = media
            .segments
            .first()
            .map(|part| url_extension(&part.url))
            .unwrap_or_default();
        let audio_only = matches!(first.as_str(), "aac" | "m4a");
        let extension = match (media.is_fmp4() || first == "m4a", audio_only) {
            (true, true) => "m4a",
            (true, false) => "mp4",
            (false, true) => "aac",
            (false, false) => "ts",
        };
        Self {
            url: url.clone(),
            extension,
            duration: media.duration,
        }
    }

    fn stream(&self, headers: &[Header]) -> Result<MediaStream, MediaError> {
        Ok(MediaStream {
            url: hls_stream_url(&self.url)
                .ok_or_else(|| MediaError::Unsupported(self.url.to_string()))?,
            headers: headers.to_vec(),
            extension: self.extension.to_string(),
        })
    }

    /// MPEG-TS and packed audio are remuxed into MP4/M4A; fMP4 is already one.
    fn single_plan(&self, headers: &[Header]) -> Result<MediaPlan, MediaError> {
        let (output, mux) = match self.extension {
            "ts" => ("mp4", true),
            "aac" => ("m4a", true),
            other => (other, false),
        };
        Ok(MediaPlan {
            streams: vec![self.stream(headers)?],
            output_extension: output.to_string(),
            mux,
        })
    }
}

fn dash_stream(
    manifest: &Url,
    rep: &dash::Representation,
    headers: &[Header],
) -> Result<MediaStream, MediaError> {
    let url = match rep.single_file() {
        Some(url) => Some(url.clone()),
        None => dash_stream_url(manifest, &rep.id),
    };
    Ok(MediaStream {
        url: url.ok_or_else(|| MediaError::Unsupported(manifest.to_string()))?,
        headers: headers.to_vec(),
        extension: rep.extension().to_string(),
    })
}

fn choice(
    id: &str,
    kind: ChoiceKind,
    label: String,
    detail: Option<String>,
    size: Option<u64>,
) -> MediaChoice {
    MediaChoice {
        id: id.to_string(),
        kind,
        label,
        detail,
        size,
        available: true,
        note: None,
    }
}

fn title_from_url(url: &Url) -> String {
    let name = url
        .path_segments()
        .and_then(|mut segments| segments.rfind(|segment| !segment.is_empty()))
        .unwrap_or("video");
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    match stem {
        "" | "index" | "master" | "playlist" | "manifest" => "video".to_string(),
        stem => stem.to_string(),
    }
}
