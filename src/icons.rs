//! Finds the icon of a website for a web clip and turns it into the PNG the payload needs.
//!
//! iOS shows a white tile for a web clip without an icon, and the browser cannot read foreign icons (CORS), so
//! the service fetches them. Addresses in the local network are allowed on purpose: that is where the services
//! of a self-hosted instance live. Nothing but a newly encoded image ever leaves this module.

use std::{io::Cursor, time::Duration};

use axum::{Json, extract::State};
use base64::{Engine, engine::general_purpose::STANDARD};
use html5gum::{DefaultEmitter, Token, Tokenizer};
use image::{
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, Rgba32FImage, RgbaImage,
    imageops::{self, FilterType},
};
use openidconnect::reqwest::{Client, redirect};
use serde::{Deserialize, Serialize};
use tokio::time::{Instant, timeout_at};
use url::Url;
use utoipa_axum::{router::OpenApiRouter, routes};

use crate::{
    AppState,
    error::ApiError,
    i18n::t,
    payloads::{FieldError, placeholders},
    session::CurrentUser,
};

/// Edge length of the icon on current iPhones (60 pt at 3x). In RGBA that is at most 130 kB, so the PNG
/// always fits the limit of the field.
const EDGE: u32 = 180;
/// From this edge length on an icon looks good enough to stop searching.
const GOOD: u32 = 120;
const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_PIXELS_PER_EDGE: u32 = 2048;
/// Icons tried per source. With all sources and a redirect to another host that makes at most 14 requests.
const PER_SOURCE: usize = 2;
const PER_REQUEST: Duration = Duration::from_secs(5);
const IN_TOTAL: Duration = Duration::from_secs(15);

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(fetch))
}

/// The HTTP client for icons.
#[derive(Clone)]
pub struct Fetcher(Client);

impl Fetcher {
    pub fn new() -> anyhow::Result<Self> {
        let client = Client::builder()
            // Services in a home network often have a certificate of their own CA. No credentials are sent,
            // and a person sees the icon before it is saved.
            .danger_accept_invalid_certs(true)
            .redirect(redirect::Policy::limited(5))
            .referer(false)
            // Some sites turn away clients that send none.
            .user_agent("Mozilla/5.0 (compatible; confetti)")
            .build()?;
        Ok(Self(client))
    }

    /// Loads an address, at most `MAX_BYTES` of it. Any status is an answer; `None` means there was none.
    /// If the body stalls or breaks off, what arrived counts: the links of a page are at its top.
    async fn get(&self, url: Url, deadline: Instant) -> Option<Answer> {
        let until = deadline.min(Instant::now() + PER_REQUEST);
        let mut response = match timeout_at(until, self.0.get(url).send()).await {
            Ok(Ok(response)) => response,
            Ok(Err(e)) => {
                // Without the address: it may carry something secret in its query.
                tracing::debug!(error = %e.without_url(), "icon request failed");
                return None;
            }
            Err(_) => return None,
        };
        let mut body = Vec::new();
        let complete = loop {
            match timeout_at(until, response.chunk()).await {
                Ok(Ok(Some(chunk))) => {
                    let room = MAX_BYTES - body.len();
                    body.extend_from_slice(&chunk[..chunk.len().min(room)]);
                    if chunk.len() > room {
                        break false;
                    }
                }
                Ok(Ok(None)) => break true,
                Ok(Err(_)) | Err(_) => break false,
            }
        };
        Some(Answer {
            url: response.url().clone(),
            ok: response.status().is_success(),
            body,
            complete,
        })
    }
}

struct Answer {
    /// After redirects.
    url: Url,
    ok: bool,
    body: Vec<u8>,
    /// `false` if the answer was cut off, at the limit or by the server.
    complete: bool,
}

