use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Take, Write};

use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};

pub(crate) fn write(input: &mut File, output: &mut File, length: u64) -> io::Result<u64> {
    let start = output.stream_position()?;
    let mut encoder = ZlibEncoder::new(&mut *output, Compression::default());
    copy_exact(input, &mut encoder, length)?;
    encoder.finish()?;

    let stored_length = output.stream_position()? - start;
    if stored_length < length {
        return Ok(stored_length);
    }

    output.set_len(start)?;
    output.seek(SeekFrom::Start(start))?;
    input.rewind()?;
    copy_exact(input, output, length)?;
    Ok(length)
}

fn copy_exact(input: &mut File, mut output: impl Write, length: u64) -> io::Result<()> {
    let copied = io::copy(&mut (&mut *input).take(length), &mut output)?;
    if copied != length || input.read(&mut [0])? != 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "resource changed size while being packed",
        ));
    }
    Ok(())
}

pub(crate) enum Reader<R> {
    Stored(Take<R>),
    Compressed {
        decoder: Box<ZlibDecoder<Take<R>>>,
        stored_length: u64,
        remaining: u64,
    },
}

impl<R: Read> Reader<R> {
    pub(crate) fn new(input: R, stored_length: u64, length: u64) -> Self {
        let input = input.take(stored_length);
        if stored_length == length {
            Self::Stored(input)
        } else {
            Self::Compressed {
                decoder: Box::new(ZlibDecoder::new(input)),
                stored_length,
                remaining: length,
            }
        }
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (decoder, stored_length, remaining) = match self {
            Self::Stored(input) => return input.read(buffer),
            Self::Compressed {
                decoder,
                stored_length,
                remaining,
            } => (decoder, *stored_length, remaining),
        };
        if buffer.is_empty() {
            return Ok(0);
        }
        if *remaining == 0 {
            // Reading through the end of the stream verifies the zlib checksum.
            if decoder.read(&mut [0])? != 0 || decoder.total_in() != stored_length {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    "compressed resource does not match its index",
                ));
            }
            return Ok(0);
        }

        let limit = (*remaining).min(buffer.len() as u64) as usize;
        let read = decoder.read(&mut buffer[..limit])?;
        if read == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        *remaining -= read as u64;
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_exactly_one_complete_compressed_resource() {
        let input = [b'a'; 1024];
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&input).unwrap();
        let mut packed = encoder.finish().unwrap();

        let mut output = Vec::new();
        Reader::new(packed.as_slice(), packed.len() as u64, input.len() as u64)
            .read_to_end(&mut output)
            .unwrap();
        assert_eq!(output, input);

        packed.push(0);
        assert!(
            Reader::new(packed.as_slice(), packed.len() as u64, input.len() as u64)
                .read_to_end(&mut Vec::new())
                .is_err()
        );
    }

    #[test]
    fn rejects_compressed_data_that_exceeds_its_declared_length() {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(&[b'b'; 1024]).unwrap();
        let packed = encoder.finish().unwrap();
        let mut output = Vec::new();

        let result =
            Reader::new(packed.as_slice(), packed.len() as u64, 512).read_to_end(&mut output);
        assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
        assert_eq!(output.len(), 512);
    }
}
