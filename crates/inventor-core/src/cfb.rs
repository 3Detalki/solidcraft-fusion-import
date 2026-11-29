//! A minimal reader for OLE2 compound files (the public MS-CFB layout): enough to list the
//! streams of a file held in memory and return their bytes.

use crate::Error;

const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const END: u32 = 0xFFFF_FFFE;
const FREE: u32 = 0xFFFF_FFFF;
const MAX_STREAM: u64 = 512 << 20;

/// One stream of a compound file: its path (`Storage/Sub/Name`) and bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Stream {
    pub path: String,
    pub data: Vec<u8>,
}

fn bad(what: &str) -> Error {
    Error::Format(format!("not a readable compound file: {what}"))
}

fn u16_at(d: &[u8], at: usize) -> Result<u16, Error> {
    d.get(at..at + 2)
        .map(|b| u16::from_le_bytes([b[0], b[1]]))
        .ok_or_else(|| bad("truncated"))
}

fn u32_at(d: &[u8], at: usize) -> Result<u32, Error> {
    d.get(at..at + 4)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        .ok_or_else(|| bad("truncated"))
}

struct File<'a> {
    data: &'a [u8],
    sector: usize,
    fat: Vec<u32>,
}

impl File<'_> {
    fn sector_bytes(&self, id: u32) -> Result<&[u8], Error> {
        let start = (id as usize + 1)
            .checked_mul(self.sector)
            .ok_or_else(|| bad("sector number"))?;
        self.data
            .get(start..start + self.sector)
            .ok_or_else(|| bad("sector past the end"))
    }

    /// The bytes of a chain of sectors, cut to `size` when given.
    fn chain(&self, first: u32, size: Option<u64>) -> Result<Vec<u8>, Error> {
        let mut out = Vec::new();
        let mut id = first;
        let mut steps = 0usize;
        while id != END && id != FREE {
            out.extend_from_slice(self.sector_bytes(id)?);
            if let Some(size) = size {
                if out.len() as u64 >= size {
                    break;
                }
            }
            id = *self
                .fat
                .get(id as usize)
                .ok_or_else(|| bad("sector chain leaves the table"))?;
            steps += 1;
            if steps > self.fat.len() {
                return Err(bad("sector chain loops"));
            }
        }
        if let Some(size) = size {
            if (out.len() as u64) < size {
                return Err(bad("stream shorter than its size"));
            }
            out.truncate(size as usize);
        }
        Ok(out)
    }
}

/// All streams of the compound file in `data`.
pub fn streams(data: &[u8]) -> Result<Vec<Stream>, Error> {
    streams_where(data, &mut |_| true)
}

/// The streams of the compound file in `data` whose path `keep` accepts; `keep` is asked for
/// every stream, so it also learns the paths of those it leaves out.
pub fn streams_where(
    data: &[u8],
    keep: &mut dyn FnMut(&str) -> bool,
) -> Result<Vec<Stream>, Error> {
    streams_of(data, keep).map_err(|e| match e {
        // a chain that fails in a file whose sectors are mostly zeros: the file was cut or wiped
        Error::Format(why) if !why.contains("signature") && data.len() >= 1024 => {
            // the run of zeros at its end, in whole sectors of 512 bytes
            let tail = data
                .chunks(512)
                .rev()
                .take_while(|c| c.iter().all(|&b| b == 0))
                .count();
            let sectors = data.chunks(512).count();
            if tail >= 64 || tail * 2 > sectors {
                let from = (sectors - tail) * 512;
                Error::Format(format!(
                    "{why} (the file is damaged: zeros from byte {from} to its end, {} bytes)",
                    data.len()
                ))
            } else {
                Error::Format(why)
            }
        }
        e => e,
    })
}