#[derive(Debug, Deserialize, utoipa::ToSchema)]
struct IconRequest {
    /// Address of the web clip, with `http://` or `https://`.
    #[serde(default)]
    url: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
struct Icon {
    /// File name, made from the host.
    name: String,
    /// The PNG in Base64.
    data: String,
    /// Where the icon was found. Another host than the requested one can mean that the address leads to a
    /// sign-in page and this is the icon of that page.
    source: String,
    width: u32,
    height: u32,
}

fn invalid(message: &'static str) -> ApiError {
    ApiError::Invalid(vec![FieldError {
        field: "url".into(),
        message: t(message).to_owned(),
    }])
}

/// Fetches the icon of a website as a square PNG of at most 180 × 180 pixels.
///
/// The service looks for a maskable icon in the web app manifest, touch icons, other icons of the manifest and
/// favicons, in this order, and converts what it finds. Addresses in its local network work, and certificates are
/// not checked. `name` and `data` of the answer can be used as they are as the field `icon` of a `web_clip`
/// payload; nothing is saved by this request.
#[utoipa::path(post, path = "/web-clip-icon", tag = "Web clips", request_body = IconRequest, responses(
    (status = 200, description = "The icon", body = Icon),
    (status = 422, description = "No valid address, not reachable, or no usable icon there",
        body = crate::error::ErrorBody)
))]
async fn fetch(
    _: CurrentUser,
    State(state): State<AppState>,
    Json(input): Json<IconRequest>,
) -> Result<Json<Icon>, ApiError> {
    let text = input.url.trim();
    if !placeholders(text).is_empty() {
        return Err(invalid(
            "The address contains a placeholder. Choose an icon as a file instead.",
        ));
    }
    let mut url = Url::parse(text)
        .ok()
        .filter(is_http)
        .ok_or_else(|| invalid("Full address with http:// or https:// expected."))?;
    // Certificates are not checked, so credentials in the address must not go out.
    let _ = url.set_username("");
    let _ = url.set_password(None);

    let found = find(&state.icons, url.clone()).await?;
    let png = to_png(found.image)?;
    Ok(Json(Icon {
        name: format!("{}.png", url.host_str().unwrap_or("icon")),
        data: STANDARD.encode(&png.bytes),
        source: found.source.into(),
        width: png.edge,
        height: png.edge,
    }))
}

fn is_http(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.host_str().is_some()
}

struct Found {
    image: DynamicImage,
    /// Without transparent pixels.
    opaque: bool,
    source: Url,
}

impl Found {
    fn short_edge(&self) -> u32 {
        self.image.width().min(self.image.height())
    }

    /// Large enough and roughly square.
    fn is_good(&self) -> bool {
        let long = self.image.width().max(self.image.height());
        self.short_edge() >= GOOD && long * 4 <= self.short_edge() * 5
    }
}

/// Goes through the sources from best to worst and takes the first good icon, otherwise the largest one.
async fn find(fetcher: &Fetcher, url: Url) -> Result<Found, ApiError> {
    let deadline = Instant::now() + IN_TOTAL;
    let page = fetcher
        .get(url.clone(), deadline)
        .await
        .ok_or_else(|| invalid("The service cannot reach this address."))?;
    // An error page may show the icon of a proxy; the fixed paths are still worth a try then.
    let links = if page.ok {
        Links::read(&page)
    } else {
        Links::default()
    };

    // Fixed paths on the host that answered and, after a redirect, on the one that was asked for.
    let mut roots = vec![page.url];
    if roots[0].origin() != url.origin() {
        roots.push(url);
    }
    let fixed = |path: &str| roots.iter().filter_map(|r| r.join(path).ok()).collect();

    let manifest = match links.manifest {
        Some(manifest) => fetcher.get(manifest, deadline).await,
        None => None,
    };
    let manifest = manifest
        .filter(|m| m.ok)
        .map(|m| manifest_icons(&m))
        .unwrap_or_default();

    // Since version 17.2 Safari asks for an opaque maskable icon and treats the touch icon as a fallback. Apple
    // documents that for macOS only; on the Home Screen of iOS web apps appear to follow the same order.
    let mut best = None;
    for (source, only_opaque) in [
        (manifest.maskable, true),
        (links.touch, false),
        (fixed("/apple-touch-icon.png"), false),
        (manifest.any, false),
        (links.icons, false),
        (fixed("/favicon.ico"), false),
    ] {
        if search(fetcher, deadline, source, only_opaque, &mut best).await {
            break;
        }
    }
    best.ok_or_else(nothing)
}

fn nothing() -> ApiError {
    invalid(
        "No usable icon found at this address. PNG, ICO, JPEG, WebP and GIF work, SVG does not.",
    )
}

