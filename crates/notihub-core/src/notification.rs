// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Notification data model and wire image validation.
//!
//! Mirrors `src/notification.h` / `src/notification.cpp` without depending on Qt.
//! `Notification` uses UTC milliseconds since the epoch for all timestamps so the
//! model stays deterministic and trivially serialisable.

use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// Largest image edge accepted over the D-Bus wire (matches C++).
pub const MAX_WIRE_EDGE: u32 = 8192;
/// Largest edge kept in memory/rendered (matches C++ `maxStoredEdge`).
pub const MAX_STORED_EDGE: u32 = 512;

/// Bit set on ids minted by xdg-desktop-portal (high bit).
pub const PORTAL_MASK: u32 = 1 << 31;
/// Bit set on ids minted for snoozed notifications (below the portal bit).
pub const SNOOZE_MASK: u32 = 1 << 30;

/// True when `id` was minted by the portal (the high bit is set).
pub fn is_portal_id(id: u32) -> bool {
    id & PORTAL_MASK != 0
}

/// True when `id` belongs to the snooze store: it carries the snooze bit and
/// is not a portal id (portal ids take precedence, as in C++).
pub fn is_snooze_id(id: u32) -> bool {
    id & SNOOZE_MASK != 0 && !is_portal_id(id)
}

/// Namespace mirroring the C++ `NotificationId` helpers.
pub mod notification_id {
    pub use super::{is_portal_id, is_snooze_id, PORTAL_MASK, SNOOZE_MASK};
}

/// Notification urgency, ordered low < normal < critical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Urgency {
    Low,
    #[default]
    Normal,
    Critical,
}

impl Urgency {
    /// Numeric value used by the D-Bus wire protocol and history file.
    pub fn as_i32(self) -> i32 {
        match self {
            Urgency::Low => 0,
            Urgency::Normal => 1,
            Urgency::Critical => 2,
        }
    }

    /// Parse the numeric urgency; out-of-range values become `Normal`.
    pub fn from_i32(value: i32) -> Self {
        match value {
            0 => Urgency::Low,
            2 => Urgency::Critical,
            _ => Urgency::Normal,
        }
    }

    /// Lower-case name used in configuration files.
    pub fn as_str(self) -> &'static str {
        match self {
            Urgency::Low => "low",
            Urgency::Normal => "normal",
            Urgency::Critical => "critical",
        }
    }
}

impl FromStr for Urgency {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Ok(Urgency::Low),
            "normal" => Ok(Urgency::Normal),
            "critical" => Ok(Urgency::Critical),
            other => Err(format!("unknown urgency: {other}")),
        }
    }
}

impl fmt::Display for Urgency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// How the notification should be treated while the screen is locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LockPrivacy {
    /// The sender expressed no preference; the model default applies.
    #[default]
    Unset,
    /// Show summary and body normally.
    Show,
    /// Keep the card but hide summary and body.
    HideContent,
    /// Do not show a popup at all while locked.
    Hide,
}

impl LockPrivacy {
    /// Wire/configuration spelling (`show`, `hide-content`, `hide`).
    pub fn as_str(self) -> &'static str {
        match self {
            LockPrivacy::Unset => "unset",
            LockPrivacy::Show => "show",
            LockPrivacy::HideContent => "hide-content",
            LockPrivacy::Hide => "hide",
        }
    }
}

impl FromStr for LockPrivacy {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().replace('_', "-").as_str() {
            "unset" | "" => Ok(LockPrivacy::Unset),
            "show" => Ok(LockPrivacy::Show),
            "hide-content" | "hidecontent" => Ok(LockPrivacy::HideContent),
            "hide" => Ok(LockPrivacy::Hide),
            other => Err(format!("unknown lock privacy: {other}")),
        }
    }
}

impl fmt::Display for LockPrivacy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Reason passed to `NotificationClosed` (freedesktop notification spec).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[repr(u32)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    Closed = 3,
    Undefined = 4,
}

impl CloseReason {
    pub fn as_u32(self) -> u32 {
        self as u32
    }

    pub fn from_u32(value: u32) -> Option<Self> {
        match value {
            1 => Some(CloseReason::Expired),
            2 => Some(CloseReason::Dismissed),
            3 => Some(CloseReason::Closed),
            4 => Some(CloseReason::Undefined),
            _ => None,
        }
    }
}

