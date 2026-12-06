//! 持久化格式：magic | version | roots | dirs | count | blob | offsets | crc32。
//!
//! 加载侧对一切头部计数做上界校验，并用 CRC32 校验整体完整性；
//! 损坏的缓存只会被拒绝（触发重建），不会 panic 或巨额分配。

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

use super::{roots_match, DirMeta, Index, Mtime, RootMeta, MAGIC, VERSION};
use crate::config::Config;

/// CRC32（IEEE 802.3，反射多项式 0xEDB88320）。
fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn push_path_mtime(buf: &mut Vec<u8>, path: &Path, mtime: Option<Mtime>) {
    let p = path.to_string_lossy();
    buf.extend_from_slice(&(p.len() as u32).to_le_bytes());
    buf.extend_from_slice(p.as_bytes());
    match mtime {
        Some((secs, nanos)) => {
            buf.push(1u8);
            buf.extend_from_slice(&secs.to_le_bytes());
            buf.extend_from_slice(&nanos.to_le_bytes());
        }
        None => buf.push(0u8),
    }
}

fn read_path_mtime(r: &mut impl Read, file_len: u64) -> Option<(PathBuf, Option<Mtime>)> {
    let plen = read_u32(r)? as usize;
    if plen as u64 > file_len {
        return None;
    }
    let mut pb = vec![0u8; plen];
    r.read_exact(&mut pb).ok()?;
    let p = String::from_utf8(pb).ok()?;
    let has = read_u8(r)?;
    let mtime = if has == 1 {
        let secs = read_i64(r)?;
        let nanos = read_u32(r)?;
        Some((secs, nanos))
    } else {
        None
    };
    Some((PathBuf::from(p), mtime))
}

