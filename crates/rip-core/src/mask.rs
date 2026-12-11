use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Result, RipError};

/// Arbitrary-width CPU logical processor affinity mask.
///
/// Unlike a fixed `u64` bitmask (which breaks on >64-thread CPUs such as Threadripper or EPYC),
/// `AffinityMask` supports arbitrarily many logical processors while serializing directly to the
/// trimmed little-endian `REG_BINARY` representation expected by Windows' `AssignmentSetOverride`.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct AffinityMask {
    /// Sorted set of enabled 0-based logical processor indices.
    cpus: BTreeSet<u16>,
}

impl AffinityMask {
    pub fn empty() -> Self {
        Self {
            cpus: BTreeSet::new(),
        }
    }

    pub fn from_cpus<I: IntoIterator<Item = u16>>(cpus: I) -> Self {
        Self {
            cpus: cpus.into_iter().collect(),
        }
    }

    /// Decode from Windows `REG_BINARY` little-endian bitmask bytes.
    pub fn from_le_bytes(bytes: &[u8]) -> Self {
        let mut cpus = BTreeSet::new();
        for (byte_idx, &byte) in bytes.iter().enumerate() {
            if byte == 0 {
                continue;
            }
            for bit in 0..8u16 {
                if (byte & (1 << bit)) != 0
                    && let Some(cpu) = (byte_idx as u16)
                        .checked_mul(8)
                        .and_then(|b| b.checked_add(bit))
                {
                    cpus.insert(cpu);
                }
            }
        }
        Self { cpus }
    }

    /// Encode to trimmed little-endian bytes suitable for `AssignmentSetOverride` (`REG_BINARY`).
    /// Trailing zero bytes are stripped (matching Windows Interrupt Affinity Policy Tool behavior).
    pub fn to_le_bytes(&self) -> Vec<u8> {
        let Some(&max_cpu) = self.cpus.iter().next_back() else {
            return Vec::new();
        };
        let len = (max_cpu as usize / 8) + 1;
        let mut bytes = vec![0u8; len];
        for &cpu in &self.cpus {
            let idx = (cpu / 8) as usize;
            let bit = cpu % 8;
            bytes[idx] |= 1u8 << bit;
        }
        while bytes.last() == Some(&0) {
            bytes.pop();
        }
        bytes
    }

    /// Encode as comma-separated lowercase hex bytes for Windows `.reg` `hex:` entries.
    pub fn to_reg_hex(&self) -> String {
        let bytes = self.to_le_bytes();
        if bytes.is_empty() {
            return "00".to_string();
        }
        bytes
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Encode as big-endian `0x...` hex mask string for human display.
    pub fn to_hex_mask(&self) -> String {
        let bytes = self.to_le_bytes();
        if bytes.is_empty() {
            return "0x0".to_string();
        }
        let mut out = String::from("0x");
        for (i, b) in bytes.iter().rev().enumerate() {
            if i == 0 {
                out.push_str(&format!("{b:X}"));
            } else {
                out.push_str(&format!("{b:02X}"));
            }
        }
        out
    }

    /// Parse comma-separated CPU indices and inclusive ranges, e.g. `"0,2,4-7"`.
    pub fn parse_spec(spec: &str) -> Result<Self> {
        let trimmed = spec.trim();
        if trimmed.is_empty() {
            return Ok(Self::empty());
        }
        let mut cpus = BTreeSet::new();
        for part in trimmed.split(',') {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            if let Some((start_s, end_s)) = token.split_once('-') {
                let start: u16 = start_s
                    .trim()
                    .parse()
                    .map_err(|_| RipError::InvalidAffinity(spec.to_string()))?;
                let end: u16 = end_s
                    .trim()
                    .parse()
                    .map_err(|_| RipError::InvalidAffinity(spec.to_string()))?;
                if start > end {
                    return Err(RipError::InvalidAffinity(spec.to_string()));
                }
                for cpu in start..=end {
                    cpus.insert(cpu);
                }
            } else {
                let cpu: u16 = token
                    .parse()
                    .map_err(|_| RipError::InvalidAffinity(spec.to_string()))?;
                cpus.insert(cpu);
            }
        }
        Ok(Self { cpus })
    }

    pub fn is_empty(&self) -> bool {
        self.cpus.is_empty()
    }

    pub fn len(&self) -> usize {
        self.cpus.len()
    }

    pub fn contains(&self, cpu: u16) -> bool {
        self.cpus.contains(&cpu)
    }

    pub fn insert(&mut self, cpu: u16) {
        self.cpus.insert(cpu);
    }

    pub fn remove(&mut self, cpu: u16) {
        self.cpus.remove(&cpu);
    }

    pub fn toggle(&mut self, cpu: u16) {
        if !self.cpus.remove(&cpu) {
            self.cpus.insert(cpu);
        }
    }

    pub fn clear(&mut self) {
        self.cpus.clear();
    }

    pub fn iter(&self) -> impl Iterator<Item = u16> + '_ {
        self.cpus.iter().copied()
    }

    /// Compact range display like `"0,2,4-7"` for table cells.
    pub fn to_compact_string(&self) -> String {
        if self.cpus.is_empty() {
            return String::new();
        }
        let mut ranges: Vec<String> = Vec::new();
        let mut iter = self.cpus.iter().copied();
        let mut start = iter.next().unwrap();
        let mut end = start;

        for cpu in iter {
            if cpu == end + 1 {
                end = cpu;
            } else {
                ranges.push(format_range(start, end));
                start = cpu;
                end = cpu;
            }
        }
        ranges.push(format_range(start, end));
        ranges.join(",")
    }

    /// Plain comma-separated list like `"0,2,4,5,6,7"`.
    pub fn to_csv_string(&self) -> String {
        self.cpus
            .iter()
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}

fn format_range(start: u16, end: u16) -> String {
    if start == end {
        start.to_string()
    } else if end == start + 1 {
        format!("{start},{end}")
    } else {
        format!("{start}-{end}")
    }
}

impl fmt::Display for AffinityMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_compact_string())
    }
}

impl fmt::Debug for AffinityMask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "AffinityMask({}, {})",
            self.to_compact_string(),
            self.to_hex_mask()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_le_bytes_over_64_threads() {
        let mask = AffinityMask::from_cpus([0, 1, 7, 8, 63, 64, 95, 127]);
        let bytes = mask.to_le_bytes();
        assert_eq!(bytes.len(), 16);
        let decoded = AffinityMask::from_le_bytes(&bytes);
        assert_eq!(decoded, mask);
    }

    #[test]
    fn reg_hex_and_compact_format() {
        let mask = AffinityMask::parse_spec("0,2,4-7").unwrap();
        assert_eq!(mask.to_compact_string(), "0,2,4-7");
        assert_eq!(mask.to_le_bytes(), vec![0b1111_0101]);
        assert_eq!(mask.to_reg_hex(), "f5");
        assert_eq!(mask.to_hex_mask(), "0xF5");
    }

    #[test]
    fn invalid_range_rejected() {
        assert!(AffinityMask::parse_spec("8-2").is_err());
        assert!(AffinityMask::parse_spec("abc").is_err());
    }
}
