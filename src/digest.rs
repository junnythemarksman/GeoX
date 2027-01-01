//! The digest notation shared by plans and run manifests.

use std::fmt::Write;
use std::io::{self, Read};

use sha2::{Digest, Sha256};

pub fn bytes(data: &[u8]) -> String {
    encode(Sha256::digest(data))
}

/// Reads exactly `length` bytes. A shorter file is an error, and a growing
/// file cannot extend the read beyond its checked size.
pub fn read(mut source: impl Read, mut length: u64) -> io::Result<String> {
    let mut hash = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    while length > 0 {
        let size = length.min(buffer.len() as u64) as usize;
        source.read_exact(&mut buffer[..size])?;
        hash.update(&buffer[..size]);
        length -= size as u64;
    }
    Ok(encode(hash.finalize()))
}

fn encode(digest: impl AsRef<[u8]>) -> String {
    let mut hash = "sha256:".to_owned();
    for byte in digest.as_ref() {
        write!(hash, "{byte:02x}").expect("a String accepts every write");
    }
    hash
}

#[test]
fn a_digest_read_stops_at_the_checked_length_and_rejects_a_short_file() {
    let data = vec![7; 128 * 1024 + 3];
    let mut input = data.as_slice();
    let length = data.len() - 1;
    assert_eq!(
        read(&mut input, length as u64).unwrap(),
        bytes(&data[..length])
    );
    assert_eq!(input, &[7]);
    assert_eq!(
        read(input, 2).unwrap_err().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert_eq!(read(input, 0).unwrap(), bytes(&[]));
}
