//! Small media metadata helpers: EXIF capture date for JPEG files and
//! modified-date helpers. No external crate.

use std::path::Path;
use std::time::UNIX_EPOCH;

/// Local date `YYYY-MM-DD` from a file's modified time.
pub fn modified_date(path: &Path) -> Option<String> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let millis = modified.duration_since(UNIX_EPOCH).ok()?.as_millis() as i64;
    let timestamp = jiff::Timestamp::from_millisecond(millis).ok()?;
    let date = timestamp
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .date();
    Some(format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month(),
        date.day()
    ))
}

fn read_u16(data: &[u8], offset: usize, little: bool) -> Option<u16> {
    let bytes = data.get(offset..offset + 2)?;
    Some(if little {
        u16::from_le_bytes([bytes[0], bytes[1]])
    } else {
        u16::from_be_bytes([bytes[0], bytes[1]])
    })
}

fn read_u32(data: &[u8], offset: usize, little: bool) -> Option<u32> {
    let bytes = data.get(offset..offset + 4)?;
    Some(if little {
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    } else {
        u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
    })
}

fn find_datetime_in_ifd(data: &[u8], ifd_offset: usize, little: bool) -> Option<String> {
    let count = read_u16(data, ifd_offset, little)? as usize;
    for index in 0..count {
        let entry = ifd_offset + 2 + index * 12;
        let tag = read_u16(data, entry, little)?;
        let kind = read_u16(data, entry + 2, little)?;
        let count = read_u32(data, entry + 4, little)? as usize;
        let value_offset = read_u32(data, entry + 8, little)? as usize;
        if tag == 0x8769 {
            // Exif IFD pointer; value is stored directly in this field.
            let sub = if little {
                read_u32(data, entry + 8, true)? as usize
            } else {
                read_u32(data, entry + 8, false)? as usize
            };
            let _ = value_offset;
            if let Some(found) = find_datetime_in_ifd(data, sub, little) {
                return Some(found);
            }
        }
        if tag == 0x9003 && kind == 2 && count >= 10 {
            let start = if count <= 4 {
                entry + 8
            } else {
                read_u32(data, entry + 8, little)? as usize
            };
            let end = start.checked_add(count)?;
            let raw = data.get(start..end)?;
            let text = std::str::from_utf8(raw).ok()?.trim_matches('\0').trim();
            let date_part = text.split_whitespace().next()?;
            let mut pieces = date_part.split('-');
            let year = pieces.next()?;
            let month = pieces.next()?;
            let day = pieces.next()?;
            if year.len() == 4
                && month.len() == 2
                && day.len() == 2
                && year.chars().all(|c| c.is_ascii_digit())
                && month.chars().all(|c| c.is_ascii_digit())
                && day.chars().all(|c| c.is_ascii_digit())
            {
                return Some(format!("{year}-{month}-{day}"));
            }
        }
    }
    None
}

fn exif_date_from_jpeg(data: &[u8]) -> Option<String> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut offset = 2usize;
    let mut segments = 0usize;
    while offset + 4 <= data.len() && segments < 64 {
        segments += 1;
        if data[offset] != 0xFF {
            return None;
        }
        let mut marker = data[offset + 1];
        while marker == 0xFF && offset + 2 < data.len() {
            offset += 1;
            marker = data[offset + 1];
        }
        offset += 2;
        if marker == 0xD9 || marker == 0xDA {
            return None;
        }
        let length = read_u16(data, offset, false)? as usize;
        if length < 2 {
            return None;
        }
        let payload_start = offset + 2;
        let payload_end = offset.checked_add(length)?;
        if payload_end > data.len() {
            return None;
        }
        if marker == 0xE1 {
            let payload = data.get(payload_start..payload_end)?;
            if payload.starts_with(b"Exif\0\0") {
                let tiff = payload.get(6..)?;
                let little = match tiff.get(0..2)? {
                    b"II" => true,
                    b"MM" => false,
                    _ => return None,
                };
                if read_u16(tiff, 2, little)? != 42 {
                    return None;
                }
                let ifd0 = read_u32(tiff, 4, little)? as usize;
                return find_datetime_in_ifd(tiff, ifd0, little);
            }
        }
        offset = payload_end;
    }
    None
}

/// Capture date `YYYY-MM-DD` from JPEG EXIF DateTimeOriginal when present.
/// Reads at most 1 MiB and never panics on malformed data.
pub fn exif_date(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut read = 0usize;
    loop {
        let chunk = file.read(&mut buffer[read..]).ok()?;
        if chunk == 0 {
            break;
        }
        read += chunk;
        if read == buffer.len() {
            break;
        }
    }
    exif_date_from_jpeg(&buffer[..read])
}

/// EXIF date with fallback to modified time.
pub fn capture_date(path: &Path, prefer_exif: bool) -> Option<String> {
    if prefer_exif && let Some(date) = exif_date(path) {
        return Some(date);
    }
    modified_date(path)
}

#[cfg(test)]
pub(crate) fn fake_jpeg_with_exif(date: &str) -> Vec<u8> {
    // TIFF little-endian: header, IFD0 with Exif pointer, then Exif IFD with
    // DateTimeOriginal ASCII value.
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"II");
    tiff.extend_from_slice(&42u16.to_le_bytes());
    tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 at 8
    tiff.extend_from_slice(&1u16.to_le_bytes()); // one entry
    tiff.extend_from_slice(&0x8769u16.to_le_bytes());
    tiff.extend_from_slice(&4u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&26u32.to_le_bytes()); // Exif IFD at 26
    tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD
    // Exif IFD at offset 26
    assert_eq!(tiff.len(), 26);
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x9003u16.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    let value = format!("{date} 12:34:56");
    tiff.extend_from_slice(&((value.len() + 1) as u32).to_le_bytes());
    tiff.extend_from_slice(&44u32.to_le_bytes()); // value at offset 44
    tiff.extend_from_slice(&0u32.to_le_bytes()); // next IFD
    assert_eq!(tiff.len(), 44);
    tiff.extend_from_slice(value.as_bytes());
    tiff.push(0);
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&tiff);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&payload);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    jpeg
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_exif_datetime_original_and_rejects_bad_data() {
        let dir = std::env::temp_dir().join(format!("ittai-meda-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let good = dir.join("photo.jpg");
        std::fs::write(&good, fake_jpeg_with_exif("2024-07-04")).unwrap();
        assert_eq!(exif_date(&good).as_deref(), Some("2024-07-04"));
        let bad = dir.join("bad.jpg");
        std::fs::write(&bad, [0xFFu8, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF]).unwrap();
        assert!(exif_date(&bad).is_none());
        let text = dir.join("notes.txt");
        std::fs::write(&text, "not an image").unwrap();
        assert!(exif_date(&text).is_none());
        let modified = modified_date(&text).unwrap();
        assert_eq!(modified.len(), 10);
        assert_eq!(
            capture_date(&text, true).as_deref(),
            Some(modified.as_str())
        );
        assert_eq!(capture_date(&good, true).as_deref(), Some("2024-07-04"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
