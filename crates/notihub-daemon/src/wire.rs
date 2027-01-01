// SPDX-FileCopyrightText: 2026 notiHub contributors
// SPDX-License-Identifier: GPL-2.0-or-later
//! Wire-format helpers shared by the freedesktop notification service and
//! the portal backend: hint unwrapping, image conversion, markup and
//! desktop-entry completion.

use std::os::fd::{AsRawFd, RawFd};
use std::path::Path;
use std::time::{Duration, Instant};

use notihub_core::apps::{desktop_dirs, parse_desktop_entry};
use notihub_core::markup::sanitize_markup;
use notihub_core::notification::ImageData;
use zbus::zvariant::{OwnedValue, Value};

pub const MAX_SUMMARY: usize = 1024;
pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_ACTIONS: usize = 8;
/// Upper bound for reading a portal-supplied file descriptor into memory.
pub const MAX_FD_BYTES: usize = 8 * 1024 * 1024;
/// Wall-clock budget for reading one file descriptor.
pub const FD_READ_TIMEOUT: Duration = Duration::from_secs(2);

/// Unwrap nested variants (QDBusVariant / `v` inside `v`).
pub fn unwrap<'a, 'b>(mut v: &'b Value<'a>) -> &'b Value<'a> {
    while let Value::Value(inner) = v {
        v = inner;
    }
    v
}

pub fn as_i64(v: &Value<'_>) -> Option<i64> {
    match unwrap(v) {
        Value::U8(x) => Some(i64::from(*x)),
        Value::I16(x) => Some(i64::from(*x)),
        Value::U16(x) => Some(i64::from(*x)),
        Value::I32(x) => Some(i64::from(*x)),
        Value::U32(x) => Some(i64::from(*x)),
        Value::I64(x) => Some(*x),
        Value::U64(x) => i64::try_from(*x).ok(),
        _ => None,
    }
}

pub fn as_f64(v: &Value<'_>) -> Option<f64> {
    match unwrap(v) {
        Value::F64(x) => Some(*x),
        other => as_i64(other).map(|i| i as f64),
    }
}

pub fn as_bool(v: &Value<'_>) -> Option<bool> {
    match unwrap(v) {
        Value::Bool(x) => Some(*x),
        other => as_i64(other).map(|i| i != 0),
    }
}

pub fn as_str<'a>(v: &'a Value<'_>) -> Option<&'a str> {
    match unwrap(v) {
        Value::Str(s) => Some(s.as_str()),
        Value::ObjectPath(p) => Some(p.as_str()),
        Value::Signature(_) => None,
        _ => None,
    }
}

pub fn as_byte_array(v: &Value<'_>) -> Option<Vec<u8>> {
    match unwrap(v) {
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.inner().len());
            for item in arr.inner() {
                match item {
                    Value::U8(b) => out.push(*b),
                    _ => return None,
                }
            }
            Some(out)
        }
        _ => None,
    }
}

pub fn str_from_owned(v: &OwnedValue) -> Option<String> {
    let value: &Value<'_> = v;
    as_str(value).map(str::to_string)
}

pub fn i64_from_owned(v: &OwnedValue) -> Option<i64> {
    let value: &Value<'_> = v;
    as_i64(value)
}

pub fn bool_from_owned(v: &OwnedValue) -> Option<bool> {
    let value: &Value<'_> = v;
    as_bool(value)
}

/// Truncate to `max` Unicode scalar values (C++ `QString::left`).
pub fn clip_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max).collect()
    }
}

