//! TTF/OTF `cmap` 表解析。对应学习通脚本 FONT 模块的
//! `parseCmap` / `readFormat4` / `readFormat12` / `readFormat6` / `hashBuf`。
//!
//! 行为契约（与 JS 实现逐条对齐）：
//!   * 空/过短/垃圾数据返回空表，绝不 panic；
//!   * 子表优先级：3/1 → 3/10 → 0/* → 其它（score 越小越优先）；
//!   * 只取第一个产出非空码位的子表；
//!   * format 4 跳过 `start == 0xFFFF`、`start > end`、`end - start > 8192` 的段；
//!   * format 12 跳过 `e < s` 或跨度 > 8192 的组；format 6 count > 8192 整表丢弃。
//!
//! 与 JS 的唯一差别：DataView 越界会抛异常并被该子表的 try/catch 吞掉，
//! 这里用 `?` 返回 None，调用方同样跳到下一个子表。

use std::collections::BTreeSet;

fn u16_at(d: &[u8], off: usize) -> Option<u16> {
    let b = d.get(off..off.checked_add(2)?)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn i16_at(d: &[u8], off: usize) -> Option<i16> {
    u16_at(d, off).map(|v| v as i16)
}

fn u32_at(d: &[u8], off: usize) -> Option<u32> {
    let b = d.get(off..off.checked_add(4)?)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// 解析字体字节里的 cmap，返回所有映射到非零字形的码位（升序、去重）。
pub fn parse_cmap(data: &[u8]) -> Vec<u32> {
    let limit = data.len();
    if limit < 12 {
        return Vec::new();
    }
    let Some(num_tables) = u16_at(data, 4) else {
        return Vec::new();
    };
    let mut cmap_off: i64 = -1;
    for i in 0..num_tables as usize {
        let rec = 12 + i * 16;
        if rec + 16 > limit {
            break;
        }
        if &data[rec..rec + 4] == b"cmap" {
            if let Some(v) = u32_at(data, rec + 8) {
                cmap_off = v as i64;
            }
            break;
        }
    }
    if cmap_off < 0 || cmap_off as usize >= limit {
        return Vec::new();
    }
    let cmap_off = cmap_off as usize;
    let Some(n_sub) = u16_at(data, cmap_off + 2) else {
        return Vec::new();
    };
    let mut subs: Vec<(usize, u8)> = Vec::new();
    for i in 0..n_sub as usize {
        let rec = cmap_off + 4 + i * 8;
        if rec + 8 > limit {
            break;
        }
        let (Some(plat), Some(enc), Some(rel)) = (
            u16_at(data, rec),
            u16_at(data, rec + 2),
            u32_at(data, rec + 4),
        ) else {
            break;
        };
        let Some(off) = cmap_off.checked_add(rel as usize) else {
            continue;
        };
        if off >= limit {
            continue;
        }
        let score = match (plat, enc) {
            (3, 1) => 0u8,
            (3, 10) => 1,
            (0, _) => 2,
            _ => 9,
        };
        subs.push((off, score));
    }
    subs.sort_by_key(|s| s.1);

    let mut codes: BTreeSet<u32> = BTreeSet::new();
    for (off, _) in subs {
        let Some(fmt) = u16_at(data, off) else {
            continue; // 对应 JS：dv.getUint16(s.off) 抛异常 → 换下一个子表
        };
        let ok = match fmt {
            4 => read_format4(data, off, &mut codes).is_some(),
            12 => read_format12(data, off, &mut codes).is_some(),
            6 => read_format6(data, off, &mut codes).is_some(),
            _ => true,
        };
        let _ = ok;
        if !codes.is_empty() {
            break;
        }
    }
    codes.into_iter().collect()
}

fn read_format4(d: &[u8], off: usize, out: &mut BTreeSet<u32>) -> Option<()> {
    let limit = d.len();
    let seg_x2 = u16_at(d, off + 6)? as usize;
    let seg = seg_x2 / 2;
    if seg == 0 || seg > 2000 {
        return Some(());
    }
    let end_off = off + 14;
    let start_off = end_off + seg_x2 + 2;
    let delta_off = start_off + seg_x2;
    let range_off = delta_off + seg_x2;
    if range_off + seg_x2 > limit {
        return Some(());
    }
    for i in 0..seg {
        let end = u16_at(d, end_off + i * 2)?;
        let start = u16_at(d, start_off + i * 2)?;
        if start == 0xFFFF || start > end {
            continue;
        }
        let delta = i16_at(d, delta_off + i * 2)?;
        let ro = u16_at(d, range_off + i * 2)?;
        if end - start > 8192 {
            continue;
        }
        for c in start..=end {
            let g: u32;
            if ro == 0 {
                g = ((c as i32 + delta as i32) & 0xFFFF) as u32;
            } else {
                let idx = range_off + i * 2 + ro as usize + (c - start) as usize * 2;
                if idx + 2 > limit {
                    continue;
                }
                let raw = u16_at(d, idx)?;
                if raw == 0 {
                    g = 0;
                } else {
                    g = ((raw as i32 + delta as i32) & 0xFFFF) as u32;
                }
            }
            if g != 0 {
                out.insert(c as u32);
            }
        }
    }
    Some(())
}

fn read_format12(d: &[u8], off: usize, out: &mut BTreeSet<u32>) -> Option<()> {
    let limit = d.len();
    let n = u32_at(d, off + 12)?;
    if n > 20000 {
        return Some(());
    }
    for i in 0..n as usize {
        let rec = off + 16 + i * 12;
        if rec + 12 > limit {
            break;
        }
        let s = u32_at(d, rec)?;
        let e = u32_at(d, rec + 4)?;
        if e < s || e - s > 8192 {
            continue;
        }
        let mut c = s;
        loop {
            out.insert(c);
            if c == e || c == u32::MAX {
                break;
            }
            c += 1;
        }
    }
    Some(())
}

fn read_format6(d: &[u8], off: usize, out: &mut BTreeSet<u32>) -> Option<()> {
    let limit = d.len();
    let first = u16_at(d, off + 6)?;
    let count = u16_at(d, off + 8)?;
    if count > 8192 {
        return Some(());
    }
    for i in 0..count as usize {
        let idx = off + 10 + i * 2;
        if idx + 2 > limit {
            break;
        }
        let g = u16_at(d, idx)?;
        if g != 0 {
            out.insert(first as u32 + i as u32);
        }
    }
    Some(())
}

/// 字体内容哈希：FNV-1a 抽样（每 step 个字节取 1 个），输出 `hex_文件长度hex`。
/// 用于按字体隔离码位映射——不同试卷同码位真字不同，绝不可共用。
pub fn hash_buf(data: &[u8]) -> String {
    let mut h: u32 = 0x811c_9dc5;
    let step = (data.len() / 4096).max(1);
    let mut i = 0;
    while i < data.len() {
        h ^= data[i] as u32;
        h = h.wrapping_mul(0x0100_0193);
        i += step;
    }
    format!("{:x}_{:x}", h, data.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_junk() {
        assert!(parse_cmap(&[]).is_empty());
        assert!(parse_cmap(&[0u8; 8]).is_empty());
        let junk = vec![0xABu8; 64];
        assert!(parse_cmap(&junk).is_empty());
    }

    #[test]
    fn arial_if_present() {
        let path = "C:/Windows/Fonts/arial.ttf";
        let Ok(data) = std::fs::read(path) else {
            return;
        };
        let codes = parse_cmap(&data);
        assert!(codes.len() > 100, "got {}", codes.len());
        assert!(codes.contains(&0x41));
        assert!(codes.contains(&0x61));
        assert!(codes.contains(&0x30));
        assert!(codes.contains(&0x20));
        let ascii = codes.iter().filter(|&&c| (0x20..=0x7e).contains(&c)).count();
        assert!(ascii >= 90, "got {}", ascii);
    }

    #[test]
    fn hash_is_stable() {
        let a = hash_buf(b"hello");
        assert_eq!(a, hash_buf(b"hello"));
        assert!(a.contains('_'));
    }
}
