//! The `base/system` string helpers the game client uses, with the C
//! semantics of the original (byte-wise, ASCII case folding).

/// `str_copy(dst, src, DstSize)`: at most `DstSize - 1` bytes, without a
/// cut UTF-8 sequence at the end.
pub fn str_copy(src: &str, dst_size: usize) -> String {
    renet_console::cstr::copy_trunc_str(src, dst_size)
}

/// `str_find_nocase(haystack, needle)` (ASCII `tolower`).
pub fn str_find_nocase(haystack: &str, needle: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() {
        return true;
    }
    h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
}

/// `str_find(haystack, needle)`: the byte offset of the first match.
pub fn str_find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// `str_comp_nocase(a, b)` (ASCII `tolower`, byte order).
pub fn str_comp_nocase(a: &str, b: &str) -> std::cmp::Ordering {
    renet_console::cstr::comp_nocase(a.as_bytes(), b.as_bytes())
}

/// `str_startswith(s, prefix)`.
pub fn str_startswith(s: &str, prefix: &str) -> bool {
    s.as_bytes().starts_with(prefix.as_bytes())
}

/// `str_isnum(c)`.
pub fn str_isnum(c: u8) -> bool {
    c.is_ascii_digit()
}

/// `str_toint(s)` (`strtol` base 10, narrowed to `int`; 0 without digits).
pub fn str_toint(s: &[u8]) -> i32 {
    renet_console::cstr::strtol10(s).0 as i32
}

/// `str_utf8_copy_num(dst, src, DstSize, NumChars)`: at most `NumChars`
/// code points and `DstSize - 1` bytes.
pub fn str_utf8_copy_num(src: &str, dst_size: usize, num_chars: usize) -> String {
    let mut out = String::new();
    for (count, ch) in src.chars().enumerate() {
        if count >= num_chars || out.len() + ch.len_utf8() > dst_size.saturating_sub(1) {
            break;
        }
        out.push(ch);
    }
    out
}

/// `str_timestamp_format(..., TimestampFormat::SPACE)` in local time.
pub fn timestamp_space() -> String {
    chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string()
}

/// `ETimeSeason`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeSeason {
    Spring,
    Summer,
    Autumn,
    Winter,
    Easter,
    Halloween,
    Xmas,
    NewYear,
}

/// `time_season()` in local time.
pub fn time_season() -> TimeSeason {
    use chrono::{Datelike, Duration, Local};
    let now = Local::now();
    let (mon, mday) = (now.month0(), now.day());
    if (mon == 11 && mday == 31) || (mon == 0 && mday == 1) {
        return TimeSeason::NewYear;
    } else if mon == 11 && (24..=26).contains(&mday) {
        return TimeSeason::Xmas;
    } else if (mon == 9 && mday == 31) || (mon == 10 && mday == 1) {
        return TimeSeason::Halloween;
    }
    // compute Easter day (Sunday) using the anonymous Gregorian algorithm
    let y = now.year();
    let a = y % 19;
    let b = y / 100;
    let c = y % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = ((h + l - 7 * m + 114) % 31) + 1;
    for day_offset in -1..=2i64 {
        let t = now + Duration::days(day_offset);
        if t.month0() as i32 == month - 1 && t.day() as i32 == day {
            return TimeSeason::Easter;
        }
    }
    match mon {
        11 | 0 | 1 => TimeSeason::Winter,
        2..=4 => TimeSeason::Spring,
        5..=7 => TimeSeason::Summer,
        _ => TimeSeason::Autumn,
    }
}

/// `str_sanitize_filename`: replaces the characters filenames cannot hold
/// by spaces.
pub fn str_sanitize_filename(s: &str) -> String {
    let b: Vec<u8> = s
        .bytes()
        .map(|c| {
            if c <= 0x1F
                || c == 0x7F
                || matches!(
                    c,
                    b'\\' | b'/' | b'|' | b':' | b'*' | b'?' | b'<' | b'>' | b'"'
                )
            {
                b' '
            } else {
                c
            }
        })
        .collect();
    String::from_utf8_lossy(&b).into_owned()
}

