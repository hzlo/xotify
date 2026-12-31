//! Online synced LRC lyrics fetcher (NetEase + LRCLIB) with portable local disk cache.
//! Uses native Windows WinHTTP (automatic system proxy & TLS) with zero external HTTP crates.

use std::{
    collections::hash_map::DefaultHasher,
    fs,
    hash::{Hash, Hasher},
    io::Read,
    path::PathBuf,
};

use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use flate2::read::ZlibDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    config::data_dir,
    model::{LyricLine, LyricWord, LyricsTrack, MediaSnapshot},
};

const CACHE_DIR: &str = "lyrics-cache";
const CACHE_VERSION: u32 = 4;
const KRC_XOR_KEY: [u8; 16] = [
    0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47, 0x51, 0x36, 0x31, 0x2d, 0xce, 0xd2, 0x6e,
    0x69,
];

#[derive(Serialize, Deserialize)]
struct CachedLyrics {
    #[serde(default)]
    version: u32,
    found: bool,
    track: Option<LyricsTrack>,
}

fn cache_path(track_key: &str) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    track_key.hash(&mut hasher);
    let h = hasher.finish();
    data_dir().join(CACHE_DIR).join(format!("{h:016x}.json"))
}

pub fn load_cached_lyrics(track_key: &str) -> Option<Option<LyricsTrack>> {
    let path = cache_path(track_key);
    let raw = fs::read_to_string(path).ok()?;
    let cached: CachedLyrics = serde_json::from_str(&raw).ok()?;
    if cached.version < CACHE_VERSION {
        return None;
    }
    Some(if cached.found { cached.track } else { None })
}

fn save_cached_lyrics(track_key: &str, track: Option<&LyricsTrack>) {
    let path = cache_path(track_key);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = CachedLyrics {
        version: CACHE_VERSION,
        found: track.is_some(),
        track: track.cloned(),
    };
    if let Ok(bytes) = serde_json::to_vec(&payload) {
        let _ = fs::write(path, bytes);
    }
}

/// Parses NetEase YRC word-by-word format:
/// `[line_start,line_dur](word_start,word_dur,0)字(word2_start,word2_dur,0)词`
pub fn parse_yrc(raw: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix('[') else { continue };
        let Some((hdr, mut body)) = rest.split_once(']') else { continue };
        let Some((s_str, d_str)) = hdr.split_once(',') else { continue };
        let (Ok(line_start), Ok(line_dur)) = (s_str.trim().parse::<u64>(), d_str.trim().parse::<u64>()) else {
            continue;
        };

        let mut words = Vec::new();
        let mut full_text = String::new();
        while let Some(open) = body.find('(') {
            let after_open = &body[open + 1..];
            let Some(close) = after_open.find(')') else { break };
            let meta = &after_open[..close];
            let after_meta = &after_open[close + 1..];
            let next_open = after_meta.find('(').unwrap_or(after_meta.len());
            let word_text = &after_meta[..next_open];
            body = &after_meta[next_open..];

            let mut parts = meta.split(',');
            let w_start = parts.next().and_then(|v| v.trim().parse::<u64>().ok());
            let w_dur = parts.next().and_then(|v| v.trim().parse::<u64>().ok());
            if let (Some(ws), Some(wd)) = (w_start, w_dur) {
                if !word_text.is_empty() {
                    full_text.push_str(word_text);
                    words.push(LyricWord {
                        start_ms: ws,
                        duration_ms: wd,
                        text: word_text.to_string(),
                    });
                }
            }
        }
        if !full_text.trim().is_empty() && !words.is_empty() {
            out.push(LyricLine {
                time_ms: line_start,
                end_ms: line_start.saturating_add(line_dur),
                text: full_text,
                translation: None,
                words,
            });
        }
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

/// Decodes a Kugou base64 KRC blob (`krc1` + 16-byte XOR + zlib).
pub fn decrypt_krc(b64_content: &str) -> Option<String> {
    if b64_content.len() > 2 * 1024 * 1024 {
        return None;
    }
    let raw = BASE64.decode(b64_content.trim()).ok()?;
    let body = raw.strip_prefix(b"krc1")?;
    let unmasked: Vec<u8> = body
        .iter()
        .enumerate()
        .map(|(i, b)| b ^ KRC_XOR_KEY[i % KRC_XOR_KEY.len()])
        .collect();
    let mut text = String::new();
    ZlibDecoder::new(unmasked.as_slice())
        .take(1024 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    Some(text.trim_start_matches('\u{feff}').to_string())
}

fn krc_header<'a>(raw: &'a str, key: &str) -> Option<&'a str> {
    let prefix = format!("[{key}:");
    raw.lines()
        .find_map(|l| {
            l.trim_start_matches('\u{feff}')
                .trim()
                .strip_prefix(&prefix)?
                .strip_suffix(']')
        })
        .map(str::trim)
}