fn streams_of(data: &[u8], keep: &mut dyn FnMut(&str) -> bool) -> Result<Vec<Stream>, Error> {
    if data.len() < 512 || data[..8] != MAGIC {
        // what the file is instead, when that is plain from its first bytes (FORMAT.md
        // "Files that are no Inventor file")
        let why = if data.starts_with(&[0, 5, 0x16, 7]) {
            "no compound file signature: a macOS resource fork (AppleDouble), not the file itself"
        } else if !data.is_empty() && data.iter().all(|&b| b == 0) {
            "no compound file signature: the file is all zeros (damaged)"
        } else if data.len() >= 512 && data[..512].iter().all(|&b| b == 0) {
            "no compound file signature: the header is zeros (damaged)"
        } else {
            "no compound file signature"
        };
        return Err(bad(why));
    }
    let shift = u16_at(data, 30)?;
    let mini_shift = u16_at(data, 32)?;
    if !(9..=16).contains(&shift) || mini_shift >= shift {
        return Err(bad("sector size"));
    }
    let sector = 1usize << shift;
    let mini = 1usize << mini_shift;
    let first_dir = u32_at(data, 48)?;
    let cutoff = u32_at(data, 56)? as u64;
    let first_minifat = u32_at(data, 60)?;
    let mut difat_sector = u32_at(data, 68)?;

    // the table of sectors that hold the allocation table
    let mut fat_sectors = Vec::new();
    for i in 0..109 {
        let id = u32_at(data, 76 + 4 * i)?;
        if id != FREE && id != END {
            fat_sectors.push(id);
        }
    }
    let mut file = File {
        data,
        sector,
        fat: Vec::new(),
    };
    let mut guard = 0;
    while difat_sector != END && difat_sector != FREE {
        let bytes = file.sector_bytes(difat_sector)?;
        for i in 0..sector / 4 - 1 {
            let id = u32_at(bytes, 4 * i)?;
            if id != FREE && id != END {
                fat_sectors.push(id);
            }
        }
        difat_sector = u32_at(bytes, sector - 4)?;
        guard += 1;
        if guard > data.len() / sector {
            return Err(bad("allocation table loops"));
        }
    }
    let mut fat = Vec::with_capacity(fat_sectors.len() * sector / 4);
    for id in fat_sectors {
        let bytes = file.sector_bytes(id)?;
        fat.extend(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        );
    }
    file.fat = fat;

    let dir = file.chain(first_dir, None)?;
    let entries = dir.len() / 128;
    if entries == 0 {
        return Err(bad("no directory"));
    }
    struct Entry {
        name: String,
        kind: u8,
        left: u32,
        right: u32,
        child: u32,
        start: u32,
        size: u64,
    }
    let mut list = Vec::with_capacity(entries);
    for i in 0..entries {
        let e = &dir[i * 128..(i + 1) * 128];
        let len = (u16_at(e, 64)? as usize).min(64);
        let units: Vec<u16> = e[..len.saturating_sub(2)]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let mut size = u32_at(e, 120)? as u64;
        if shift > 9 {
            size |= (u32_at(e, 124)? as u64) << 32;
        }
        list.push(Entry {
            name: String::from_utf16_lossy(&units),
            kind: e[66],
            left: u32_at(e, 68)?,
            right: u32_at(e, 72)?,
            child: u32_at(e, 76)?,
            start: u32_at(e, 116)?,
            size,
        });
    }
    if list[0].size > MAX_STREAM {
        return Err(bad("mini stream too large"));
    }
    let mini_stream = file
        .chain(list[0].start, Some(list[0].size))
        .unwrap_or_default();
    let minifat: Vec<u32> = if first_minifat == END || first_minifat == FREE {
        Vec::new()
    } else {
        file.chain(first_minifat, None)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect()
    };

    // walk the directory tree: siblings hang off `left` and `right`, children off `child`
    let mut out = Vec::new();
    let mut seen = vec![false; entries];
    let mut stack: Vec<(u32, String)> = vec![(list[0].child, String::new())];
    while let Some((id, prefix)) = stack.pop() {
        let Some(e) = list.get(id as usize) else {
            continue;
        };
        if std::mem::replace(&mut seen[id as usize], true) {
            return Err(bad("directory loops"));
        }
        stack.push((e.left, prefix.clone()));
        stack.push((e.right, prefix.clone()));
        let path = if prefix.is_empty() {
            e.name.clone()
        } else {
            format!("{prefix}/{}", e.name)
        };
        match e.kind {
            1 => stack.push((e.child, path)),
            2 => {
                if !keep(&path) {
                    continue;
                }
                if e.size > MAX_STREAM {
                    return Err(bad("stream too large"));
                }
                let data = if e.size < cutoff {
                    let mut bytes = Vec::with_capacity(e.size as usize);
                    let mut id = e.start;
                    let mut steps = 0;
                    while (bytes.len() as u64) < e.size {
                        let start = id as usize * mini;
                        bytes.extend_from_slice(
                            mini_stream
                                .get(start..start + mini)
                                .ok_or_else(|| bad("mini sector past the end"))?,
                        );
                        id = *minifat
                            .get(id as usize)
                            .ok_or_else(|| bad("mini chain leaves the table"))?;
                        steps += 1;
                        if steps > minifat.len() + 1 {
                            return Err(bad("mini chain loops"));
                        }
                    }
                    bytes.truncate(e.size as usize);
                    bytes
                } else {
                    file.chain(e.start, Some(e.size))?
                };
                out.push(Stream { path, data });
            }
            _ => {}
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn what_a_file_is_instead() {
        let why = |d: &[u8]| streams_where(d, &mut |_| true).unwrap_err().to_string();
        let mut fork = vec![0, 5, 0x16, 7, 0, 2, 0, 0];
        fork.extend_from_slice(b"Mac OS X        ");
        fork.resize(4096, 0);
        assert!(
            why(&fork).contains("a macOS resource fork (AppleDouble)"),
            "{}",
            why(&fork)
        );
        assert!(why(&[0u8; 65536]).ends_with("the file is all zeros (damaged)"));
        // the header of a file whose other sectors are zeros: its chains lead nowhere
        let built = build(&[("RSeStorage/RSeDb", &[1u8; 5000])]);
        let mut cut = built[..512].to_vec();
        cut.resize(2048, 0);
        assert!(
            why(&cut)
                .ends_with("(the file is damaged: zeros from byte 512 to its end, 2048 bytes)"),
            "{}",
            why(&cut)
        );
        assert!(
            !why(&built[..1024]).contains("damaged"),
            "{}",
            why(&built[..1024])
        );
    }

    /// A compound file with 512-byte sectors holding the given streams (all in regular sectors or
    /// the mini stream as their size demands), nested by the `/` in their paths one level deep.
    pub(crate) fn build(streams: &[(&str, &[u8])]) -> Vec<u8> {
        // directory: root, one storage per distinct first path part, then the streams
        struct E {
            name: String,
            kind: u8,
            child: u32,
            right: u32,
            start: u32,
            size: u32,
        }
        let mut entries = vec![E {
            name: "Root Entry".into(),
            kind: 5,
            child: FREE,
            right: FREE,
            start: END,
            size: 0,
        }];
        let mut sectors: Vec<Vec<u8>> = Vec::new(); // regular sectors after the FAT and the directory
        let mut mini = Vec::new();
        let mut mini_fat: Vec<u32> = Vec::new();
        let mut chains: Vec<(usize, usize)> = Vec::new(); // (first data sector index, count) per regular stream
        let mut storages: Vec<(String, usize)> = Vec::new();
        for (path, data) in streams {
            let (folder, name) = path
                .split_once('/')
                .map_or((None, *path), |(f, n)| (Some(f), n));
            let mut e = E {
                name: name.into(),
                kind: 2,
                child: FREE,
                right: FREE,
                start: END,
                size: data.len() as u32,
            };
            if data.len() < 4096 {
                e.start = mini_fat.len() as u32;
                let n = data.len().div_ceil(64).max(1);
                for i in 0..n {
                    mini_fat.push(if i + 1 == n {
                        END
                    } else {
                        (mini_fat.len() + 1) as u32
                    });
                }
                mini.extend_from_slice(data);
                mini.resize(mini.len().div_ceil(64) * 64, 0);
            } else {
                let n = data.len().div_ceil(512);
                e.start = 0x8000_0000 | chains.len() as u32; // patched below
                chains.push((sectors.len(), n));
                for c in data.chunks(512) {
                    let mut s = c.to_vec();
                    s.resize(512, 0);
                    sectors.push(s);
                }
            }
            let id = entries.len() as u32;
            let parent = match folder {
                None => 0,
                Some(f) => match storages.iter().find(|(n, _)| n == f) {
                    Some((_, i)) => *i,
                    None => {
                        // the storage takes this slot; the stream goes after it
                        entries.push(E {
                            name: f.into(),
                            kind: 1,
                            child: FREE,
                            right: FREE,
                            start: 0,
                            size: 0,
                        });
                        storages.push((f.into(), id as usize));
                        let r = entries[0].child;
                        entries[0].child = id;
                        entries[id as usize].right = r;
                        id as usize
                    }
                },
            };
            let id = entries.len() as u32;
            e.right = entries[parent].child;
            entries[parent].child = id;
            entries.push(e);
        }
        // layout: sector 0 FAT, 1.. directory, then mini FAT, mini stream, data
        let dir_sectors = (entries.len() * 128).div_ceil(512);
        let minifat_sectors = (mini_fat.len() * 4).div_ceil(512);
        let mini_sectors = mini.len().div_ceil(512);
        let first_minifat = 1 + dir_sectors;
        let first_mini = first_minifat + minifat_sectors;
        let first_data = first_mini + mini_sectors;
        let total = first_data + sectors.len();
        assert!(total <= 128, "test builder handles one FAT sector");
        let mut fat = vec![FREE; 128];
        fat[0] = 0xFFFF_FFFD;
        let mut link = |first: usize, n: usize| {
            for i in 0..n {
                fat[first + i] = if i + 1 == n {
                    END
                } else {
                    (first + i + 1) as u32
                };
            }
        };
        link(1, dir_sectors);
        link(first_minifat, minifat_sectors);
        link(first_mini, mini_sectors);
        for (first, n) in &chains {
            link(first_data + first, *n);
        }
        entries[0].start = if mini_sectors > 0 {
            first_mini as u32
        } else {
            END
        };
        entries[0].size = mini.len() as u32;
        for e in entries.iter_mut() {
            if e.kind == 2 && e.start & 0x8000_0000 != 0 && e.start != END {
                e.start = (first_data + chains[(e.start & 0x7FFF_FFFF) as usize].0) as u32;
            }
        }
        let mut out = vec![0u8; 512];
        out[..8].copy_from_slice(&MAGIC);
        out[24..26].copy_from_slice(&0x3Eu16.to_le_bytes());
        out[26..28].copy_from_slice(&3u16.to_le_bytes());
        out[28..30].copy_from_slice(&0xFFFEu16.to_le_bytes());
        out[30..32].copy_from_slice(&9u16.to_le_bytes());
        out[32..34].copy_from_slice(&6u16.to_le_bytes());
        out[44..48].copy_from_slice(&1u32.to_le_bytes());
        out[48..52].copy_from_slice(&1u32.to_le_bytes());
        out[56..60].copy_from_slice(&4096u32.to_le_bytes());
        out[60..64].copy_from_slice(
            &(if minifat_sectors > 0 {
                first_minifat as u32
            } else {
                END
            })
            .to_le_bytes(),
        );
        out[64..68].copy_from_slice(&(minifat_sectors as u32).to_le_bytes());
        out[68..72].copy_from_slice(&END.to_le_bytes());
        out[76..80].copy_from_slice(&0u32.to_le_bytes());
        for i in 1..109 {
            out[76 + 4 * i..80 + 4 * i].copy_from_slice(&FREE.to_le_bytes());
        }
        for v in &fat {
            out.extend_from_slice(&v.to_le_bytes());
        }
        let mut dir = Vec::new();
        for e in &entries {
            let mut b = [0u8; 128];
            let units: Vec<u16> = e.name.encode_utf16().collect();
            for (i, u) in units.iter().enumerate() {
                b[2 * i..2 * i + 2].copy_from_slice(&u.to_le_bytes());
            }
            b[64..66].copy_from_slice(&((units.len() as u16 + 1) * 2).to_le_bytes());
            b[66] = e.kind;
            b[68..72].copy_from_slice(&FREE.to_le_bytes());
            b[72..76].copy_from_slice(&e.right.to_le_bytes());
            b[76..80].copy_from_slice(&e.child.to_le_bytes());
            b[116..120].copy_from_slice(&e.start.to_le_bytes());
            b[120..124].copy_from_slice(&e.size.to_le_bytes());
            dir.extend_from_slice(&b);
        }
        dir.resize(dir_sectors * 512, 0);
        out.extend_from_slice(&dir);
        let mut mf: Vec<u8> = mini_fat.iter().flat_map(|v| v.to_le_bytes()).collect();
        mf.resize(minifat_sectors * 512, 0xFF);
        out.extend_from_slice(&mf);
        mini.resize(mini_sectors * 512, 0);
        out.extend_from_slice(&mini);
        for s in sectors {
            out.extend_from_slice(&s);
        }
        out
    }

    #[test]
    fn reads_small_and_large_streams_in_storages() {
        let big: Vec<u8> = (0..9000u32).map(|i| (i % 251) as u8).collect();
        let file = build(&[("A/small", b"hello"), ("A/big", &big), ("top", b"x")]);
        let mut got = streams(&file).unwrap();
        got.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(got.len(), 3);
        assert_eq!(
            got[0],
            Stream {
                path: "A/big".into(),
                data: big
            }
        );
        assert_eq!(
            got[1],
            Stream {
                path: "A/small".into(),
                data: b"hello".to_vec()
            }
        );
        assert_eq!(
            got[2],
            Stream {
                path: "top".into(),
                data: b"x".to_vec()
            }
        );
    }

    #[test]
    fn refuses_other_files() {
        assert!(streams(b"PK\x03\x04").is_err());
        assert!(streams(&[0u8; 600]).is_err());
    }
}