/// Why an image payload was rejected.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ImageDataError {
    #[error("image dimensions {width}x{height} are outside 1..={MAX_WIRE_EDGE}")]
    Dimensions { width: i32, height: i32 },
    #[error("unsupported bits per sample: {0}")]
    BitsPerSample(i32),
    #[error("unsupported channel count: {0} (expected 3 or 4)")]
    Channels(i32),
    #[error("row stride {rowstride} is smaller than the row size {required}")]
    RowStride { rowstride: i32, required: i64 },
    #[error("image data length {actual} is smaller than the expected {expected}")]
    DataLength { actual: usize, expected: i64 },
}

/// Raw image payload as carried by `Notify` (`image-data` hint) and kept for
/// rendering as `image://notifyimage/<id>`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImageData {
    pub width: i32,
    pub height: i32,
    pub rowstride: i32,
    pub has_alpha: bool,
    pub bits_per_sample: i32,
    pub channels: i32,
    pub data: Vec<u8>,
}

impl ImageData {
    /// Length the data buffer must have at minimum, following C++
    /// `ImageData::expectedLength()` (the final row need not be padded).
    pub fn expected_length(&self) -> i64 {
        if self.width <= 0 || self.height <= 0 || self.channels <= 0 || self.bits_per_sample <= 0 {
            return 0;
        }
        let row_bytes = i64::from(self.width)
            * ((i64::from(self.channels) * i64::from(self.bits_per_sample) + 7) / 8);
        (i64::from(self.height) - 1) * i64::from(self.rowstride) + row_bytes
    }

    /// Validate the payload exactly like C++ `ImageData::isValid()`:
    /// 8-bit RGB/RGBA, rowstride >= width*channels, enough bytes, edges <= 8192.
    pub fn validate(&self) -> Result<(), ImageDataError> {
        if self.width <= 0
            || self.height <= 0
            || self.width > MAX_WIRE_EDGE as i32
            || self.height > MAX_WIRE_EDGE as i32
        {
            return Err(ImageDataError::Dimensions {
                width: self.width,
                height: self.height,
            });
        }
        if self.bits_per_sample != 8 {
            return Err(ImageDataError::BitsPerSample(self.bits_per_sample));
        }
        if self.channels != 3 && self.channels != 4 {
            return Err(ImageDataError::Channels(self.channels));
        }
        let required = i64::from(self.width) * i64::from(self.channels);
        if i64::from(self.rowstride) < required {
            return Err(ImageDataError::RowStride {
                rowstride: self.rowstride,
                required,
            });
        }
        let expected = self.expected_length();
        if (self.data.len() as i64) < expected {
            return Err(ImageDataError::DataLength {
                actual: self.data.len(),
                expected,
            });
        }
        Ok(())
    }

    /// Convenience wrapper around [`ImageData::validate`].
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Build from an already-decoded RGBA buffer, scaling down to at most
    /// 512px on the longest edge (C++ `ImageData::fromImage`). The result is
    /// always channels=4 / has_alpha=true / bits_per_sample=8, rowstride=w*4.
    pub fn from_rgba(width: u32, height: u32, pixels: &[u8]) -> ImageData {
        if width == 0 || height == 0 {
            return ImageData::default();
        }
        let Some(buf) = image::RgbaImage::from_raw(width, height, pixels.to_vec()) else {
            return ImageData::default();
        };
        ImageData::from_dynamic_image(&image::DynamicImage::ImageRgba8(buf))
    }

    /// C++ `fromImage`: scale down to MAX_STORED_EDGE when either edge is
    /// larger, then store RGBA8888 with rowstride equal to the byte width.
    pub fn from_dynamic_image(image: &image::DynamicImage) -> ImageData {
        let (width, height) = (image.width(), image.height());
        if width == 0 || height == 0 {
            return ImageData::default();
        }
        let rgba = if width > MAX_STORED_EDGE || height > MAX_STORED_EDGE {
            image
                .resize(MAX_STORED_EDGE, MAX_STORED_EDGE, image::imageops::FilterType::Triangle)
                .to_rgba8()
        } else {
            image.to_rgba8()
        };
        let (width, height) = rgba.dimensions();
        ImageData {
            width: width as i32,
            height: height as i32,
            rowstride: (width * 4) as i32,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            data: rgba.into_raw(),
        }
    }