/// C++ `localIcon`: turn a `file:` URI into a plain path, keep everything else.
pub fn local_icon(icon: &str) -> String {
    if !icon.starts_with("file:") {
        return icon.to_string();
    }
    let rest = if let Some(r) = icon.strip_prefix("file://") {
        if let Some(local) = r.strip_prefix("localhost") {
            local
        } else if r.starts_with('/') {
            r
        } else {
            return icon.to_string();
        }
    } else if let Some(r) = icon.strip_prefix("file:") {
        r
    } else {
        return icon.to_string();
    };
    let decoded = percent_decode(rest);
    if decoded.starts_with('/') {
        decoded
    } else {
        icon.to_string()
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(b) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Pair-wise cap of actions: keep every `default`/`inline-reply`, draw at
/// most `MAX_ACTIONS` other buttons. Mirrors C++ `capActions`.
pub fn cap_actions(actions: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut buttons = 0usize;
    let mut i = 0;
    while i + 1 < actions.len() {
        let key = &actions[i];
        let drawn = key != "default" && key != "inline-reply";
        if drawn {
            if buttons == MAX_ACTIONS {
                i += 2;
                continue;
            }
            buttons += 1;
        }
        out.push(key.clone());
        out.push(actions[i + 1].clone());
        i += 2;
    }
    out
}

/// Convert a wire `(iiibiiay)` image struct into a stored (<=512px RGBA)
/// `ImageData`. Returns `None` when the payload is invalid or too large.
pub fn wire_image(v: &Value<'_>) -> Option<ImageData> {
    let Value::Structure(st) = unwrap(v) else {
        return None;
    };
    let f = st.fields();
    if f.len() < 7 {
        return None;
    }
    let width = as_i64(&f[0])? as i32;
    let height = as_i64(&f[1])? as i32;
    let rowstride = as_i64(&f[2])? as i32;
    let has_alpha = as_bool(&f[3])?;
    let bits = as_i64(&f[4])? as i32;
    let channels = as_i64(&f[5])? as i32;
    let data = as_byte_array(&f[6])?;
    let raw = ImageData {
        width,
        height,
        rowstride,
        has_alpha,
        bits_per_sample: bits,
        channels,
        data,
    };
    raw.validate().ok()?;
    let w = width as usize;
    let h = height as usize;
    let ch = channels as usize;
    let stride = rowstride as usize;
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &raw.data[y * stride..y * stride + w * ch];
        for x in 0..w {
            let p = &row[x * ch..x * ch + ch];
            rgba.push(p[0]);
            rgba.push(p[1]);
            rgba.push(p[2]);
            rgba.push(if ch == 4 && has_alpha { p[3] } else { 255 });
        }
    }
    let img = ImageData::from_rgba(w as u32, h as u32, &rgba);
    if img.is_valid() { Some(img) } else { None }
}

/// C++ `lookupDesktopEntry`: find `<entry>.desktop` in XDG application dirs
/// (or a `*<entry>.desktop` suffix match), and return (Name, Icon).
pub fn lookup_desktop_entry(entry: &str) -> Option<(String, String)> {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return None;
    }
    let id = trimmed.strip_suffix(".desktop").unwrap_or(trimmed);
    let dirs = desktop_dirs();
    let mut found: Option<std::path::PathBuf> = None;
    let exact = format!("{id}.desktop");
    for dir in &dirs {
        let p = dir.join(&exact);
        if p.is_file() {
            found = Some(p);
            break;
        }
    }
    if found.is_none() {
        let needle = format!("{id}.desktop");
        'outer: for dir in &dirs {
            if let Ok(rd) = std::fs::read_dir(dir) {
                for ent in rd.flatten() {
                    let name = ent.file_name();
                    let name = name.to_string_lossy();
                    if name.ends_with(&needle) && ent.path().is_file() {
                        found = Some(ent.path());
                        break 'outer;
                    }
                }
            }
        }
    }
    let path = found?;
    let content = std::fs::read_to_string(&path).ok()?;
    let parsed = parse_desktop_entry(id, &content)?;
    let name = parsed.entry.name;
    let icon = parsed.entry.icon;
    if name.is_empty() && icon.is_empty() {
        None
    } else {
        Some((name, icon))
    }
}

/// Sanitise and clip a summary the way the freedesktop Notify method does.
pub fn clean_summary(input: &str) -> String {
    // Clip before sanitising (C++ order) and clip the sanitised result as
    // well: auto-closed tags can add a few characters past the wire limit.
    clip_chars(&sanitize_markup(&clip_chars(input, MAX_SUMMARY)), MAX_SUMMARY)
}

pub fn clean_body(input: &str) -> String {
    clip_chars(&sanitize_markup(&clip_chars(input, MAX_BODY)), MAX_BODY)
}

/// Read a file descriptor into memory without assuming it is seekable and
/// without blocking forever.
///
/// The descriptor is rewound when possible (regular files usually are); a
/// pipe or socket simply reads from its current position. Reading is bounded
/// both in size (`max`; exceeding it yields an empty vector) and in time
/// (`timeout`; a stream that stops producing data yields an empty vector).
/// Must be called from a blocking thread, never while holding a lock.
pub fn read_fd_blocking(raw: RawFd, max: usize, timeout: Duration) -> Vec<u8> {
    // Best effort rewind: a sender may hand over a descriptor sitting at EOF,
    // while non-seekable streams fail here and are read as they are.
    unsafe {
        libc::lseek(raw, 0, libc::SEEK_SET);
    }
    let flags = unsafe { libc::fcntl(raw, libc::F_GETFL) };
    let restore_flags = if flags >= 0 && flags & libc::O_NONBLOCK == 0 {
        if unsafe { libc::fcntl(raw, libc::F_SETFL, flags | libc::O_NONBLOCK) } == 0 {
            Some(flags)
        } else {
            None
        }
    } else {
        None
    };
    let deadline = Instant::now() + timeout;
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    let mut complete = true;
    loop {
        if out.len() > max {
            out.clear();
            break;
        }
        let want = buf.len().min(max + 1 - out.len());
        if want == 0 {
            break;
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            out.clear();
            complete = false;
            break;
        }
        let ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
        let mut pfd = libc::pollfd {
            fd: raw,
            events: libc::POLLIN,
            revents: 0,
        };
        let ready = unsafe { libc::poll(&mut pfd, 1, ms) };
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            out.clear();
            complete = false;
            break;
        }
        if ready == 0 {
            out.clear();
            complete = false;
            break;
        }
        if pfd.revents & (libc::POLLERR | libc::POLLNVAL) != 0 {
            out.clear();
            complete = false;
            break;
        }
        if pfd.revents & libc::POLLIN == 0 {
            // POLLHUP/POLLHUP-only: no more data is coming.
            break;
        }
        let n = unsafe { libc::read(raw, buf.as_mut_ptr() as *mut libc::c_void, want) };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted
                || err.kind() == std::io::ErrorKind::WouldBlock
            {
                continue;
            }
            out.clear();
            complete = false;
            break;
        }
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n as usize]);
    }
    if let Some(restore) = restore_flags {
        unsafe {
            libc::fcntl(raw, libc::F_SETFL, restore);
        }
    }
    if !complete || out.len() > max {
        return Vec::new();
    }
    out
}

