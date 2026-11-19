//! The byte form a skeleton and its bound clips are kept in between runs (the art cache,
//! Docs/Technical/ART_CACHE.md): `KeptWriter` appends numbers, strings and raw byte runs to a
//! `Vec<u8>`, and `KeptReader` reads them back from a `&[u8]` with every length checked against
//! what is left, so a damaged or cut-short run of bytes is an `AnimError`, never a panic, and no
//! count read can ask for more memory than the remaining bytes could fill (`KeptReader::count`).
//! Numbers are little-endian; a float is kept as its bits, so it reads back bit for bit.
//!
//! The renderer's byte form of a whole model (`xrpg_render::model`'s `kept`) writes through the
//! same two types, so there is one checked reader of kept bytes. What a skeleton and a clip
//! write, and the checks reading them back goes through, are in `skeleton/kept.rs` and
//! `clip/kept.rs`, beside the private fields they reach.

use glam::{Mat4, Quat, Vec3};

use crate::error::AnimError;

/// Appends values to a run of kept bytes.
#[derive(Clone, Debug, Default)]
pub struct KeptWriter {
    bytes: Vec<u8>,
}

impl KeptWriter {
    /// An empty run.
    pub fn new() -> KeptWriter {
        KeptWriter::default()
    }

    /// The bytes written so far.
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn u8(&mut self, value: u8) {
        self.bytes.push(value);
    }

    pub fn bool(&mut self, value: bool) {
        self.u8(u8::from(value));
    }

    pub fn u16(&mut self, value: u16) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.bytes.extend_from_slice(&value.to_le_bytes());
    }

    /// A count or an index, kept as a `u64` whatever the machine's `usize`.
    pub fn count(&mut self, value: usize) {
        self.u64(value as u64);
    }

    pub fn f32(&mut self, value: f32) {
        self.u32(value.to_bits());
    }

    pub fn f32s(&mut self, values: &[f32]) {
        for &value in values {
            self.f32(value);
        }
    }

    pub fn vec3(&mut self, value: Vec3) {
        self.f32s(&value.to_array());
    }

    pub fn quat(&mut self, value: Quat) {
        self.f32s(&value.to_array());
    }

    pub fn mat4(&mut self, value: &Mat4) {
        self.f32s(&value.to_cols_array());
    }

    /// A string, its length first.
    pub fn str(&mut self, value: &str) {
        self.count(value.len());
        self.bytes.extend_from_slice(value.as_bytes());
    }

    /// Bytes as they are, with no length: the caller writes the count it reads them back by.
    pub fn raw(&mut self, bytes: &[u8]) {
        self.bytes.extend_from_slice(bytes);
    }
}

/// Reads values back from a run of kept bytes, in the order they were written.
#[derive(Clone, Debug)]
pub struct KeptReader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> KeptReader<'a> {
    pub fn new(bytes: &'a [u8]) -> KeptReader<'a> {
        KeptReader { bytes, at: 0 }
    }

    /// How many bytes are left to read.
    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.at
    }

    /// The next `len` bytes, refused when fewer are left.
    pub fn take(&mut self, len: usize) -> Result<&'a [u8], AnimError> {
        if len > self.remaining() {
            return Err(AnimError(format!(
                "the kept bytes end early: {len} more were wanted at byte {} of {}",
                self.at,
                self.bytes.len()
            )));
        }
        let taken = &self.bytes[self.at..self.at + len];
        self.at += len;
        Ok(taken)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], AnimError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    pub fn u8(&mut self) -> Result<u8, AnimError> {
        Ok(self.array::<1>()?[0])
    }

    /// A `bool`, refusing any byte but 0 and 1.
    pub fn bool(&mut self) -> Result<bool, AnimError> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            other => Err(self.bad(format!("{other} where a yes or no (0 or 1) was kept"))),
        }
    }

    pub fn u16(&mut self) -> Result<u16, AnimError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32, AnimError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn u64(&mut self) -> Result<u64, AnimError> {
        Ok(u64::from_le_bytes(self.array()?))
    }

    /// An index (or a count of no stated size), refused when it does not fit a `usize`.
    pub fn index(&mut self) -> Result<usize, AnimError> {
        let value = self.u64()?;
        usize::try_from(value).map_err(|_| self.bad(format!("{value} is past any index")))
    }

    /// A count of items each at least `least_bytes` long, refused when the bytes left could not
    /// hold that many: so a damaged count never reserves memory the run cannot fill.
    pub fn count(&mut self, least_bytes: usize) -> Result<usize, AnimError> {
        let count = self.index()?;
        let needs = count.checked_mul(least_bytes.max(1));
        if needs.is_none_or(|needs| needs > self.remaining()) {
            return Err(self.bad(format!(
                "a count of {count} items of {least_bytes} bytes or more, with only {} bytes left",
                self.remaining()
            )));
        }
        Ok(count)
    }

    pub fn f32(&mut self) -> Result<f32, AnimError> {
        Ok(f32::from_bits(self.u32()?))
    }

    pub fn f32s<const N: usize>(&mut self) -> Result<[f32; N], AnimError> {
        let mut out = [0.0f32; N];
        for value in &mut out {
            *value = self.f32()?;
        }
        Ok(out)
    }

    pub fn vec3(&mut self) -> Result<Vec3, AnimError> {
        Ok(Vec3::from_array(self.f32s()?))
    }

    pub fn quat(&mut self) -> Result<Quat, AnimError> {
        Ok(Quat::from_array(self.f32s()?))
    }

    pub fn mat4(&mut self) -> Result<Mat4, AnimError> {
        Ok(Mat4::from_cols_array(&self.f32s()?))
    }

    /// A string, refusing one that is not UTF-8.
    pub fn string(&mut self) -> Result<String, AnimError> {
        let len = self.count(1)?;
        let bytes = self.take(len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| self.bad("a name that is not UTF-8".into()))
    }

    /// Refuses bytes left over once everything is read: a run longer than its contents is not
    /// one this reader wrote.
    pub fn finish(&self) -> Result<(), AnimError> {
        match self.remaining() {
            0 => Ok(()),
            left => Err(self.bad(format!("{left} bytes are left over after the end"))),
        }
    }

    /// A refusal of the kept bytes at the place being read, saying `why`.
    pub fn bad(&self, why: String) -> AnimError {
        AnimError(format!(
            "the kept bytes are damaged at byte {}: {why}",
            self.at
        ))
    }
}