fn krc_translations(raw: &str) -> Vec<String> {
    let Some(b64) = krc_header(raw, "language") else {
        return Vec::new();
    };
    let Ok(bytes) = BASE64.decode(b64) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_slice::<Value>(&bytes) else {
        return Vec::new();
    };
    let Some(arr) = val["content"].as_array() else {
        return Vec::new();
    };
    // Type 1 is translated lyrics in Kugou KRC language JSON
    let Some(entry) = arr.iter().find(|e| e["type"].as_i64() == Some(1)) else {
        return Vec::new();
    };
    let Some(rows) = entry["lyricContent"].as_array() else {
        return Vec::new();
    };
    rows.iter()
        .map(|r| {
            r.as_array()
                .map(|parts| {
                    parts
                        .iter()
                        .filter_map(|p| p.as_str())
                        .collect::<Vec<_>>()
                        .join("")
                        .trim()
                        .to_string()
                })
                .unwrap_or_default()
        })
        .collect()
}

/// Parses decrypted Kugou KRC text (`[start,dur]<offset,dur,0>word...`) into word-timed `LyricLine`s.
pub fn parse_krc(raw: &str) -> Vec<LyricLine> {
    let offset = krc_header(raw, "offset")
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(0);
    let trans = krc_translations(raw);
    let mut out = Vec::new();

    for line in raw.lines() {
        let trimmed = line.trim_start_matches('\u{feff}').trim();
        let Some(rest) = trimmed.strip_prefix('[') else { continue };
        let Some((hdr, mut body)) = rest.split_once(']') else { continue };
        let Some((s_str, d_str)) = hdr.split_once(',') else { continue };
        let (Ok(raw_start), Ok(line_dur)) =
            (s_str.trim().parse::<u64>(), d_str.trim().parse::<u64>())
        else {
            continue;
        };
        let line_start = (raw_start as i64).saturating_add(offset).max(0) as u64;

        let mut words = Vec::new();
        let mut full_text = String::new();
        while let Some(open) = body.find('<') {
            let after_open = &body[open + 1..];
            let Some(close) = after_open.find('>') else { break };
            let meta = &after_open[..close];
            let after_meta = &after_open[close + 1..];
            let next_open = after_meta.find('<').unwrap_or(after_meta.len());
            let word_text = &after_meta[..next_open];
            body = &after_meta[next_open..];

            let mut parts = meta.split(',');
            let w_off = parts.next().and_then(|v| v.trim().parse::<u64>().ok());
            let w_dur = parts.next().and_then(|v| v.trim().parse::<u64>().ok());
            if let (Some(wo), Some(wd)) = (w_off, w_dur) {
                if !word_text.is_empty() {
                    full_text.push_str(word_text);
                    words.push(LyricWord {
                        start_ms: line_start.saturating_add(wo),
                        duration_ms: wd,
                        text: word_text.to_string(),
                    });
                }
            }
        }
        if !full_text.trim().is_empty() && !words.is_empty() {
            let line_idx = out.len();
            let translation = trans
                .get(line_idx)
                .filter(|t| !t.is_empty() && *t != &full_text)
                .cloned();
            out.push(LyricLine {
                time_ms: line_start,
                end_ms: line_start.saturating_add(line_dur),
                text: full_text,
                translation,
                words,
            });
        }
    }
    out.sort_by_key(|l| l.time_ms);
    out
}