/// Clone the descriptor carried by a D-Bus variant and read it on the
/// blocking pool. A stuck sender is bounded by `FD_READ_TIMEOUT`.
pub async fn read_fd_async(v: &Value<'_>) -> Vec<u8> {
    let Value::Fd(fd) = unwrap(v) else {
        return Vec::new();
    };
    let owned: std::os::fd::OwnedFd = match fd
        .try_to_owned()
        .ok()
        .and_then(|owned| std::os::fd::OwnedFd::try_from(owned).ok())
    {
        Some(fd) => fd,
        None => return Vec::new(),
    };
    let raw = owned.as_raw_fd();
    let join = tokio::task::spawn_blocking(move || {
        // Keep the duplicate alive until the blocking read returns.
        let _guard = &owned;
        read_fd_blocking(raw, MAX_FD_BYTES, FD_READ_TIMEOUT)
    });
    match tokio::time::timeout(FD_READ_TIMEOUT + Duration::from_millis(250), join).await {
        Ok(Ok(bytes)) => bytes,
        _ => Vec::new(),
    }
}

pub fn desktop_exists(entry: &str) -> bool {
    let trimmed = entry.trim();
    if trimmed.is_empty() {
        return false;
    }
    let id = trimmed.strip_suffix(".desktop").unwrap_or(trimmed);
    let name = format!("{id}.desktop");
    desktop_dirs().iter().any(|d| Path::new(d).join(&name).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Seek, Write};
    use std::os::fd::{FromRawFd, OwnedFd};

    fn make_pipe() -> (OwnedFd, OwnedFd) {
        let mut fds = [0i32; 2];
        assert_eq!(unsafe { libc::pipe(fds.as_mut_ptr()) }, 0);
        unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
    }

    fn write_fd(fd: &OwnedFd, data: &[u8]) {
        let n = unsafe {
            libc::write(fd.as_raw_fd(), data.as_ptr() as *const libc::c_void, data.len())
        };
        assert_eq!(n as usize, data.len());
    }

    #[test]
    fn read_fd_blocking_supports_non_seekable_pipe() {
        let (r, w) = make_pipe();
        write_fd(&w, b"pipe-payload");
        drop(w);
        let bytes = read_fd_blocking(r.as_raw_fd(), MAX_FD_BYTES, Duration::from_secs(1));
        assert_eq!(bytes, b"pipe-payload");
    }

    #[test]
    fn read_fd_blocking_rejects_oversized_payload() {
        let (r, w) = make_pipe();
        write_fd(&w, b"0123456789");
        drop(w);
        let bytes = read_fd_blocking(r.as_raw_fd(), 4, Duration::from_secs(1));
        assert!(bytes.is_empty(), "oversized fd must be rejected, got {bytes:?}");
    }

    #[test]
    fn read_fd_blocking_times_out_on_idle_stream() {
        let (r, w) = make_pipe();
        // Keep the write end alive: the stream stays open and produces no bytes.
        let start = Instant::now();
        let bytes = read_fd_blocking(r.as_raw_fd(), MAX_FD_BYTES, Duration::from_millis(100));
        assert!(bytes.is_empty());
        assert!(start.elapsed() < Duration::from_secs(1), "read must be bounded by the timeout");
        drop(w);
    }

    #[test]
    fn read_fd_blocking_rewinds_regular_file() {
        let path = std::env::temp_dir().join(format!("notihub-wire-fd-{}.bin", std::process::id()));
        let mut f = std::fs::File::create(&path).unwrap();
        f.write_all(b"seekable-payload").unwrap();
        let mut reader = std::fs::File::open(&path).unwrap();
        reader.seek(std::io::SeekFrom::End(0)).unwrap();
        let bytes = read_fd_blocking(reader.as_raw_fd(), MAX_FD_BYTES, Duration::from_secs(1));
        assert_eq!(bytes, b"seekable-payload");
        let _ = std::fs::remove_file(&path);
    }

    #[tokio::test]
    async fn read_fd_async_reads_variant_descriptor() {
        let (r, w) = make_pipe();
        write_fd(&w, b"async-payload");
        drop(w);
        let value = Value::Fd(zbus::zvariant::Fd::from(r));
        let bytes = read_fd_async(&value).await;
        assert_eq!(bytes, b"async-payload");
    }
}
