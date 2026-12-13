const FRAME: usize = 16 << 20;

pub(crate) fn frame(piece: &[u8]) -> std::io::Result<Vec<u8>> {
    let mut zstd = zstd::bulk::Compressor::new(1)?;
    zstd.set_parameter(zstd::zstd_safe::CParameter::WindowLog(FRAME.ilog2()))?;
    zstd.set_parameter(zstd::zstd_safe::CParameter::EnableLongDistanceMatching(true))?;
    zstd.compress(piece)
}