    /// Decode encoded image bytes (PNG/JPEG/GIF/WebP) and normalise them to
    /// the stored RGBA form. Returns `None` when the bytes cannot be decoded.
    pub fn from_encoded(bytes: &[u8]) -> Option<ImageData> {
        let decoded = image::load_from_memory(bytes).ok()?;
        let out = ImageData::from_dynamic_image(&decoded);
        if out.is_valid() { Some(out) } else { None }
    }
}

/// A notification exactly as it travels between the wire, rules, model,
/// history and UI. Field semantics match `struct Notification` in C++.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    /// 0 asks the model to mint a synthetic id.
    #[serde(default)]
    pub id: u32,
    #[serde(default)]
    pub app_name: String,
    #[serde(default)]
    pub desktop_entry: String,
    #[serde(default)]
    pub app_icon: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub body: String,
    /// Flat list: key, label, key, label, ... (freedesktop wire format).
    #[serde(default)]
    pub actions: Vec<String>,
    #[serde(default)]
    pub urgency: Urgency,
    /// Milliseconds until expiry; -1 before defaulting, 0 means never expire.
    #[serde(default = "minus_one")]
    pub timeout_ms: i64,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub stack_tag: String,
    #[serde(default)]
    pub inline_reply: bool,
    #[serde(default)]
    pub reply_placeholder: String,
    #[serde(default)]
    pub reply_submit_text: String,
    #[serde(default)]
    pub image: ImageData,
    /// UTC milliseconds when the model received the notification.
    #[serde(default)]
    pub received: i64,
    /// UTC milliseconds when the card was put on screen; `None` while queued.
    #[serde(default)]
    pub displayed_at: Option<i64>,
    #[serde(default = "one")]
    pub group_count: u32,
    /// 0..=100 when a progress bar should be drawn, negative otherwise.
    #[serde(default = "minus_one_i32")]
    pub progress_value: i32,
    #[serde(default)]
    pub transient_hint: bool,
    #[serde(default)]
    pub lock_privacy: LockPrivacy,
    /// Marked true while the card fades out after being closed.
    #[serde(default)]
    pub closing: bool,
    /// Empty selects the category/urgency default; `none` silences.
    #[serde(default)]
    pub sound: String,
    #[serde(default)]
    pub run: String,
    #[serde(default = "minus_one_i32")]
    pub snooze_minutes: i32,
    #[serde(default)]
    pub skip_display: bool,
    #[serde(default = "minus_one_i32")]
    pub repeat_window_sec: i32,
    #[serde(default = "one")]
    pub repeat_count: u32,
    #[serde(default)]
    pub history_ignore: bool,
}

fn minus_one() -> i64 {
    -1
}

fn minus_one_i32() -> i32 {
    -1
}

fn one() -> u32 {
    1
}

impl Default for Notification {
    fn default() -> Self {
        Notification {
            id: 0,
            app_name: String::new(),
            desktop_entry: String::new(),
            app_icon: String::new(),
            summary: String::new(),
            body: String::new(),
            actions: Vec::new(),
            urgency: Urgency::Normal,
            timeout_ms: -1,
            category: String::new(),
            stack_tag: String::new(),
            inline_reply: false,
            reply_placeholder: String::new(),
            reply_submit_text: String::new(),
            image: ImageData::default(),
            received: 0,
            displayed_at: None,
            group_count: 1,
            progress_value: -1,
            transient_hint: false,
            lock_privacy: LockPrivacy::Unset,
            closing: false,
            sound: String::new(),
            run: String::new(),
            snooze_minutes: -1,
            skip_display: false,
            repeat_window_sec: -1,
            repeat_count: 1,
            history_ignore: false,
        }
    }
}

impl Notification {
    /// Minimal notification with the same defaults as the C++ struct.
    pub fn new(app_name: impl Into<String>, summary: impl Into<String>) -> Self {
        Notification {
            app_name: app_name.into(),
            summary: summary.into(),
            ..Notification::default()
        }
    }

