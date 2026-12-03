//! The members of a ZIP archive held in memory, as far as a Fusion file needs them
//! (docs/fusion/FORMAT.md "The container"): stored, deflated (method 8) or Zstandard
//! (method 93) members, no ZIP64, no encryption.

use std::io::Read;

/// No member of a design comes near this; it keeps a damaged file from asking for all memory.
const MAX_UNPACKED: usize = 512 << 20;

/// One member as the central directory lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Member {
    pub name: String,
    method: u16,
    packed: usize,
    unpacked: usize,
    header: usize,
}

impl Member {
    /// The bytes the member unpacks to, as the directory says.
    pub fn unpacked(&self) -> usize {
        self.unpacked
    }
}

fn u16_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) as usize)
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// The members of the archive `data`, in the order of its central directory.
pub fn members(data: &[u8]) -> Result<Vec<Member>, String> {
    let short = || "the ZIP directory is cut off".to_string();
    // the end record: its signature, the last one in the file (a comment may follow it)
    let end = (0..=data.len().saturating_sub(22))
        .rev()
        .take(1 << 16)
        .find(|&at| data[at..].starts_with(b"PK\x05\x06"))
        .ok_or("no ZIP archive (no end record)")?;
    let count = u16_at(data, end + 10).ok_or_else(short)?;
    let mut at = u32_at(data, end + 16).ok_or_else(short)?;
    if count == 0xFFFF || at == 0xFFFF_FFFF {
        return Err("a ZIP64 archive is not read".into());
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        if !data.get(at..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) {
            return Err(short());
        }
        let name_len = u16_at(data, at + 28).ok_or_else(short)?;
        let extra = u16_at(data, at + 30).ok_or_else(short)?;
        let comment = u16_at(data, at + 32).ok_or_else(short)?;
        let name = data.get(at + 46..at + 46 + name_len).ok_or_else(short)?;
        out.push(Member {
            name: String::from_utf8_lossy(name).into_owned(),
            method: u16_at(data, at + 10).ok_or_else(short)? as u16,
            packed: u32_at(data, at + 20).ok_or_else(short)?,
            unpacked: u32_at(data, at + 24).ok_or_else(short)?,
            header: u32_at(data, at + 42).ok_or_else(short)?,
        });
        at += 46 + name_len + extra + comment;
    }
    Ok(out)
}

/// The bytes of `member` of the archive `data`, unpacked.
pub fn read(data: &[u8], member: &Member) -> Result<Vec<u8>, String> {
    let name = &member.name;
    let short = || format!("{name}: the member is cut off");
    let at = member.header;
    if !data.get(at..).is_some_and(|d| d.starts_with(b"PK\x03\x04")) {
        return Err(short());
    }
    let start = at
        + 30
        + u16_at(data, at + 26).ok_or_else(short)?
        + u16_at(data, at + 28).ok_or_else(short)?;
    let packed = data.get(start..start + member.packed).ok_or_else(short)?;
    if member.unpacked > MAX_UNPACKED {
        return Err(format!(
            "{name}: {} bytes unpacked is too large",
            member.unpacked
        ));
    }
    let out = match member.method {
        0 => packed.to_vec(),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(packed, member.unpacked)
            .map_err(|e| format!("{name}: deflate stream: {e}"))?,
        93 => {
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(packed)
                .map_err(|e| format!("{name}: Zstandard stream: {e}"))?;
            let mut out = Vec::with_capacity(member.unpacked);
            decoder
                .by_ref()
                .take(member.unpacked as u64 + 1)
                .read_to_end(&mut out)
                .map_err(|e| format!("{name}: Zstandard stream: {e}"))?;
            out
        }
        other => return Err(format!("{name}: ZIP method {other} is not read")),
    };
    if out.len() != member.unpacked {
        return Err(format!(
            "{name}: unpacks to {} bytes, the directory says {}",
            out.len(),
            member.unpacked
        ));
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// An archive of stored members, as a ZIP writer lays it out.
    pub(crate) fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (name, bytes) in files {
            let at = out.len() as u32;
            let sizes = [bytes.len() as u32; 2];
            let mut fixed = vec![0u8; 26];
            fixed[14..18].copy_from_slice(&sizes[0].to_le_bytes());
            fixed[18..22].copy_from_slice(&sizes[1].to_le_bytes());
            fixed[22..24].copy_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&fixed);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(bytes);
            directory.extend_from_slice(b"PK\x01\x02\0\0");
            directory.extend_from_slice(&fixed);
            directory.extend_from_slice(&[0u8; 10]);
            directory.extend_from_slice(&at.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn stored_members_come_back_by_name() {
        let data = archive(&[("a/one.smb", b"first"), ("two", b"")]);
        let all = members(&data).unwrap();
        assert_eq!(
            all.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["a/one.smb", "two"]
        );
        assert_eq!(read(&data, &all[0]).unwrap(), b"first");
        assert_eq!(read(&data, &all[1]).unwrap(), b"");
        assert!(members(b"not an archive at all, just text").is_err());
        assert!(members(&data[..data.len() - 30]).is_err());
    }
}
