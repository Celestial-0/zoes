//! H.264 to NV12 pixel buffers with VideoToolbox, the format GPUI's `surface` draws on the GPU without a copy.

use crate::wire::ParameterSets;
use objc2_core_foundation::{CFBoolean, CFDictionary, CFNumber, CFRetained, CFString, CFType};
use objc2_core_media::{
    CMBlockBuffer, CMFormatDescription, CMSampleBuffer, CMVideoFormatDescriptionCreateFromH264ParameterSets, kCMBlockBufferAssureMemoryNowFlag,
};
use objc2_core_video::{
    CVImageBuffer, CVPixelBuffer, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
use objc2_video_toolbox::{VTDecodeFrameFlags, VTDecodeInfoFlags, VTDecompressionOutputCallbackRecord, VTDecompressionSession};
use std::ffi::c_void;
use std::ptr::{self, NonNull};

/// A decoded frame. CoreVideo buffers are reference counted thread-safely and never written once decoded.
#[derive(Clone)]
pub struct Picture(CFRetained<CVPixelBuffer>);

// SAFETY: See above; the buffer is only read after the decoder hands it over.
unsafe impl Send for Picture {}
// SAFETY: As for Send.
unsafe impl Sync for Picture {}

impl Picture {
    pub(crate) fn new(buffer: CFRetained<CVPixelBuffer>) -> Self {
        Picture(buffer)
    }

    pub fn buffer(&self) -> CFRetained<CVPixelBuffer> {
        self.0.clone()
    }

    pub fn size(&self) -> (u32, u32) {
        (objc2_core_video::CVPixelBufferGetWidth(&self.0) as u32, objc2_core_video::CVPixelBufferGetHeight(&self.0) as u32)
    }
}

type Sink = Box<dyn Fn(Picture) + Send>;

pub struct Decoder {
    session: CFRetained<VTDecompressionSession>,
    format: CFRetained<CMFormatDescription>,
    // Boxed twice so the callback's refcon stays put while `Decoder` moves.
    sink: Box<Sink>,
}

// SAFETY: VideoToolbox sessions may be used from any thread, one call at a time; `Decoder` is only reached through `&mut`.
unsafe impl Send for Decoder {}

impl Decoder {
    pub fn new(params: &ParameterSets, sink: impl Fn(Picture) + Send + 'static) -> Option<Decoder> {
        let format = format(params)?;
        let sink: Box<Sink> = Box::new(Box::new(sink));
        let record = VTDecompressionOutputCallbackRecord {
            decompressionOutputCallback: Some(output),
            decompressionOutputRefCon: ptr::from_ref::<Sink>(&sink).cast_mut().cast(),
        };
        let attrs = destination();
        let mut session = ptr::null_mut();
        // SAFETY: Every pointer is live for the call; the refcon outlives the session, which `Drop` invalidates first.
        let status = unsafe { VTDecompressionSession::create(None, &format, None, Some(attrs.as_opaque()), &record, NonNull::from(&mut session)) };
        let session = NonNull::new(session).filter(|_| status == 0)?;
        // SAFETY: A successful create hands over this reference.
        let session = unsafe { CFRetained::from_raw(session) };
        Some(Decoder { session, format, sink })
    }

    /// Decodes one AVCC access unit; the picture goes to the sink before this returns. False when the decoder failed
    /// and needs a key frame.
    pub fn decode(&mut self, avcc: &[u8]) -> bool {
        let Some(sample) = sample(&self.format, avcc) else { return false };
        let mut info = VTDecodeInfoFlags::empty();
        // SAFETY: The sample and its data live for the call; decoding is synchronous, so the refcon isn't kept.
        let status = unsafe { self.session.decode_frame(&sample, VTDecodeFrameFlags::empty(), ptr::null_mut(), &mut info) };
        let _ = &self.sink;
        status == 0
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: Ends callbacks before the sink they point at is freed.
        unsafe { self.session.invalidate() };
    }
}

unsafe extern "C-unwind" fn output(
    refcon: *mut c_void,
    _: *mut c_void,
    status: i32,
    _: VTDecodeInfoFlags,
    image: *mut CVImageBuffer,
    _: objc2_core_media::CMTime,
    _: objc2_core_media::CMTime,
) {
    let Some(image) = NonNull::new(image).filter(|_| status == 0) else { return };
    // SAFETY: The refcon is the `Sink` `Decoder` owns, alive until the session is invalidated; the image is
    // borrowed for the call, so it's retained to keep.
    let (sink, picture) = unsafe { (&*refcon.cast::<Sink>(), CFRetained::retain(image)) };
    sink(Picture(picture));
}

fn format(params: &ParameterSets) -> Option<CFRetained<CMFormatDescription>> {
    if params.sets.is_empty() || params.sets.iter().any(Vec::is_empty) {
        return None;
    }
    let pointers: Vec<NonNull<u8>> = params.sets.iter().map(|s| NonNull::from(&s[0])).collect();
    let sizes: Vec<usize> = params.sets.iter().map(Vec::len).collect();
    let mut out = ptr::null();
    // SAFETY: The arrays hold one pointer and one size per parameter set, all live for the call.
    let status = unsafe {
        CMVideoFormatDescriptionCreateFromH264ParameterSets(
            None,
            pointers.len(),
            NonNull::from(&pointers[0]),
            NonNull::from(&sizes[0]),
            params.length_size as i32,
            NonNull::from(&mut out),
        )
    };
    let out = NonNull::new(out.cast_mut()).filter(|_| status == 0)?;
    // SAFETY: A successful create hands over this reference.
    Some(unsafe { CFRetained::from_raw(out) })
}

fn sample(format: &CMFormatDescription, avcc: &[u8]) -> Option<CFRetained<CMSampleBuffer>> {
    let mut block = ptr::null_mut();
    // SAFETY: A null memory block makes CoreMedia allocate `len` bytes now, which the copy below fills.
    let status = unsafe {
        CMBlockBuffer::create_with_memory_block(
            None,
            ptr::null_mut(),
            avcc.len(),
            None,
            ptr::null(),
            0,
            avcc.len(),
            kCMBlockBufferAssureMemoryNowFlag,
            NonNull::from(&mut block),
        )
    };
    let block = NonNull::new(block).filter(|_| status == 0)?;
    // SAFETY: A successful create hands over this reference.
    let block: CFRetained<CMBlockBuffer> = unsafe { CFRetained::from_raw(block) };
    // SAFETY: The block holds exactly `avcc.len()` bytes.
    if unsafe { CMBlockBuffer::replace_data_bytes(NonNull::from(avcc).cast(), &block, 0, avcc.len()) } != 0 {
        return None;
    }
    let mut sample = ptr::null_mut();
    let size = avcc.len();
    // SAFETY: One sample with one size entry, both live for the call.
    let status = unsafe { CMSampleBuffer::create_ready(None, Some(&block), Some(format), 1, 0, ptr::null(), 1, &size, NonNull::from(&mut sample)) };
    let sample = NonNull::new(sample).filter(|_| status == 0)?;
    // SAFETY: A successful create hands over this reference.
    Some(unsafe { CFRetained::from_raw(sample) })
}

fn destination() -> CFRetained<CFDictionary<CFString, CFType>> {
    let format = CFNumber::new_i32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange as i32);
    let surface = CFDictionary::<CFString, CFType>::empty();
    // SAFETY: These are CoreVideo's constant keys.
    let keys = unsafe { [kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey] };
    CFDictionary::from_slices(&keys, &[format.as_ref(), surface.as_ref(), CFBoolean::new(true).as_ref()])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_parameter_set_gives_no_format_instead_of_panicking() {
        assert!(format(&ParameterSets { sets: vec![vec![]], length_size: 4 }).is_none());
        assert!(format(&ParameterSets { sets: vec![], length_size: 4 }).is_none());
    }
}
