//! H.264 to BGRA pictures on the CPU, for a desktop whose system decoder Zoes doesn't use.

use crate::sps;
use crate::wire::ParameterSets;
use openh264::decoder::Decoder as H264;
use openh264::formats::YUVSource;
use std::sync::Arc;

#[derive(Default)]
struct Pixels {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

/// A decoded frame, never written once made.
#[derive(Clone)]
pub struct Picture(Arc<Pixels>);

impl Picture {
    pub fn size(&self) -> (u32, u32) {
        (self.0.width, self.0.height)
    }

    /// Its pixels in rows with no padding between them.
    pub fn bgra(&self) -> &[u8] {
        &self.0.bgra
    }

    /// Whether both are the same frame.
    pub fn is(&self, other: &Picture) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

type Sink = Box<dyn Fn(Picture) + Send>;

pub struct Decoder {
    h264: H264,
    /// The parameter sets in Annex B, ahead of each frame until one gives a picture: a first frame that can't be read
    /// mustn't take them with it.
    head: Vec<u8>,
    length_size: usize,
    matrix: &'static Matrix,
    annexb: Vec<u8>,
    /// The last pictures made. One nobody holds any more is written again, as making each anew costs more than its
    /// colours do.
    made: [Option<Arc<Pixels>>; 3],
    sink: Sink,
}

impl Decoder {
    pub fn new(params: &ParameterSets, sink: impl Fn(Picture) + Send + 'static) -> Option<Decoder> {
        if params.sets.is_empty() || params.sets.iter().any(Vec::is_empty) {
            return None;
        }
        let (mut head, mut matrix) = (Vec::new(), &BT601);
        for set in &params.sets {
            head.extend(START);
            if set[0] & 0x1f == 7 {
                head.extend(sps::as_baseline(set));
                matrix = if sps::bt709(set) { &BT709 } else { &BT601 };
            } else {
                head.extend(set);
            }
        }
        Some(Decoder {
            h264: H264::new().ok()?,
            head,
            length_size: params.length_size,
            matrix,
            annexb: Vec::new(),
            made: Default::default(),
            sink: Box::new(sink),
        })
    }