/// Parses standard LRC timestamps (`[mm:ss.xx]` or `[mm:ss.xxx]`), supporting multi-tag lines.
pub fn parse_lrc(raw: &str) -> Vec<(u64, String)> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut rest = line;
        let mut stamps = Vec::new();
        while rest.starts_with('[') {
            let Some(close) = rest.find(']') else { break };
            let tag = &rest[1..close];
            if let Some(ms) = parse_lrc_timestamp(tag) {
                stamps.push(ms);
            }
            rest = &rest[close + 1..];
        }
        let text = rest.trim();
        if stamps.is_empty() || text.is_empty() {
            continue;
        }
        // Skip metadata credits like "作词 : ..." only if at 00:00? Keep normal lines clean.
        for ms in stamps {
            out.push((ms, text.to_string()));
        }
    }
    out.sort_by_key(|(ms, _)| *ms);
    out
}

fn parse_lrc_timestamp(tag: &str) -> Option<u64> {
    let (min_s, sec_part) = tag.split_once(':')?;
    let mins: u64 = min_s.trim().parse().ok()?;
    let (secs, frac_ms) = if let Some((s, frac)) = sec_part.split_once('.') {
        let secs: u64 = s.trim().parse().ok()?;
        let f = frac.trim();
        let ms = match f.len() {
            0 => 0,
            1 => f.parse::<u64>().ok()? * 100,
            2 => f.parse::<u64>().ok()? * 10,
            _ => f[..3].parse::<u64>().ok()?,
        };
        (secs, ms)
    } else {
        (sec_part.trim().parse().ok()?, 0)
    };
    Some(mins * 60_000 + secs * 1000 + frac_ms)
}

fn merge_translations(main_lines: Vec<(u64, String)>, trans_lines: Vec<(u64, String)>) -> Vec<LyricLine> {
    let len = main_lines.len();
    main_lines
        .iter()
        .enumerate()
        .map(|(idx, (ms, text))| {
            let end_ms = main_lines
                .get(idx + 1)
                .map(|(next_ms, _)| *next_ms)
                .unwrap_or_else(|| ms.saturating_add(4500));
            let translation = if trans_lines.is_empty() {
                None
            } else {
                trans_lines
                    .iter()
                    .find(|(tms, _)| tms.abs_diff(*ms) <= 90)
                    .map(|(_, t)| t.clone())
                    .filter(|t| !t.is_empty() && t != text)
            };
            let _ = len;
            LyricLine {
                time_ms: *ms,
                end_ms,
                text: text.clone(),
                translation,
                words: Vec::new(),
            }
        })
        .collect()
}

fn attach_translations(mut lines: Vec<LyricLine>, trans_lines: Vec<(u64, String)>) -> Vec<LyricLine> {
    if trans_lines.is_empty() {
        return lines;
    }
    for line in &mut lines {
        if let Some((_, t)) = trans_lines
            .iter()
            .find(|(tms, _)| tms.abs_diff(line.time_ms) <= 120)
        {
            if !t.is_empty() && t != &line.text {
                line.translation = Some(t.clone());
            }
        }
    }
    lines
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

fn norm(s: &str) -> String {
    s.to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || ('\u{4E00}'..='\u{9FFF}').contains(c))
        .collect()
}

fn has_alt_version_tag(s: &str) -> bool {
    let low = s.to_ascii_lowercase();
    [
        "live", "dj", "remix", "伴奏", "翻唱", "纯音乐", "instrumental", "cover", "ver.",
    ]
    .iter()
    .any(|tag| low.contains(tag))
}