impl Index {
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        self.save_cancellable(path, None)
    }

    /// 落盘；`cancel` 在 rename 之前再检查一次，避免旧构建覆盖新缓存。
    pub fn save_cancellable(
        &self,
        path: &Path,
        cancel: Option<&AtomicBool>,
    ) -> std::io::Result<()> {
        static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("{}.{}.tmp", std::process::id(), seq));

        if let Err(e) = self.write_to(&tmp) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        // 写完后、提交前再确认未被取消
        if cancel.map(|c| c.load(Ordering::Relaxed)).unwrap_or(false) {
            let _ = std::fs::remove_file(&tmp);
            return Ok(());
        }
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        Ok(())
    }

    fn write_to(&self, tmp: &Path) -> std::io::Result<()> {
        let mut buf: Vec<u8> = Vec::with_capacity(64 + self.blob.len() + self.offsets.len() * 4);
        buf.extend_from_slice(MAGIC);
        buf.extend_from_slice(&VERSION.to_le_bytes());

        buf.extend_from_slice(&(self.roots.len() as u32).to_le_bytes());
        for r in &self.roots {
            push_path_mtime(&mut buf, &r.path, r.mtime);
        }

        buf.extend_from_slice(&(self.dirs.len() as u32).to_le_bytes());
        for d in &self.dirs {
            push_path_mtime(&mut buf, &d.path, d.mtime);
        }

        buf.extend_from_slice(&(self.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(self.blob.len() as u64).to_le_bytes());
        buf.extend_from_slice(self.blob.as_bytes());
        for o in &self.offsets {
            buf.extend_from_slice(&o.to_le_bytes());
        }

        let crc = crc32(&buf);
        buf.extend_from_slice(&crc.to_le_bytes());

        let mut f = File::create(tmp)?;
        f.write_all(&buf)?;
        f.sync_all()?;
        Ok(())
    }

    /// 尝试加载缓存。缓存缺失/损坏/版本不符/CRC 不符/搜索根 mtime 变化 → 返回 None（调用方应重建）。
    pub fn try_load(path: &Path, config: &Config) -> Option<Self> {
        let t0 = Instant::now();
        let mut f = File::open(path).ok()?;
        let file_len = f.metadata().ok()?.len();
        // 读取实际文件大小（不受头部谎报影响），再整体校验 CRC
        let mut data = Vec::with_capacity(file_len as usize);
        f.read_to_end(&mut data).ok()?;
        if data.len() < 4 {
            return None;
        }
        let (payload, tail) = data.split_at(data.len() - 4);
        let stored = u32::from_le_bytes(tail.try_into().ok()?);
        if crc32(payload) != stored {
            return None;
        }
        let file_len = payload.len() as u64;
        let mut r = std::io::Cursor::new(payload);

        let mut magic = [0u8; 4];
        r.read_exact(&mut magic).ok()?;
        if &magic != MAGIC {
            return None;
        }
        if read_u32(&mut r)? != VERSION {
            return None;
        }

        // 头部计数一律先做上界检查，避免被损坏/伪造的头部诱导巨额分配
        let rc = read_u32(&mut r)? as usize;
        if rc > 64 {
            return None;
        }
        let mut roots = Vec::with_capacity(rc);
        for _ in 0..rc {
            let (p, mtime) = read_path_mtime(&mut r, file_len)?;
            roots.push(RootMeta { path: p, mtime });
        }
        if !roots_match(&roots, config) {
            return None;
        }

        let dc = read_u32(&mut r)? as usize;
        if dc as u64 > file_len {
            return None;
        }
        let mut dirs = Vec::with_capacity(dc);
        for _ in 0..dc {
            let (p, mtime) = read_path_mtime(&mut r, file_len)?;
            dirs.push(DirMeta { path: p, mtime });
        }

        let count = read_u32(&mut r)? as usize;
        let blob_len = read_u64(&mut r)? as usize;
        if blob_len as u64 > file_len || count > blob_len {
            return None;
        }
        let mut blob_bytes = vec![0u8; blob_len];
        r.read_exact(&mut blob_bytes).ok()?;
        let blob = String::from_utf8(blob_bytes).ok()?;

        let mut offsets = Vec::with_capacity(count + 1);
        for _ in 0..(count + 1) {
            offsets.push(read_u32(&mut r)?);
        }
        // 端点、单调递增、字符边界三重校验：任一不满足都会让 path() 切片 panic
        if offsets[0] != 0 || offsets.last().copied() != Some(blob.len() as u32) {
            return None;
        }
        let mut prev = 0u32;
        for (i, &o) in offsets.iter().enumerate() {
            if i > 0 && o <= prev {
                return None;
            }
            if !blob.is_char_boundary(o as usize) {
                return None;
            }
            prev = o;
        }

        let blob_lower = blob.to_ascii_lowercase();
        Some(Self {
            blob,
            blob_lower,
            offsets,
            build_ms: 0,
            load_ms: t0.elapsed().as_millis(),
            from_cache: true,
            roots,
            dirs,
        })
    }
}

/// 读取 N 个小端字节；失败返回 None（缓存损坏时由调用方回退重建）。
fn read_le<const N: usize, R: Read>(r: &mut R) -> Option<[u8; N]> {
    let mut b = [0u8; N];
    r.read_exact(&mut b).ok()?;
    Some(b)
}

fn read_u8<R: Read>(r: &mut R) -> Option<u8> {
    Some(read_le::<1, _>(r)?[0])
}

fn read_u32<R: Read>(r: &mut R) -> Option<u32> {
    Some(u32::from_le_bytes(read_le::<4, _>(r)?))
}

fn read_u64<R: Read>(r: &mut R) -> Option<u64> {
    Some(u64::from_le_bytes(read_le::<8, _>(r)?))
}

fn read_i64<R: Read>(r: &mut R) -> Option<i64> {
    Some(i64::from_le_bytes(read_le::<8, _>(r)?))
}

#[cfg(test)]
mod tests {
    use super::crc32;

    #[test]
    fn crc32_known_vector() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }
}