    /// Decodes one AVCC access unit; the picture goes to the sink before this returns. False when the decoder failed
    /// and needs a key frame.
    pub fn decode(&mut self, avcc: &[u8]) -> bool {
        self.annexb.clear();
        self.annexb.extend_from_slice(&self.head);
        if !to_annexb(avcc, self.length_size, &mut self.annexb) {
            return false;
        }
        match self.h264.decode(&self.annexb) {
            Ok(Some(yuv)) => {
                self.head.clear();
                let (width, height) = yuv.dimensions();
                let spare = self.made.iter_mut().find(|p| p.as_ref().is_none_or(|p| Arc::strong_count(p) == 1));
                let mut pixels = spare.and_then(Option::take).and_then(Arc::into_inner).unwrap_or_default();
                bgra((width, height), [yuv.y(), yuv.u(), yuv.v()], yuv.strides(), self.matrix, &mut pixels.bgra);
                (pixels.width, pixels.height) = (width as u32, height as u32);
                let picture = Arc::new(pixels);
                if let Some(slot) = self.made.iter_mut().find(|p| p.is_none()) {
                    *slot = Some(picture.clone());
                }
                (self.sink)(Picture(picture));
                true
            }
            Ok(None) => true,
            Err(_) => false,
        }
    }
}

const START: [u8; 4] = [0, 0, 0, 1];

/// Puts each NAL unit of `avcc` after a start code in `out`. False when a length runs past the end.
fn to_annexb(mut avcc: &[u8], length_size: usize, out: &mut Vec<u8>) -> bool {
    while !avcc.is_empty() {
        let Some((length, rest)) = avcc.split_at_checked(length_size) else { return false };
        let length = length.iter().fold(0, |n, b| n << 8 | *b as usize);
        let Some((nal, rest)) = rest.split_at_checked(length) else { return false };
        out.extend(START);
        out.extend(nal);
        avcc = rest;
    }
    true
}

/// How much of each colour difference the other channels take, times 2^13.
struct Matrix {
    blue_u: i16,
    green_u: i16,
    green_v: i16,
    red_v: i16,
}

const BT601: Matrix = Matrix { blue_u: 16525, green_u: 3209, green_v: 6660, red_v: 13074 };
const BT709: Matrix = Matrix { blue_u: 17305, green_u: 1747, green_v: 4366, red_v: 14686 };

/// Writes 4:2:0 planes of limited range as BGRA in `out`.
fn bgra((width, height): (usize, usize), [y, u, v]: [&[u8]; 3], (ys, us, vs): (usize, usize, usize), matrix: &Matrix, out: &mut Vec<u8>) {
    out.resize(width * height * 4, 0);
    for (row, line) in out.chunks_exact_mut(width * 4).enumerate() {
        let half = width.div_ceil(2);
        let (y, u, v) = (&y[row * ys..][..width], &u[row / 2 * us..][..half], &v[row / 2 * vs..][..half]);
        // Whole blocks of a fixed size, which the compiler turns into vector code; the rest of the row goes through the same.
        let blocks = width / BLOCK;
        let (head, tail) = line.split_at_mut(blocks * BLOCK * 4);
        for (((px, y), u), v) in head
            .as_chunks_mut::<{ BLOCK * 4 }>()
            .0
            .iter_mut()
            .zip(y.as_chunks::<BLOCK>().0)
            .zip(u.as_chunks::<{ BLOCK / 2 }>().0)
            .zip(v.as_chunks::<{ BLOCK / 2 }>().0)
        {
            block(px, y, u, v, matrix);
        }
        if !tail.is_empty() {
            let (mut px, mut ly, mut lu, mut lv) = ([0; BLOCK * 4], [0; BLOCK], [0; BLOCK / 2], [0; BLOCK / 2]);
            let (y, u, v) = (&y[blocks * BLOCK..], &u[blocks * BLOCK / 2..], &v[blocks * BLOCK / 2..]);
            ly[..y.len()].copy_from_slice(y);
            lu[..u.len()].copy_from_slice(u);
            lv[..v.len()].copy_from_slice(v);
            block(&mut px, &ly, &lu, &lv, matrix);
            tail.copy_from_slice(&px[..tail.len()]);
        }
    }
}

const BLOCK: usize = 16;

/// In 16-bit steps kept to 1/32 of a level, so each block fits few vector registers.
#[inline(always)]
fn block(px: &mut [u8; BLOCK * 4], y: &[u8; BLOCK], u: &[u8; BLOCK / 2], v: &[u8; BLOCK / 2], m: &Matrix) {
    let times = |a: i16, b: i16| ((a as i32 * b as i32) >> 16) as i16;
    let level = |n: i16| ((n + 16) >> 5).clamp(0, 255) as u16;
    let (mut ys, mut blue, mut green, mut red) = ([0i16; BLOCK], [0i16; BLOCK], [0i16; BLOCK], [0i16; BLOCK]);
    for i in 0..BLOCK {
        ys[i] = times((y[i] as i16 - 16) << 7, 19077);
    }
    for i in 0..BLOCK / 2 {
        let (u, v) = ((u[i] as i16 - 128) << 8, (v[i] as i16 - 128) << 8);
        let (b, g, r) = (times(u, m.blue_u), -times(u, m.green_u) - times(v, m.green_v), times(v, m.red_v));
        (blue[2 * i], blue[2 * i + 1]) = (b, b);
        (green[2 * i], green[2 * i + 1]) = (g, g);
        (red[2 * i], red[2 * i + 1]) = (r, r);
    }
    let (mut low, mut high) = ([0u16; BLOCK], [0u16; BLOCK]);
    for i in 0..BLOCK {
        low[i] = level(ys[i] + blue[i]) | level(ys[i] + green[i]) << 8;
        high[i] = level(ys[i] + red[i]) | 0xff00;
    }
    for (i, px) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *px = (low[i] as u32 | (high[i] as u32) << 16).to_le_bytes();
    }
}

/// Reading a local iOS simulator's screen without a stream is a Mac's alone, so there is never one here.
pub enum SimDisplay {}

impl SimDisplay {
    pub fn open(_: &str, _: impl Fn() + Send + Sync + 'static) -> Option<SimDisplay> {
        None
    }