fn score_candidate(
    playing_title: &str,
    playing_artist: &str,
    playing_dur_ms: u64,
    cand_title: &str,
    cand_artist: &str,
    cand_dur_ms: u64,
) -> i32 {
    let pt = norm(playing_title);
    let ct = norm(cand_title);
    let mut score = 0;
    if !pt.is_empty() && pt == ct {
        score += 60;
    } else if !pt.is_empty() && (ct.contains(&pt) || pt.contains(&ct)) {
        score += 34;
    } else {
        score -= 40;
    }

    // Penalize Live / DJ / Remix / Cover versions unless the playing track itself asks for them
    if has_alt_version_tag(cand_title) && !has_alt_version_tag(playing_title) {
        score -= 45;
    }

    let pa = norm(playing_artist);
    let ca = norm(cand_artist);
    if !pa.is_empty() && !ca.is_empty() {
        if pa == ca {
            score += 38;
        } else if ca.contains(&pa) || pa.contains(&ca) {
            score += 28;
        } else {
            // Hard penalty when artist clearly does not match (prevents picking cover versions)
            score -= 55;
        }
    }

    if playing_dur_ms > 5_000 && cand_dur_ms > 5_000 {
        let diff = playing_dur_ms.abs_diff(cand_dur_ms);
        if diff <= 2_000 {
            score += 35;
        } else if diff <= 4_500 {
            score += 18;
        } else if diff <= 9_000 {
            score += 4;
        } else if diff <= 20_000 {
            score -= 35;
        } else {
            score -= 60;
        }
    }
    score
}

#[cfg(windows)]
fn http_get_text(host: &str, path_and_query: &str, https: bool, extra_headers: Option<&str>) -> Option<String> {
    use std::ffi::c_void;
    use windows::{
        core::{HSTRING, PCWSTR},
        Win32::Networking::WinHttp::{
            WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
            WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpReadData,
            WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD,
            WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
        },
    };

    unsafe {
        let ua = HSTRING::from("Xotify/0.1 (Windows Desktop)");
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(h_session, 4000, 4000, 5000, 6000);

        let host_w = HSTRING::from(host);
        let port = if https { 443 } else { 80 };
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        let verb = HSTRING::from("GET");
        let path_w = HSTRING::from(path_and_query);
        let flags = if https {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let h_req = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return None;
        }

        if let Some(hdrs) = extra_headers {
            let wide: Vec<u16> = hdrs.encode_utf16().collect();
            let _ = WinHttpAddRequestHeaders(h_req, &wide, WINHTTP_ADDREQ_FLAG_ADD);
        }

        let ok = WinHttpSendRequest(h_req, None, None, 0, 0, 0).is_ok()
            && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();

        let mut body = Vec::new();
        if ok {
            loop {
                let mut avail = 0u32;
                if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                    break;
                }
                let mut chunk = vec![0u8; avail as usize];
                let mut read = 0u32;
                if WinHttpReadData(
                    h_req,
                    chunk.as_mut_ptr() as *mut c_void,
                    avail,
                    &mut read,
                )
                .is_err()
                    || read == 0
                {
                    break;
                }
                body.extend_from_slice(&chunk[..read as usize]);
                if body.len() > 512 * 1024 {
                    break;
                }
            }
        }

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if ok && !body.is_empty() {
            String::from_utf8(body).ok()
        } else {
            None
        }
    }
}

#[cfg(not(windows))]
fn http_get_text(_host: &str, _path: &str, _https: bool, _hdr: Option<&str>) -> Option<String> {
    None
}