    /// Grouping key: desktop entry when known, otherwise the application name.
    pub fn group_key(&self) -> &str {
        if self.desktop_entry.is_empty() {
            &self.app_name
        } else {
            &self.desktop_entry
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> ImageData {
        ImageData {
            width: 2,
            height: 2,
            rowstride: 8,
            has_alpha: true,
            bits_per_sample: 8,
            channels: 4,
            data: vec![0; 16],
        }
    }

    #[test]
    fn validates_well_formed_rgba_and_rgb() {
        assert!(image().is_valid());
        let rgb = ImageData {
            channels: 3,
            has_alpha: false,
            rowstride: 6,
            width: 2,
            height: 2,
            bits_per_sample: 8,
            data: vec![0; 12],
        };
        assert!(rgb.is_valid());
    }

    #[test]
    fn rejects_bad_bits_channels_stride_and_size() {
        assert!(matches!(
            ImageData { bits_per_sample: 16, ..image() }.validate(),
            Err(ImageDataError::BitsPerSample(16))
        ));
        assert!(matches!(
            ImageData { channels: 2, ..image() }.validate(),
            Err(ImageDataError::Channels(2))
        ));
        assert!(matches!(
            ImageData { rowstride: 4, ..image() }.validate(),
            Err(ImageDataError::RowStride { .. })
        ));
        assert!(matches!(
            ImageData { data: vec![0; 12], ..image() }.validate(),
            Err(ImageDataError::DataLength { .. })
        ));
        assert!(matches!(
            ImageData { width: 9000, ..image() }.validate(),
            Err(ImageDataError::Dimensions { .. })
        ));
        assert!(matches!(
            ImageData { width: 0, ..image() }.validate(),
            Err(ImageDataError::Dimensions { .. })
        ));
    }

    #[test]
    fn last_row_need_not_include_stride_padding() {
        // 1x2 RGB image with rowstride 4: 2 rows need (2-1)*4 + 1*3 = 7 bytes.
        let img = ImageData {
            width: 1,
            height: 2,
            rowstride: 4,
            has_alpha: false,
            bits_per_sample: 8,
            channels: 3,
            data: vec![0; 7],
        };
        assert_eq!(img.expected_length(), 7);
        assert!(img.is_valid());
        assert!(ImageData { data: vec![0; 6], ..img }.validate().is_err());
    }

    #[test]
    fn scales_large_images_down_to_512_and_produces_rgba() {
        let (w, h) = (1024u32, 512u32);
        let pixels = vec![200u8; (w * h * 4) as usize];
        let out = ImageData::from_rgba(w, h, &pixels);
        assert!(out.is_valid());
        assert!(out.width <= 512 && out.height <= 512);
        assert_eq!(out.width, 512);
        assert_eq!(out.height, 256);
        assert_eq!(out.channels, 4);
        assert!(out.has_alpha);
        assert_eq!(out.rowstride, out.width * 4);
    }

    #[test]
    fn keeps_small_images_and_rejects_bad_buffers() {
        let pixels = vec![1u8, 2, 3, 4];
        let out = ImageData::from_rgba(1, 1, &pixels);
        assert!(out.is_valid());
        assert_eq!((out.width, out.height), (1, 1));
        assert_eq!(out.data, pixels);
        assert_eq!(ImageData::from_rgba(2, 2, &pixels), ImageData::default());
        assert_eq!(ImageData::from_rgba(0, 0, &[]), ImageData::default());
    }

    #[test]
    fn id_bit_masks_match_cpp() {
        assert_eq!(PORTAL_MASK, 0x8000_0000);
        assert_eq!(SNOOZE_MASK, 0x4000_0000);
        assert!(is_portal_id(PORTAL_MASK | 7));
        assert!(!is_portal_id(SNOOZE_MASK | 7));
        assert!(is_snooze_id(SNOOZE_MASK | 7));
        assert!(!is_snooze_id(PORTAL_MASK | SNOOZE_MASK | 7));
        assert!(!is_snooze_id(7));
    }

    #[test]
    fn group_key_prefers_desktop_entry() {
        let mut n = Notification::new("app", "summary");
        assert_eq!(n.group_key(), "app");
        n.desktop_entry = "firefox.desktop".into();
        assert_eq!(n.group_key(), "firefox.desktop");
    }

    #[test]
    fn serde_round_trip_and_defaults() {
        let json = serde_json::to_string(&Notification::new("app", "hi")).unwrap();
        let back: Notification = serde_json::from_str(&json).unwrap();
        assert_eq!(back, Notification::new("app", "hi"));
        let minimal: Notification = serde_json::from_str("{}").unwrap();
        assert_eq!(minimal, Notification::default());
        assert_eq!(minimal.timeout_ms, -1);
        assert_eq!(minimal.group_count, 1);
        assert_eq!(minimal.repeat_count, 1);
        assert_eq!(minimal.snooze_minutes, -1);
        assert_eq!(minimal.repeat_window_sec, -1);
        assert_eq!(minimal.urgency, Urgency::Normal);
    }
}
