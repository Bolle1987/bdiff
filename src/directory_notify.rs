// Copyright (c) 2027 Bolle - https://github.com/Bolle1987

pub(crate) const BUFFER_SIZE: usize = 16 * 1024;

#[repr(C, align(4))]
pub(crate) struct NotifyBuffer([u8; BUFFER_SIZE]);

impl NotifyBuffer {
    pub(crate) fn new() -> Self {
        Self([0; BUFFER_SIZE])
    }

    pub(crate) fn names(&self, length: u32) -> impl Iterator<Item = Vec<u16>> + '_ {
        let mut records = self.0.get(..length as usize).unwrap_or_default();
        std::iter::from_fn(move || {
            let header = records.get(..12)?;
            let next = u32::from_le_bytes(header[..4].try_into().ok()?) as usize;
            let size = u32::from_le_bytes(header[8..].try_into().ok()?) as usize;
            let name = records[12..].get(..size)?;
            if size == 0 || size % 2 != 0 || (next != 0 && next < 12 + size) {
                return None;
            }
            records = if next == 0 { &[] } else { records.get(next..).unwrap_or_default() };
            Some(name.as_chunks::<2>().0.iter().copied().map(u16::from_le_bytes).collect())
        })
    }
}