/// Tries the icons of one source and keeps the best so far. `true` if it is good enough to stop;
/// with `only_opaque` a transparent one is not.
async fn search(
    fetcher: &Fetcher,
    deadline: Instant,
    urls: Vec<Url>,
    only_opaque: bool,
    best: &mut Option<Found>,
) -> bool {
    for url in urls.into_iter().take(PER_SOURCE) {
        let Some(answer) = fetcher.get(url, deadline).await else {
            continue;
        };
        if !answer.ok || !answer.complete {
            continue;
        }
        let decoded = tokio::task::spawn_blocking(move || {
            let image = decode(&answer.body)?;
            let opaque = is_opaque(&image);
            Some((image, opaque))
        });
        let Ok(Some((image, opaque))) = decoded.await else {
            continue;
        };
        let found = Found {
            image,
            opaque,
            source: answer.url,
        };
        if found.is_good() && (found.opaque || !only_opaque) {
            *best = Some(found);
            return true;
        }
        if best
            .as_ref()
            .is_none_or(|b| found.short_edge() > b.short_edge())
        {
            *best = Some(found);
        }
    }
    false
}

/// What the page says about its icons, the most promising first.
#[derive(Debug, Default)]
struct Links {
    touch: Vec<Url>,
    icons: Vec<Url>,
    manifest: Option<Url>,
}

impl Links {
    fn read(page: &Answer) -> Self {
        let html = String::from_utf8_lossy(&page.body);
        let mut base = None;
        let mut touch = Vec::new();
        let mut icons = Vec::new();
        let mut manifest = None;

        // Without this the text of a script would be read as tags.
        let mut emitter = DefaultEmitter::default();
        emitter.naively_switch_states(true);
        for Ok(token) in Tokenizer::new_with_emitter(&*html, emitter) {
            let Token::StartTag(tag) = token else {
                continue;
            };
            let attribute = |name: &str| {
                tag.attributes
                    .get(name.as_bytes())
                    .map(|v| String::from_utf8_lossy(v).trim().to_owned())
            };
            let Some(href) = attribute("href").filter(|h| !h.is_empty()) else {
                continue;
            };
            match &**tag.name {
                b"base" if base.is_none() => base = page.url.join(&href).ok(),
                b"link" => {
                    let rel = attribute("rel").unwrap_or_default().to_ascii_lowercase();
                    let has = |word| rel.split_ascii_whitespace().any(|r| r == word);
                    let size = declared_size(&attribute("sizes").unwrap_or_default());
                    if has("apple-touch-icon") || has("apple-touch-icon-precomposed") {
                        // Without a size a touch icon is usually the one large version.
                        touch.push((size.unwrap_or(EDGE), href));
                    } else if has("manifest") {
                        manifest.get_or_insert(href);
                    } else if has("icon") && !is_svg(&href, attribute("type").as_deref()) {
                        icons.push((size.unwrap_or(0), href));
                    }
                }
                _ => {}
            }
        }
        // `<base>` also counts for links before it.
        let base = base.unwrap_or_else(|| page.url.clone());
        Self {
            touch: ranked(touch, &base),
            icons: ranked(icons, &base),
            manifest: manifest.and_then(|m| base.join(&m).ok()).filter(is_http),
        }
    }
}

/// The largest edge length in a `sizes` attribute such as `16x16 32x32`.
fn declared_size(sizes: &str) -> Option<u32> {
    sizes
        .split_ascii_whitespace()
        .filter_map(|s| s.split(['x', 'X']).next()?.parse().ok())
        .max()
}

fn is_svg(address: &str, content_type: Option<&str>) -> bool {
    let path = address.split(['?', '#']).next().unwrap_or_default();
    content_type.is_some_and(|c| c.starts_with("image/svg"))
        || path.to_ascii_lowercase().ends_with(".svg")
}

/// Resolves the addresses and sorts them: the smallest that is large enough first, then the rest from large
/// to small.
fn ranked(mut icons: Vec<(u32, String)>, base: &Url) -> Vec<Url> {
    icons.sort_by_key(|(size, _)| match *size {
        s if s >= EDGE => (0, s),
        s => (1, EDGE - s),
    });
    let mut urls: Vec<Url> = Vec::new();
    for (_, address) in icons {
        if let Ok(url) = base.join(&address)
            && is_http(&url)
            && !urls.contains(&url)
        {
            urls.push(url);
        }
    }
    urls
}

/// The icons of a web app manifest, the most promising first.
#[derive(Debug, Default)]
struct ManifestIcons {
    /// Made to be cut to shape by the system: full-bleed, with a wide margin.
    maskable: Vec<Url>,
    any: Vec<Url>,
}

