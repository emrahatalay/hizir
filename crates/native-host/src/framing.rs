//! Native messaging framing: a 32-bit length in native byte order, then UTF-8 JSON.

use std::io::{self, Read, Write};

/// Chrome refuses messages from the host above 1 MiB; requests are tiny, so cap input too.
pub const MAX_MESSAGE: usize = 1024 * 1024;

/// Reads one message; `Ok(None)` at a clean end of input (the browser closed the port).
pub fn read_message(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0u8; 4];
    match input.read_exact(&mut length) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = usize::try_from(u32::from_ne_bytes(length)).unwrap_or(usize::MAX);
    if length > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too large",
        ));
    }
    let mut body = vec![0u8; length];
    input.read_exact(&mut body)?;
    Ok(Some(body))
}

pub fn write_message(output: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let length = u32::try_from(body.len())
        .ok()
        .filter(|length| *length as usize <= MAX_MESSAGE)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "message too large"))?;
    output.write_all(&length.to_ne_bytes())?;
    output.write_all(body)?;
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_clean_eof() {
        let mut buffer = Vec::new();
        write_message(&mut buffer, b"{\"a\":1}").unwrap();
        write_message(&mut buffer, b"{}").unwrap();
        let mut input = buffer.as_slice();
        assert_eq!(read_message(&mut input).unwrap().unwrap(), b"{\"a\":1}");
        assert_eq!(read_message(&mut input).unwrap().unwrap(), b"{}");
        assert!(read_message(&mut input).unwrap().is_none());
    }

    #[test]
    fn oversized_length_is_rejected() {
        let length = u32::try_from(MAX_MESSAGE + 1).unwrap().to_ne_bytes();
        assert!(read_message(&mut length.as_slice()).is_err());
    }
}
