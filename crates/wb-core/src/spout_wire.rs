//! Spout's shared-memory layout: the sender list and the per-sender texture info.
//! The Windows side maps the memory; parsing lives here so it is tested on Linux.

/// Size of `SharedTextureInfo` (handle, width, height, format, usage, 256 B description, partner id).
pub const INFO_LEN: usize = 280;
/// One name slot in the `SpoutSenderNames` mapping.
pub const NAME_SLOT: usize = 256;
/// 32-bit words of a `Signature`, as the shader writes them.
pub const SIGNATURE_WORDS: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureInfo {
    pub handle: u32,
    pub width: u32,
    pub height: u32,
    /// DXGI format number (87 = B8G8R8A8_UNORM).
    pub format: u32,
}

fn le_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

/// `None` for a short buffer or a sender that has not published a texture yet.
pub fn parse_info(b: &[u8]) -> Option<TextureInfo> {
    if b.len() < INFO_LEN {
        return None;
    }
    let i = TextureInfo {
        handle: le_u32(b, 0),
        width: le_u32(b, 4),
        height: le_u32(b, 8),
        format: le_u32(b, 12),
    };
    (i.handle != 0 && i.width != 0 && i.height != 0).then_some(i)
}

/// Names in the `SpoutSenderNames` mapping, up to the first empty slot.
pub fn parse_names(b: &[u8]) -> Vec<String> {
    b.as_chunks::<NAME_SLOT>()
        .0
        .iter()
        .take_while(|slot| slot[0] != 0)
        .map(|slot| {
            let n = slot.iter().position(|&c| c == 0).unwrap_or(NAME_SLOT);
            String::from_utf8_lossy(&slot[..n]).into_owned()
        })
        .collect()
}

/// What a held picture showed, from its signature (#15): holds are content-based, so a
/// black or one-colour picture (a song's tail, black between songs) reads as a hold too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Content {
    /// Every R, G, B value is at most BLACK_MAX.
    Black,
    /// One colour: each channel varies by at most SOLID_SPREAD over the picture.
    Solid,
    /// Anything else: a still image, or a moving one that froze.
    Image,
    /// No signature yet.
    Unknown,
}

/// Video black (16 in limited range) still counts as black.
const BLACK_MAX: u32 = 16;
/// Per-channel spread that still counts as one colour (compression noise).
const SOLID_SPREAD: u32 = 4;

impl Content {
    pub fn label(self) -> &'static str {
        match self {
            Content::Black => "black",
            Content::Solid => "solid",
            Content::Image => "image",
            Content::Unknown => "?",
        }
    }
}

/// A picture in 32 bytes (#60), added up on the GPU from pixels all over it: two pictures with the
/// same signature count as one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Signature {
    /// Two sums over a hash of each pixel's colour and place.
    sums: [u32; 2],
    /// The lowest and the highest R, G and B.
    lo: [u32; 3],
    hi: [u32; 3],
}

impl Signature {
    /// The words before the first pixel is added.
    pub const START: [u32; SIGNATURE_WORDS] = [0, 0, 255, 255, 255, 0, 0, 0];

    pub fn from_words(w: [u32; SIGNATURE_WORDS]) -> Signature {
        let [s0, s1, r0, g0, b0, r1, g1, b1] = w;
        Signature {
            sums: [s0, s1],
            lo: [r0, g0, b0],
            hi: [r1, g1, b1],
        }
    }

    pub fn content(&self) -> Content {
        let spread = |c: usize| self.hi[c].checked_sub(self.lo[c]);
        if spread(0).is_none() {
            Content::Unknown // no pixel was added
        } else if self.hi.iter().all(|&v| v <= BLACK_MAX) {
            Content::Black
        } else if (0..3).all(|c| spread(c).is_some_and(|d| d <= SOLID_SPREAD)) {
            Content::Solid
        } else {
            Content::Image
        }
    }
}