fn manifest_icons(manifest: &Answer) -> ManifestIcons {
    #[derive(Deserialize)]
    struct Manifest {
        #[serde(default)]
        icons: Vec<serde_json::Value>,
    }
    let Ok(Manifest { icons }) = serde_json::from_slice(&manifest.body) else {
        return ManifestIcons::default();
    };
    let mut maskable = Vec::new();
    let mut any = Vec::new();
    for icon in &icons {
        let text = |key: &str| icon.get(key).and_then(serde_json::Value::as_str);
        let Some(src) = text("src").filter(|src| !is_svg(src, text("type"))) else {
            continue;
        };
        let size = declared_size(text("sizes").unwrap_or_default()).unwrap_or(0);
        // A monochrome icon is only a mask.
        let purpose = text("purpose").unwrap_or("any").to_ascii_lowercase();
        let has = |word| purpose.split_ascii_whitespace().any(|p| p == word);
        if has("maskable") {
            maskable.push((size, src.to_owned()));
        }
        // Also those for both purposes: a transparent one is not good enough as a maskable icon.
        if has("any") {
            any.push((size, src.to_owned()));
        }
    }
    ManifestIcons {
        maskable: ranked(maskable, &manifest.url),
        any: ranked(any, &manifest.url),
    }
}

/// Decodes an image by its content; status, type and file name of real icons are often wrong.
fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_PIXELS_PER_EDGE);
    limits.max_image_height = Some(MAX_PIXELS_PER_EDGE);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let decoder = reader.into_decoder().ok()?;
    // Not every decoder applies the limits itself.
    let (width, height) = decoder.dimensions();
    if width.max(height) > MAX_PIXELS_PER_EDGE || width.min(height) == 0 {
        return None;
    }
    DynamicImage::from_decoder(decoder).ok()
}

fn is_opaque(image: &DynamicImage) -> bool {
    !image.color().has_alpha() || image.to_rgba8().pixels().all(|p| p.0[3] == 255)
}

struct Png {
    bytes: Vec<u8>,
    edge: u32,
}

/// Scales down to `EDGE` if larger, and centres what is not square on a transparent square.
fn to_png(image: DynamicImage) -> anyhow::Result<Png> {
    let long = image.width().max(image.height());
    let scaled = if long > EDGE {
        let edge = |e: u32| (e * EDGE / long).max(1);
        shrink(&image, edge(image.width()), edge(image.height()))
    } else {
        image.to_rgba8()
    };
    let edge = long.min(EDGE);
    let square = if scaled.width() == scaled.height() {
        scaled
    } else {
        let mut square = RgbaImage::new(edge, edge);
        let x = (edge - scaled.width()) / 2;
        let y = (edge - scaled.height()) / 2;
        imageops::replace(&mut square, &scaled, x.into(), y.into());
        square
    };
    let mut bytes = Vec::new();
    square.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
    Ok(Png { bytes, edge })
}

