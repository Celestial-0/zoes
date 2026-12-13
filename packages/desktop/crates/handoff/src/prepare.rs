use crate::Host;

pub fn write_in_pieces(host: &dyn Host, path: &str, data: &[u8], piece: usize) -> Result<(), String> {
    host.write(path, &[]).map_err(|e| e.to_string())?;
    for part in data.chunks(piece) {
        crate::transcript::frame(part).and_then(|f| host.append_frame(path, &f)).map_err(|e| e.to_string())?;
    }
    match host.size(path).map_err(|e| e.to_string())? {
        Some(n) if n == data.len() as u64 => Ok(()),
        _ => Err("The project’s history didn’t arrive whole".into()),
    }
}
