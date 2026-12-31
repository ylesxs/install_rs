use std::fs::File;
use std::io::{self, BufReader, ErrorKind, Read, Seek, SeekFrom, Take, Write};

use flate2::{read::ZlibDecoder, write::ZlibEncoder};
use zstd::stream::{read::Decoder as ZstdDecoder, write::Encoder as ZstdEncoder};

use super::Compression;

const ZSTD_LEVEL: i32 = 10;
// Bound decoder memory even for an untrusted frame header in a 32-bit setup.
const MAX_WINDOW_LOG: u32 = 24;

pub(crate) fn write(
    input: &mut File,
    output: &mut File,
    length: u64,
    compression: Compression,
) -> io::Result<u64> {
    let start = output.stream_position()?;
    encode(input, output, length, compression)?;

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

fn encode(
    input: &mut impl Read,
    output: &mut impl Write,
    length: u64,
    compression: Compression,
) -> io::Result<()> {
    match compression {
        Compression::Zlib => {
            let mut encoder = ZlibEncoder::new(output, flate2::Compression::default());
            copy_exact(input, &mut encoder, length)?;
            encoder.finish()?;
        }
        Compression::Zstd => {
            let mut encoder = ZstdEncoder::new(output, ZSTD_LEVEL)?;
            encoder.include_checksum(true)?;
            encoder.set_pledged_src_size(Some(length))?;
            copy_exact(input, &mut encoder, length)?;
            encoder.finish()?;
        }
    }
    Ok(())
}

fn copy_exact(input: &mut impl Read, mut output: impl Write, length: u64) -> io::Result<()> {
    let copied = io::copy(&mut (&mut *input).take(length), &mut output)?;
    if copied != length || input.read(&mut [0])? != 0 {
        return Err(io::Error::new(
            ErrorKind::InvalidData,
            "resource changed size while being packed",
        ));
    }
    Ok(())
}

pub(crate) enum Reader<R: Read> {
    Stored(Take<R>),
    Zlib {
        decoder: Box<ZlibDecoder<Take<R>>>,
        stored_length: u64,
        remaining: u64,
    },
    Zstd {
        decoder: ZstdDecoder<'static, BufReader<Take<R>>>,
        remaining: u64,
    },
}

impl<R: Read> Reader<R> {
    pub(crate) fn new(
        input: R,
        stored_length: u64,
        length: u64,
        compression: Compression,
    ) -> io::Result<Self> {
        let input = input.take(stored_length);
        if stored_length == length {
            return Ok(Self::Stored(input));
        }
        match compression {
            Compression::Zlib => Ok(Self::Zlib {
                decoder: Box::new(ZlibDecoder::new(input)),
                stored_length,
                remaining: length,
            }),
            Compression::Zstd => {
                let mut decoder = ZstdDecoder::new(input)?.single_frame();
                decoder.window_log_max(MAX_WINDOW_LOG)?;
                Ok(Self::Zstd {
                    decoder,
                    remaining: length,
                })
            }
        }
    }
}

impl<R: Read> Read for Reader<R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let complete = match self {
            Self::Stored(input) => return input.read(buffer),
            Self::Zlib {
                decoder,
                stored_length,
                remaining,
            } => {
                if *remaining > 0 {
                    return read_chunk(decoder, buffer, remaining);
                }
                decoder.read(&mut [0])? == 0 && decoder.total_in() == *stored_length
            }
            Self::Zstd { decoder, remaining } => {
                if *remaining > 0 {
                    return read_chunk(decoder, buffer, remaining);
                }
                // Finish the checksum, then reject both buffered and unread trailing bytes.
                decoder.read(&mut [0])? == 0
                    && decoder.get_ref().buffer().is_empty()
                    && decoder.get_ref().get_ref().limit() == 0
            }
        };
        if !complete {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "compressed resource does not match its index",
            ));
        }
        Ok(0)
    }
}

fn read_chunk(
    decoder: &mut impl Read,
    buffer: &mut [u8],
    remaining: &mut u64,
) -> io::Result<usize> {
    let limit = (*remaining).min(buffer.len() as u64) as usize;
    let read = decoder.read(&mut buffer[..limit])?;
    if read == 0 {
        return Err(ErrorKind::UnexpectedEof.into());
    }
    *remaining -= read as u64;
    Ok(read)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pack(input: &[u8], compression: Compression) -> Vec<u8> {
        let mut packed = Vec::new();
        encode(
            &mut &input[..],
            &mut packed,
            input.len() as u64,
            compression,
        )
        .unwrap();
        packed
    }

    fn unpack(packed: &[u8], length: u64, compression: Compression) -> io::Result<Vec<u8>> {
        let mut output = Vec::new();
        Reader::new(packed, packed.len() as u64, length, compression)?.read_to_end(&mut output)?;
        Ok(output)
    }

    #[test]
    fn decodes_exactly_one_complete_compressed_resource() {
        let input = [b'a'; 1024];
        for compression in [Compression::Zlib, Compression::Zstd] {
            let mut packed = pack(&input, compression);
            assert_eq!(unpack(&packed, 1024, compression).unwrap(), input);
            packed.push(0);
            assert!(unpack(&packed, 1024, compression).is_err());
        }
    }

    #[test]
    fn zstd_rejects_corruption_truncation_and_concatenated_frames() {
        let codec = Compression::Zstd;
        let mut packed = pack(&[42; 4096], codec);
        assert!(unpack(&packed[..packed.len() - 1], 4096, codec).is_err());
        assert!(unpack(&packed.repeat(2), 4096, codec).is_err());
        assert!(unpack(&packed, 4097, codec).is_err());
        *packed.last_mut().unwrap() ^= 1;
        assert!(unpack(&packed, 4096, codec).is_err());
    }

    #[test]
    fn stored_entries_read_only_their_own_bytes_in_both_formats() {
        for codec in [Compression::Zlib, Compression::Zstd] {
            let mut buf = Vec::new();
            Reader::new(&b"rawnext"[..], 3, 3, codec)
                .unwrap()
                .read_to_end(&mut buf)
                .unwrap();
            assert_eq!(buf, b"raw");
        }
    }

    #[test]
    fn rejects_compressed_data_that_exceeds_its_declared_length() {
        for compression in [Compression::Zlib, Compression::Zstd] {
            let packed = pack(&[b'b'; 1024], compression);
            let mut output = Vec::new();
            let result = Reader::new(packed.as_slice(), packed.len() as u64, 512, compression)
                .unwrap()
                .read_to_end(&mut output);
            assert_eq!(result.unwrap_err().kind(), ErrorKind::InvalidData);
            assert_eq!(output.len(), 512);
        }
    }
}