    pub fn picture(&self) -> Option<Picture> {
        match *self {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openh264::encoder::Encoder;
    use openh264::formats::{BgraSliceU8, YUVBuffer};
    use std::sync::Mutex;

    /// One key frame of a `width`×`height` picture of `color`: its parameter sets, and the rest as AVCC.
    fn key_frame(width: usize, height: usize, color: [u8; 4]) -> (ParameterSets, Vec<u8>) {
        let pixels = color.repeat(width * height);
        let yuv = YUVBuffer::from_bgra8_source(BgraSliceU8::new(&pixels, (width, height)));
        let mut encoder = Encoder::new().unwrap();
        let stream = encoder.encode(&yuv).unwrap().to_vec();
        let (mut sets, mut avcc) = (Vec::new(), Vec::new());
        let starts: Vec<usize> = stream.windows(4).enumerate().filter(|(_, w)| *w == START).map(|(i, _)| i).collect();
        for (n, at) in starts.iter().enumerate() {
            let nal = &stream[at + 4..starts.get(n + 1).copied().unwrap_or(stream.len())];
            if matches!(nal[0] & 0x1f, 7 | 8) {
                sets.push(nal.to_vec());
            } else {
                avcc.extend((nal.len() as u32).to_be_bytes());
                avcc.extend(nal);
            }
        }
        (ParameterSets { sets, length_size: 4 }, avcc)
    }

    fn decoder(params: &ParameterSets) -> (Decoder, Arc<Mutex<Vec<Picture>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let sink = seen.clone();
        (Decoder::new(params, move |p| sink.lock().unwrap().push(p)).unwrap(), seen)
    }

    #[test]
    fn a_key_frame_decodes_to_the_colour_that_was_drawn() {
        let (params, avcc) = key_frame(64, 48, [200, 120, 40, 255]);
        let (mut decoder, seen) = decoder(&params);
        assert!(decoder.decode(&avcc));
        let seen = seen.lock().unwrap();
        let [picture] = seen.as_slice() else { panic!("{} pictures", seen.len()) };
        assert_eq!((picture.size(), picture.bgra().len()), ((64, 48), 64 * 48 * 4));
        for px in picture.bgra().as_chunks::<4>().0 {
            let off = px.iter().zip([200, 120, 40, 255]).map(|(a, b)| a.abs_diff(b)).max();
            assert!(off < Some(6), "{px:?}");
        }
    }

    #[test]
    fn a_frame_cut_short_fails_so_a_key_frame_is_asked_for() {
        let (params, avcc) = key_frame(64, 48, [0, 0, 0, 255]);
        let (mut decoder, seen) = decoder(&params);
        assert!(!decoder.decode(&avcc[..avcc.len() - 3]));
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn the_key_frame_after_a_first_frame_cut_short_still_gives_a_picture() {
        let (params, avcc) = key_frame(64, 48, [0, 0, 200, 255]);
        let (mut decoder, seen) = decoder(&params);
        assert!(!decoder.decode(&avcc[..avcc.len() - 3]));
        assert!(decoder.decode(&avcc));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(decoder.decode(&avcc), "the parameter sets are left out once a picture came");
        assert!(decoder.head.is_empty());
    }

    #[test]
    fn an_empty_parameter_set_gives_no_decoder() {
        assert!(Decoder::new(&ParameterSets { sets: vec![vec![]], length_size: 4 }, |_| {}).is_none());
        assert!(Decoder::new(&ParameterSets { sets: vec![], length_size: 4 }, |_| {}).is_none());
    }

    #[test]
    fn a_picture_still_shown_is_never_written_over() {
        let (params, red) = key_frame(64, 48, [0, 0, 200, 255]);
        let (_, blue) = key_frame(64, 48, [200, 0, 0, 255]);
        let (mut decoder, seen) = decoder(&params);
        assert!(decoder.decode(&red));
        let shown = seen.lock().unwrap().remove(0);
        for _ in 0..5 {
            assert!(decoder.decode(&blue));
            assert!(shown.bgra()[2] > 190 && shown.bgra()[0] < 10);
            assert!(seen.lock().unwrap().pop().is_some_and(|p| p.bgra()[0] > 190 && !p.is(&shown)));
        }
    }

    #[test]
    fn every_level_of_colour_is_within_one_of_its_standard() {
        let levels = (0..=255).step_by(5).flat_map(|y| (0..=255).step_by(15).flat_map(move |u| (0..=255).step_by(15).map(move |v| (y, u, v))));
        for ((y, u, v), (m, [blue, green_u, green_v, red])) in
            levels.flat_map(|l| [(l, (&BT601, [2.017232, 0.391762, 0.812968, 1.596027])), (l, (&BT709, [2.112402, 0.213249, 0.532909, 1.792741]))])
        {
            let mut px = [0; BLOCK * 4];
            block(&mut px, &[y; BLOCK], &[u; BLOCK / 2], &[v; BLOCK / 2], m);
            let (l, u, v) = (1.164383 * (y as f32 - 16.), u as f32 - 128., v as f32 - 128.);
            for (got, want) in px.iter().zip([l + blue * u, l - green_u * u - green_v * v, l + red * v, 255.]) {
                assert!((*got as f32 - want.clamp(0., 255.)).abs() <= 1.1, "{y} {u} {v}: {got} for {want}");
            }
        }
    }

    /// Eight frames of an iPhone simulator scrolling, as idb sends them.
    const SIMULATOR: &[u8] = include_bytes!("../testdata/simulator.h264");

    #[test]
    fn a_simulator_scrolling_decodes_to_what_ffmpeg_makes_of_it() {
        let starts: Vec<usize> = SIMULATOR.windows(4).enumerate().filter(|(_, w)| *w == START).map(|(i, _)| i).collect();
        let nals = starts.iter().enumerate().map(|(n, at)| &SIMULATOR[at + 4..starts.get(n + 1).copied().unwrap_or(SIMULATOR.len())]);
        let (sets, frames): (Vec<_>, Vec<_>) = nals.partition(|n| matches!(n[0] & 0x1f, 7 | 8));
        let (mut decoder, seen) = decoder(&ParameterSets { sets: sets.iter().map(|s| s.to_vec()).collect(), length_size: 4 });
        for f in frames {
            assert!(decoder.decode(&[&(f.len() as u32).to_be_bytes(), f].concat()));
        }
        assert_eq!(decoder.matrix.blue_u, BT709.blue_u);
        let seen = seen.lock().unwrap();
        assert_eq!((seen.len(), seen[7].size()), (8, (302, 656)));
        // Ten times the mean of each channel over bands of 82 rows of the last frame, as ffmpeg has them.
        let ffmpeg = [
            [2185, 2152, 2159],
            [2482, 2464, 2464],
            [2476, 2453, 2431],
            [2464, 2452, 2443],
            [2466, 2461, 2455],
            [2477, 2442, 2447],
            [2464, 2443, 2462],
            [2444, 2414, 2414],
        ];
        const BAND: usize = 82 * 302;
        for (n, (band, want)) in seen[7].bgra().chunks(BAND * 4).zip(ffmpeg).enumerate() {
            let got = [0, 1, 2].map(|c| band.iter().skip(c).step_by(4).map(|v| *v as u64).sum::<u64>() * 10 / BAND as u64);
            assert!(got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 12), "band {n}: {got:?} for {want:?}");
        }
    }

    #[test]
    fn a_picture_of_odd_width_keeps_its_last_column() {
        let y = [16, 235, 16, 235, 16, 235];
        let mut out = Vec::new();
        bgra((3, 2), [&y, &[128, 128], &[128, 128]], (3, 2, 2), &BT601, &mut out);
        let white: Vec<bool> = out.as_chunks::<4>().0.iter().map(|p| p[0] > 250).collect();
        assert_eq!(white, [false, true, false, true, false, true]);
    }
}
