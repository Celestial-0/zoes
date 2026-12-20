//! What the software decoder needs of a sequence parameter set, the head of an H.264 stream.

const BASELINE: u8 = 66;
const HIGH: u8 = 100;

/// A NAL unit's bits, read from the first.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let bit = self.bytes.get(self.at / 8)? >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit as u32)
    }

    fn bits(&mut self, n: u32) -> Option<u32> {
        (0..n).try_fold(0, |v, _| Some(v << 1 | self.bit()?))
    }

    /// An Exp-Golomb number.
    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }

    /// A field that only comes after its flag.
    fn flagged(&mut self, n: u32) -> Option<()> {
        if self.bit()? == 1 {
            self.bits(n)?;
        }
        Some(())
    }
}

/// `nal` without the 3 that keeps two zeros from reading as a start code.
fn unescaped(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0;
    for &b in nal {
        if zeros == 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

fn escaped(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len() + 2);
    let mut zeros = 0;
    for &b in nal {
        if zeros == 2 && b <= 3 {
            out.push(3);
            zeros = 0;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        out.push(b);
    }
    out
}

/// The fields only a High stream has, ahead of what every profile does. None for anything but 8-bit 4:2:0 with no
/// scaling lists.
fn high(r: &mut Bits) -> Option<()> {
    let (chroma, luma_depth, chroma_depth) = (r.number()?, r.number()?, r.number()?);
    ((chroma, luma_depth, chroma_depth, r.bits(2)?) == (1, 0, 0, 0)).then_some(())
}

/// `sps` said to be Baseline when it is High. openh264 picks the wrong long-term reference in a High stream, and the
/// right one in a Baseline one; nothing else it does goes by the profile. Apple's encoder makes every frame a
/// long-term reference, so without this a simulator's picture smears as soon as it moves.
pub fn as_baseline(sps: &[u8]) -> Vec<u8> {
    rewritten(&unescaped(sps)).unwrap_or_else(|| sps.to_vec())
}

fn rewritten(sps: &[u8]) -> Option<Vec<u8>> {
    if *sps.get(1)? != HIGH {
        return None;
    }
    let mut r = Bits { bytes: sps, at: 32 };
    // Its id is kept as it is; only the fields after it go.
    r.number()?;
    let id = r.at;
    high(&mut r)?;
    let kept = (32..id).chain(r.at..sps.len() * 8).map(|at| sps[at / 8] >> (7 - at % 8) & 1);
    let mut out = vec![sps[0], BASELINE, 0, sps[3]];
    for (n, bit) in kept.enumerate() {
        if n % 8 == 0 {
            out.push(0);
        }
        *out.last_mut()? |= bit << (7 - n % 8);
    }
    Some(escaped(&out))
}

/// Whether the stream's colours are BT.709's, as a simulator's are. One that doesn't say is BT.601, as Android's is.
pub fn bt709(sps: &[u8]) -> bool {
    matrix(&unescaped(sps)) == Some(1)
}

fn matrix(sps: &[u8]) -> Option<u32> {
    let mut r = Bits { bytes: sps, at: 32 };
    r.number()?;
    if sps[1] == HIGH {
        high(&mut r)?;
    }
    r.number()?;
    match r.number()? {
        0 => _ = r.number()?,
        2 => {}
        _ => return None,
    }
    // Reference frames, gaps, width, height.
    r.number()?;
    r.bit()?;
    r.number()?;
    r.number()?;
    if r.bit()? == 0 {
        r.bit()?;
    }
    r.bit()?;
    if r.bit()? == 1 {
        for _ in 0..4 {
            r.number()?;
        }
    }
    if r.bit()? == 0 {
        return None;
    }
    // The pixel's shape, 255 for one given in full, then overscan.
    if r.bit()? == 1 && r.bits(8)? == 255 {
        r.bits(32)?;
    }
    r.flagged(1)?;
    if r.bit()? == 0 {
        return None;
    }
    r.bits(4)?;
    if r.bit()? == 0 {
        return None;
    }
    Some(r.bits(24)? & 0xff)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMULATOR: [u8; 21] = [0x27, 0x64, 0, 0x2a, 0xac, 0x13, 0x14, 0x60, 0x35, 0x03, 0x9f, 0xbb, 0x9a, 0x80, 0x86, 0x80, 0x83, 0xc2, 0x01, 0x09, 0xa0];

    #[test]
    fn a_high_stream_reads_the_same_as_baseline() {
        let got = as_baseline(&SIMULATOR);
        assert_eq!(got[..4], [0x27, BASELINE, 0, 0x2a]);
        assert_eq!(matrix(&unescaped(&got)), matrix(&SIMULATOR));
        assert_eq!(as_baseline(&got), got, "already Baseline");
    }

    #[test]
    fn a_stream_of_another_kind_is_left_as_it_is() {
        let ten_bit = [0x27, HIGH, 0, 0x2a, 0b1010_0100, 0x55, 0x55];
        assert_eq!(as_baseline(&ten_bit), ten_bit);
        assert_eq!(as_baseline(&[0x27]), [0x27]);
    }

    #[test]
    fn a_simulators_colours_are_bt709_and_a_cut_short_set_says_nothing() {
        assert!(bt709(&SIMULATOR));
        for n in 0..10 {
            assert!(!bt709(&SIMULATOR[..n]));
        }
    }

    #[test]
    fn a_three_after_two_zeros_goes_and_comes_back() {
        let plain = [0x27, 0, 0, 0, 1, 0, 0, 3, 7];
        assert_eq!(unescaped(&escaped(&plain)), plain);
        assert_eq!(escaped(&[0, 0, 1]), [0, 0, 3, 1]);
    }
}