fn search_netease_candidates(snap: &MediaSnapshot, keyword: &str, limit: usize) -> Vec<(i32, u64)> {
    let search_path = format!(
        "/api/search/get/web?s={}&type=1&offset=0&limit={limit}",
        url_encode(keyword)
    );
    let Some(raw) = http_get_text(
        "music.163.com",
        &search_path,
        true,
        Some("Referer: https://music.163.com/\r\n"),
    ) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(songs) = val["result"]["songs"].as_array() else {
        return Vec::new();
    };
    songs
        .iter()
        .filter_map(|s| {
            let id = s["id"].as_u64()?;
            let name = s["name"].as_str()?;
            let artists: String = s["artists"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|a| a["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            let dur = s["duration"].as_u64().unwrap_or(0);
            let sc = score_candidate(&snap.title, &snap.artist, snap.duration_ms, name, &artists, dur);
            Some((sc, id))
        })
        .collect()
}

fn fetch_netease(snap: &MediaSnapshot) -> Option<(i32, LyricsTrack)> {
    let mut ranked = if snap.artist.is_empty() {
        search_netease_candidates(snap, &snap.title, 25)
    } else {
        let mut r = search_netease_candidates(snap, &format!("{} {}", snap.title, snap.artist), 20);
        let best_so_far = r.iter().map(|(sc, _)| *sc).max().unwrap_or(-999);
        // NetEase often fills artist+title search with the artist's other hits; fallback to title-only
        if best_so_far < 95 {
            r.extend(search_netease_candidates(snap, &snap.title, 25));
        }
        r
    };
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen_ids = std::collections::HashSet::new();

    for (sc, id) in ranked.into_iter().filter(|(_, id)| seen_ids.insert(*id)).take(4) {
        if sc < 55 {
            break;
        }
        // Prefer NetEase lyric/v1 for exact word-by-word YRC timestamps, fallback to standard lyric
        let v1_path = format!(
            "/api/song/lyric/v1?id={id}&lv=-1&kv=-1&tv=-1&yv=-1&ytv=-1&yrv=-1&cp=false"
        );
        let std_path = format!("/api/song/lyric?id={id}&lv=-1&tv=-1");
        let lraw = http_get_text(
            "music.163.com",
            &v1_path,
            true,
            Some("Referer: https://music.163.com/\r\n"),
        )
        .or_else(|| {
            http_get_text(
                "music.163.com",
                &std_path,
                true,
                Some("Referer: https://music.163.com/\r\n"),
            )
        });
        let Some(lraw) = lraw else { continue };
        let Ok(lval) = serde_json::from_str::<Value>(&lraw) else { continue };

        let yrc_raw = lval["yrc"]["lyric"].as_str().unwrap_or_default();
        let yrc_lines = parse_yrc(yrc_raw);
        if !yrc_lines.is_empty() {
            let trans_raw = lval["ytlrc"]["lyric"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| lval["tlyric"]["lyric"].as_str())
                .unwrap_or_default();
            let trans_lines = parse_lrc(trans_raw);
            return Some((
                sc + 8, // Slight bonus for exact word-timed YRC
                LyricsTrack {
                    source: "netease-yrc".into(),
                    lines: attach_translations(yrc_lines, trans_lines),
                },
            ));
        }

        let main_raw = lval["lrc"]["lyric"].as_str().unwrap_or_default();
        let main_lines = parse_lrc(main_raw);
        if main_lines.is_empty() {
            continue;
        }
        let trans_raw = lval["tlyric"]["lyric"].as_str().unwrap_or_default();
        let trans_lines = parse_lrc(trans_raw);
        return Some((
            sc,
            LyricsTrack {
                source: "netease".into(),
                lines: merge_translations(main_lines, trans_lines),
            },
        ));
    }
    None
}

fn fetch_lrclib(snap: &MediaSnapshot) -> Option<(i32, LyricsTrack)> {
    let mut path = format!("/api/search?track_name={}", url_encode(&snap.title));
    if !snap.artist.is_empty() {
        path.push_str(&format!("&artist_name={}", url_encode(&snap.artist)));
    }
    let raw = http_get_text("lrclib.net", &path, true, None)?;
    let arr: Vec<Value> = serde_json::from_str(&raw).ok()?;
    let mut best: Option<(i32, String)> = None;
    for rec in arr {
        let Some(synced) = rec["syncedLyrics"].as_str() else { continue };
        if synced.trim().is_empty() {
            continue;
        }
        let name = rec["trackName"].as_str().unwrap_or_default();
        let artist = rec["artistName"].as_str().unwrap_or_default();
        let dur_ms = (rec["duration"].as_f64().unwrap_or(0.0) * 1000.0) as u64;
        let sc = score_candidate(&snap.title, &snap.artist, snap.duration_ms, name, artist, dur_ms);
        if sc >= 55 && best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
            best = Some((sc, synced.to_string()));
        }
    }
    let (sc, lrc) = best?;
    let lines = parse_lrc(&lrc);
    if lines.is_empty() {
        return None;
    }
    Some((
        sc,
        LyricsTrack {
            source: "lrclib".into(),
            lines: merge_translations(lines, Vec::new()),
        },
    ))
}

fn search_kugou_songs(snap: &MediaSnapshot, keyword: &str, size: usize) -> Vec<(i32, String, u64)> {
    let path = format!(
        "/api/v3/search/song?keyword={}&page=1&pagesize={size}",
        url_encode(keyword)
    );
    let Some(raw) = http_get_text("mobilecdn.kugou.com", &path, false, None) else {
        return Vec::new();
    };
    let Ok(val) = serde_json::from_str::<Value>(&raw) else {
        return Vec::new();
    };
    let Some(songs) = val["data"]["info"].as_array() else {
        return Vec::new();
    };
    songs
        .iter()
        .filter_map(|s| {
            let hash = s["hash"].as_str()?.trim().to_string();
            if hash.is_empty() {
                return None;
            }
            let name = s["songname"].as_str()?;
            let singer = s["singername"].as_str().unwrap_or_default();
            let dur_ms = s["duration"].as_u64().unwrap_or(0) * 1000;
            let sc = score_candidate(&snap.title, &snap.artist, snap.duration_ms, name, singer, dur_ms);
            Some((sc, hash, dur_ms))
        })
        .collect()
}

fn fetch_kugou(snap: &MediaSnapshot) -> Option<(i32, LyricsTrack)> {
    let mut ranked = if snap.artist.is_empty() {
        search_kugou_songs(snap, &snap.title, 20)
    } else {
        let mut r = search_kugou_songs(snap, &format!("{} {}", snap.title, snap.artist), 18);
        let best_so_far = r.iter().map(|(sc, _, _)| *sc).max().unwrap_or(-999);
        if best_so_far < 95 {
            r.extend(search_kugou_songs(snap, &snap.title, 20));
        }
        r
    };
    ranked.sort_by(|a, b| b.0.cmp(&a.0));
    let mut seen_hashes = std::collections::HashSet::new();

    for (sc, hash, dur_ms) in ranked
        .into_iter()
        .filter(|(_, h, _)| seen_hashes.insert(h.clone()))
        .take(4)
    {
        if sc < 55 {
            break;
        }
        let search_path = format!(
            "/search?ver=1&man=yes&client=pc&hash={}&duration={}",
            url_encode(&hash),
            dur_ms
        );
        let Some(sraw) = http_get_text("lyrics.kugou.com", &search_path, true, None) else {
            continue;
        };
        let Ok(sval) = serde_json::from_str::<Value>(&sraw) else { continue };
        let Some(cand) = sval["candidates"].as_array().and_then(|a| a.first()) else {
            continue;
        };
        let (Some(id), Some(key)) = (cand["id"].as_str(), cand["accesskey"].as_str()) else {
            continue;
        };
        let dl_path = format!(
            "/download?ver=1&client=pc&id={}&accesskey={}&fmt=krc&charset=utf8",
            url_encode(id),
            url_encode(key)
        );
        let Some(draw) = http_get_text("lyrics.kugou.com", &dl_path, true, None) else {
            continue;
        };
        let Ok(dval) = serde_json::from_str::<Value>(&draw) else { continue };
        let Some(b64) = dval["content"].as_str() else { continue };
        let Some(krc_text) = decrypt_krc(b64) else { continue };
        let lines = parse_krc(&krc_text);
        if lines.is_empty() {
            continue;
        }
        return Some((
            sc + 12, // Prefer exact Kugou KRC word timings (matches EchoMusic / Kugou Concept)
            LyricsTrack {
                source: "kugou-krc".into(),
                lines,
            },
        ));
    }
    None
}

/// Fetches synced lyrics using local portable cache first, then Kugou KRC + NetEase YRC + LRCLIB.
pub fn fetch_lyrics_for_track(snap: &MediaSnapshot, allow_online: bool) -> Option<LyricsTrack> {
    let key = snap.track_key();
    if let Some(cached) = load_cached_lyrics(&key) {
        return cached;
    }
    if !allow_online || snap.title.trim().is_empty() {
        return None;
    }
    let prefer_kugou = snap.app_name.to_ascii_lowercase().contains("echo")
        || snap.app_name.to_ascii_lowercase().contains("kugou")
        || has_cjk(&snap.title)
        || has_cjk(&snap.artist);

    let mut best: Option<(i32, LyricsTrack)> = None;
    fn pick_better(best: &mut Option<(i32, LyricsTrack)>, cand: Option<(i32, LyricsTrack)>) {
        if let Some((sc, tr)) = cand {
            if best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
                *best = Some((sc, tr));
            }
        }
    }

    if prefer_kugou {
        pick_better(&mut best, fetch_kugou(snap));
        if best.as_ref().map(|(sc, _)| *sc).unwrap_or(0) < 105 {
            pick_better(&mut best, fetch_netease(snap));
        }
        if best.as_ref().map(|(sc, _)| *sc).unwrap_or(0) < 90 {
            pick_better(&mut best, fetch_lrclib(snap));
        }
    } else {
        pick_better(&mut best, fetch_lrclib(snap));
        if best.as_ref().map(|(sc, _)| *sc).unwrap_or(0) < 100 {
            pick_better(&mut best, fetch_kugou(snap));
        }
        if best.as_ref().map(|(sc, _)| *sc).unwrap_or(0) < 90 {
            pick_better(&mut best, fetch_netease(snap));
        }
    }

    let result = best.map(|(_, tr)| tr);
    save_cached_lyrics(&key, result.as_ref());
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_and_multi_timestamp_lrc() {
        let raw = "[00:12.34]第一句歌词\n[00:20.5][01:05.000]副歌重复";
        let lines = parse_lrc(raw);
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0], (12340, "第一句歌词".into()));
        assert_eq!(lines[1], (20500, "副歌重复".into()));
        assert_eq!(lines[2], (65000, "副歌重复".into()));
    }

    #[test]
    fn parses_netease_yrc_word_timings() {
        let raw = "[121000,2000](121000,500,0)有(121500,500,0)没(122000,1000,0)有";
        let lines = parse_yrc(raw);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "有没有");
        assert_eq!(lines[0].words.len(), 3);
        assert_eq!(lines[0].words[1].start_ms, 121500);
        let p = lines[0].sweep_progress(121750.0);
        assert!((p - 0.5).abs() < 0.02);
    }

    #[test]
    fn parses_kugou_krc_word_timings() {
        let sample = "[offset:0]\n[12000,2400]<0,600,0>眼<600,600,0>睛<1200,1200,0>多么闪";
        let lines = parse_krc(sample);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].text, "眼睛多么闪");
        assert_eq!(lines[0].words.len(), 3);
        assert_eq!(lines[0].words[1].start_ms, 12600);
        let p = lines[0].sweep_progress(12900.0);
        assert!(p > 0.25 && p < 0.45);
    }

    #[test]
    fn prefers_exact_artist_and_duration_over_cover() {
        let cover = score_candidate(
            "萨拉热窝的罗密欧与茱丽叶",
            "郑秀文",
            263_000,
            "萨拉热窝的罗密欧与茱丽叶",
            "李逸朗 蒋雅文",
            253_154,
        );
        let original = score_candidate(
            "萨拉热窝的罗密欧与茱丽叶",
            "郑秀文",
            263_000,
            "萨拉热窝的罗密欧与茱丽叶",
            "郑秀文",
            262_813,
        );
        let live = score_candidate(
            "萨拉热窝的罗密欧与茱丽叶",
            "郑秀文",
            263_000,
            "萨拉热窝的罗密欧与茱丽叶 (Live)",
            "郑秀文",
            294_521,
        );
        assert!(original > 110);
        assert!(cover < 55);
        assert!(live < original);
    }
}
