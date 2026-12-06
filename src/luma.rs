//! The frame a caller hands in: a borrowed view of 8-bit luma.

use std::fmt;

/// The largest width or height a [`Luma`] may have, in pixels.
pub const MAX_SIDE: usize = 16384;

/// 8-bit luma, 0 black to 255 white, row by row; `stride` ≥ `width` bytes
/// per row.
///
/// A borrowed view, so a camera's Y plane is read in place, padding and
/// all: only the first `width` bytes of each row are pixels.
#[derive(Clone, Copy, Debug)]
pub struct Luma<'a> {
    width: usize,
    height: usize,
    stride: usize,
    data: &'a [u8],
}

impl<'a> Luma<'a> {
    /// A view of `data` as `height` rows of `stride` bytes, of which the
    /// first `width` are pixels.
    ///
    /// # Errors
    ///
    /// [`FrameError::Size`] if `width` or `height` is 0 or over
    /// [`MAX_SIDE`]; [`FrameError::Stride`] if `stride < width`;
    /// [`FrameError::Short`] if `data` is shorter than
    /// `(height − 1) × stride + width` bytes.
    pub fn new(
        width: usize,
        height: usize,
        stride: usize,
        data: &'a [u8],
    ) -> Result<Self, FrameError> {
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(FrameError::Size);
        }
        if stride < width {
            return Err(FrameError::Stride);
        }
        let needed = (height - 1)
            .checked_mul(stride)
            .and_then(|n| n.checked_add(width));
        match needed {
            Some(n) if data.len() >= n => Ok(Self {
                width,
                height,
                stride,
                data,
            }),
            _ => Err(FrameError::Short),
        }
    }

    /// Pixels per row.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Rows.
    pub fn height(&self) -> usize {
        self.height
    }

    /// The pixel at column `x`, row `y`.
    ///
    /// # Panics
    ///
    /// If `x ≥ width` or `y ≥ height`.
    pub fn at(&self, x: usize, y: usize) -> u8 {
        assert!(
            x < self.width && y < self.height,
            "pixel ({x}, {y}) outside {} × {}",
            self.width,
            self.height
        );
        self.data[y * self.stride + x]
    }

    /// Row `y`'s pixels, without its padding.
    pub(crate) fn row(&self, y: usize) -> &'a [u8] {
        let start = y * self.stride;
        &self.data[start..start + self.width]
    }
}

/// Why a [`Luma`] could not be made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FrameError {
    /// The width or the height is 0 or over [`MAX_SIDE`].
    Size,
    /// The stride is less than the width.
    Stride,
    /// The data is too short for the rows it should hold.
    Short,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Size => "frame width or height is 0 or over 16384",
            Self::Stride => "frame stride is less than its width",
            Self::Short => "frame data is shorter than its rows",
        })
    }
}

impl std::error::Error for FrameError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_error_for_its_case() {
        let data = [0u8; 64];
        assert_eq!(Luma::new(0, 4, 4, &data).err(), Some(FrameError::Size));
        assert_eq!(Luma::new(4, 0, 4, &data).err(), Some(FrameError::Size));
        let big = MAX_SIDE + 1;
        assert_eq!(Luma::new(big, 1, big, &data).err(), Some(FrameError::Size));
        assert_eq!(Luma::new(1, big, 1, &data).err(), Some(FrameError::Size));
        assert_eq!(Luma::new(4, 4, 3, &data).err(), Some(FrameError::Stride));
        // 4 rows of stride 6, the last one only 4 wide: 22 bytes.
        assert_eq!(
            Luma::new(4, 4, 6, &data[..21]).err(),
            Some(FrameError::Short)
        );
        assert!(Luma::new(4, 4, 6, &data[..22]).is_ok());
        // A stride so large the size overflows is short, not a panic.
        assert_eq!(
            Luma::new(4, 4, usize::MAX / 2, &data).err(),
            Some(FrameError::Short)
        );
        assert!(Luma::new(MAX_SIDE, 1, MAX_SIDE, &vec![0; MAX_SIDE]).is_ok());
    }

    #[test]
    fn a_strided_frame_reads_as_its_packed_copy() {
        let (w, h, stride) = (5, 3, 8);
        let packed: Vec<u8> = (0..(w * h) as u8).collect();
        // Padding of 0xee after each row, and none after the last.
        let mut strided = Vec::new();
        for y in 0..h {
            strided.extend_from_slice(&packed[y * w..(y + 1) * w]);
            if y + 1 < h {
                strided.extend(std::iter::repeat_n(0xee, stride - w));
            }
        }
        let a = Luma::new(w, h, w, &packed).unwrap();
        let b = Luma::new(w, h, stride, &strided).unwrap();
        assert_eq!((b.width(), b.height()), (w, h));
        for y in 0..h {
            assert_eq!(a.row(y), b.row(y));
            for x in 0..w {
                assert_eq!(a.at(x, y), b.at(x, y));
            }
        }
    }

    #[test]
    #[should_panic]
    fn reading_the_padding_panics() {
        let data = [0u8; 16];
        Luma::new(2, 2, 8, &data).unwrap().at(2, 0);
    }
}