/// Scales with premultiplied alpha. Otherwise the invisible colour of transparent pixels, mostly black, would
/// bleed into the edges.
fn shrink(image: &DynamicImage, width: u32, height: u32) -> RgbaImage {
    let mut pixels: Rgba32FImage = image.to_rgba32f();
    for pixel in pixels.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        pixel.0 = [r * a, g * a, b * a, a];
    }
    let mut small = imageops::resize(&pixels, width, height, FilterType::Lanczos3);
    for pixel in small.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        if a > 0.0 {
            pixel.0 = [r / a, g / a, b / a, a].map(|v| v.clamp(0.0, 1.0));
        }
    }
    DynamicImage::ImageRgba32F(small).to_rgba8()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    fn answer(body: &str) -> Answer {
        Answer {
            url: Url::parse("https://example.org/app/index.html").unwrap(),
            ok: true,
            body: body.into(),
            complete: true,
        }
    }

    fn encode(image: RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        match format {
            ImageFormat::Jpeg => DynamicImage::from(image)
                .to_rgb8()
                .write_to(&mut out, format),
            _ => image.write_to(&mut out, format),
        }
        .unwrap();
        out.into_inner()
    }

    fn addresses(urls: &[Url]) -> Vec<&str> {
        urls.iter().map(Url::as_str).collect()
    }

    #[test]
    fn links_of_a_page() {
        let links = Links::read(&answer(
            r#"<script>"<link rel='apple-touch-icon' href='/script.png'>"</script>
               <!-- <link rel="icon" href="/comment.png"> -->
               <LINK REL="Shortcut Icon" HREF=favicon.ico>
               <link rel=icon sizes="16x16 32x32" href="/32.png?a=1&amp;b=2">
               <link rel="icon" href="/logo.svg"><link rel="icon" type="image/svg+xml" href="/logo">
               <link rel="mask-icon" href="/mask.png"><link rel="icon" href="data:,">
               <link rel="apple-touch-icon" sizes="57x57" href="57.png">
               <link rel="apple-touch-icon" sizes="512x512" href="512.png">
               <link rel="apple-touch-icon" sizes="152x152" href="152.png">
               <link rel="apple-touch-icon-precomposed" href="//cdn.example.org/touch.png">
               <link rel="manifest" href="/m.json"><base href="/base/">"#,
        ));
        assert_eq!(
            addresses(&links.touch),
            [
                "https://cdn.example.org/touch.png",
                "https://example.org/base/512.png",
                "https://example.org/base/152.png",
                "https://example.org/base/57.png",
            ]
        );
        assert_eq!(
            addresses(&links.icons),
            [
                "https://example.org/32.png?a=1&b=2",
                "https://example.org/base/favicon.ico",
            ]
        );
        assert_eq!(
            links.manifest.unwrap().as_str(),
            "https://example.org/m.json"
        );
    }

    #[test]
    fn icons_of_a_manifest() {
        let icons = manifest_icons(&answer(
            r#"{ "icons": [
                { "src": "mask.png", "sizes": "192x192", "purpose": "maskable" },
                { "src": "mono.png", "sizes": "192x192", "purpose": "monochrome" },
                { "src": "logo.svg", "sizes": "any" },
                { "sizes": "192x192" }, 7,
                { "src": "512.png", "sizes": "512x512" },
                { "src": "/192.png", "sizes": "192x192", "purpose": "any maskable" }
            ] }"#,
        ));
        assert_eq!(
            addresses(&icons.maskable),
            [
                "https://example.org/app/mask.png",
                "https://example.org/192.png",
            ]
        );
        assert_eq!(
            addresses(&icons.any),
            [
                "https://example.org/192.png",
                "https://example.org/app/512.png",
            ]
        );
        let none = manifest_icons(&answer("<html>"));
        assert!(none.maskable.is_empty() && none.any.is_empty());
    }

    #[test]
    fn formats_are_recognised_by_content() {
        let image = RgbaImage::from_pixel(64, 64, Rgba([200, 30, 30, 255]));
        for format in [
            ImageFormat::Png,
            ImageFormat::Ico,
            ImageFormat::Jpeg,
            ImageFormat::WebP,
            ImageFormat::Gif,
        ] {
            let decoded = decode(&encode(image.clone(), format));
            assert_eq!(decoded.map(|i| i.width()), Some(64), "{format:?}");
        }
        assert!(decode(b"<!doctype html>").is_none());
        assert!(decode(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_none());
        assert!(decode(b"\x89PNG\r\n\x1a\n").is_none());
    }

    #[test]
    fn huge_images_are_refused() {
        let image = RgbaImage::new(MAX_PIXELS_PER_EDGE + 1, 1);
        for format in [ImageFormat::Png, ImageFormat::WebP, ImageFormat::Gif] {
            assert!(decode(&encode(image.clone(), format)).is_none());
        }
    }

    #[test]
    fn result_is_a_small_square() {
        for (width, height, edge) in [(512, 512, 180), (48, 48, 48), (400, 200, 180), (20, 60, 60)]
        {
            let image = RgbaImage::from_pixel(width, height, Rgba([200, 30, 30, 255]));
            let png = to_png(image.into()).unwrap();
            let read = decode(&png.bytes).unwrap().to_rgba8();
            assert_eq!((read.width(), read.height(), png.edge), (edge, edge, edge));
            let corner = if width == height { 255 } else { 0 };
            assert_eq!(read.get_pixel(0, 0)[3], corner, "{width}x{height}");
            assert_eq!(read.get_pixel(edge / 2, edge / 2).0, [200, 30, 30, 255]);
        }
    }

    /// Transparency stays, and the edge keeps the colour of the visible side.
    #[test]
    fn transparent_edges_stay_clean() {
        let image = RgbaImage::from_fn(500, 500, |x, _| match x {
            0..250 => Rgba([255, 255, 255, 255]),
            _ => Rgba([0, 0, 0, 0]),
        });
        let small = decode(&to_png(image.into()).unwrap().bytes)
            .unwrap()
            .to_rgba8();
        assert_eq!(small.get_pixel(179, 90)[3], 0);
        for pixel in small.pixels().filter(|p| p[3] > 8) {
            assert!(pixel[0] > 245, "{pixel:?}");
        }
    }
}