/// `str_utf8_comp_nocase_num(a, b, num)`: compares code point by code
/// point, case-insensitively, until `num` bytes of `a` are consumed.
pub fn str_utf8_comp_nocase_num(a: &[u8], b: &[u8], num: usize) -> i32 {
    use renet_engine::strutil::utf8_tolower_codepoint as lower;
    let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0);
    if num == 0 {
        return 0;
    }
    let (mut pa, mut pb) = (0usize, 0usize);
    while at(a, pa) != 0 && at(b, pb) != 0 {
        let ca = lower(renet_shared::str::utf8_decode(a, &mut pa));
        let cb = lower(renet_shared::str::utf8_decode(b, &mut pb));
        if ca != cb {
            return ca - cb;
        }
        if pa >= num {
            return 0;
        }
    }
    at(a, pa) as i32 - at(b, pb) as i32
}

/// `ETimeFormat` (base/time.h).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeFormat {
    Days,
    Hours,
    Mins,
    HoursCentisecs,
    MinsCentisecs,
    SecsCentisecs,
}

/// `str_time(Centisecs, Format, ...)`.
pub fn str_time(mut centisecs: i64, format: TimeFormat) -> String {
    const SEC: i64 = 100;
    const MIN: i64 = 60 * SEC;
    const HOUR: i64 = 60 * MIN;
    const DAY: i64 = 24 * HOUR;
    if centisecs < 0 {
        centisecs = 0;
    }
    let c = centisecs;
    use TimeFormat::*;
    if format == Days && c >= DAY {
        return format!(
            "{}d {:02}:{:02}:{:02}",
            c / DAY,
            (c % DAY) / HOUR,
            (c % HOUR) / MIN,
            (c % MIN) / SEC
        );
    }
    if matches!(format, Days | Hours) && c >= HOUR {
        return format!(
            "{:02}:{:02}:{:02}",
            c / HOUR,
            (c % HOUR) / MIN,
            (c % MIN) / SEC
        );
    }
    if matches!(format, Days | Hours | Mins) {
        return format!("{:02}:{:02}", c / MIN, (c % MIN) / SEC);
    }
    if format == HoursCentisecs && c >= HOUR {
        return format!(
            "{:02}:{:02}:{:02}.{:02}",
            c / HOUR,
            (c % HOUR) / MIN,
            (c % MIN) / SEC,
            c % SEC
        );
    }
    if matches!(format, HoursCentisecs | MinsCentisecs) && c >= MIN {
        return format!("{:02}:{:02}.{:02}", c / MIN, (c % MIN) / SEC, c % SEC);
    }
    format!("{:02}.{:02}", (c % MIN) / SEC, c % SEC)
}

/// `time_even_centiseconds_from_seconds`.
pub fn time_even_centiseconds_from_seconds(seconds: f32) -> i64 {
    ((seconds as f64) * 50.0).round() as i64 * 2
}

/// `str_time_float(Secs, Format, ...)`.
pub fn str_time_float(secs: f32, format: TimeFormat) -> String {
    str_time(time_even_centiseconds_from_seconds(secs), format)
}

/// `color_cast<LOG_COLOR>(ColorRGBA)` (base/log_color.h): rounded bytes.
pub fn log_color(c: renet_graphics::ColorRgba) -> [u8; 3] {
    let b = |v: f32| (v * 255.0 + 0.5) as u8;
    [b(c.r), b(c.g), b(c.b)]
}

/// `color_cast<LOG_COLOR>(color_cast<ColorRGBA>(ColorHSLA(Packed)))`.
pub fn log_color_hsla(packed: u32) -> [u8; 3] {
    let c = renet_console::ColorHSLA::from_packed(packed, false).to_rgba();
    log_color(renet_graphics::ColorRgba::new(c.x, c.y, c.z, c.a))
}

/// `log_info_color`.
pub fn log_info_color(color: [u8; 3], system: &str, line: &str) {
    renet_client::logger::log_with_color(
        renet_client::logger::Level::Info,
        system,
        line,
        Some(color),
    );
}
