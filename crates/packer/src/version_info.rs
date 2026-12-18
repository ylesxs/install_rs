use std::io;

const HEADER_SIZE: usize = 6;

pub(crate) fn rename(data: &[u8], app_name: &str) -> io::Result<Vec<u8>> {
    if app_name.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "app_name contains a NUL character",
        ));
    }

    let root = Block::read(data)?;
    if !root.key_is("VS_VERSION_INFO") {
        return Err(invalid_block());
    }

    let name = utf16_bytes(app_name);
    let engine_name = utf16_bytes("InstallRs");
    root.rewrite_children(|child| {
        if child.key_is("StringFileInfo") {
            child.rewrite_children(|table| {
                if table.is_string_table() {
                    table.rewrite_children(|string| string.rename(&name, &engine_name))
                } else {
                    Ok(table.bytes.to_vec())
                }
            })
        } else {
            Ok(child.bytes.to_vec())
        }
    })
}

struct Block<'a> {
    bytes: &'a [u8],
    key: &'a [u8],
    value: &'a [u8],
    value_start: usize,
    value_end: usize,
    kind: u16,
}

impl<'a> Block<'a> {
    fn read(data: &'a [u8]) -> io::Result<Self> {
        let header = data.get(..HEADER_SIZE).ok_or_else(invalid_block)?;
        let length = usize::from(u16::from_le_bytes([header[0], header[1]]));
        let value_length = usize::from(u16::from_le_bytes([header[2], header[3]]));
        let kind = u16::from_le_bytes([header[4], header[5]]);
        let bytes = data.get(..length).ok_or_else(invalid_block)?;
        let key_offset = bytes
            .get(HEADER_SIZE..)
            .ok_or_else(invalid_block)?
            .as_chunks::<2>()
            .0
            .iter()
            .position(|&word| word == [0, 0])
            .ok_or_else(invalid_block)?;
        let key_end = HEADER_SIZE + key_offset * 2;
        // Text counts UTF-16 code units. Binary blocks count bytes.
        let value_bytes = match kind {
            0 => value_length,
            1 => value_length * 2,
            _ => return Err(invalid_block()),
        };
        let mut value_start = align4(key_end + 2);
        if value_bytes == 0 {
            value_start = value_start.min(bytes.len());
        }
        let value_end = value_start + value_bytes;
        let value = bytes
            .get(value_start..value_end)
            .ok_or_else(invalid_block)?;
        Ok(Self {
            bytes,
            key: &bytes[HEADER_SIZE..key_end],
            value,
            value_start,
            value_end,
            kind,
        })
    }

    fn key_is(&self, key: &str) -> bool {
        self.key_words().eq(key.encode_utf16())
    }

    fn key_words(&self) -> impl Iterator<Item = u16> + '_ {
        self.key
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
    }

    fn is_string_table(&self) -> bool {
        self.key.len() == 16
            && self
                .key_words()
                .all(|word| u8::try_from(word).is_ok_and(|byte| byte.is_ascii_hexdigit()))
    }

    fn rewrite_children(
        &self,
        mut rewrite: impl FnMut(Self) -> io::Result<Vec<u8>>,
    ) -> io::Result<Vec<u8>> {
        let mut rebuilt = self.bytes[..self.value_end].to_vec();
        let mut offset = align4(self.value_end);
        while offset < self.bytes.len() {
            let child = Self::read(&self.bytes[offset..])?;
            offset += align4(child.bytes.len());
            append_aligned(&mut rebuilt, &rewrite(child)?);
        }
        finish(rebuilt)
    }

    fn rename(&self, name: &[u8], engine_name: &[u8]) -> io::Result<Vec<u8>> {
        let suffix = if self.key_is("ProductName") {
            &[0, 0]
        } else if (self.key_is("FileDescription") || self.key_is("OriginalFilename"))
            && let Some(suffix) = self.value.strip_prefix(engine_name)
        {
            suffix
        } else {
            return Ok(self.bytes.to_vec());
        };

        if self.kind != 1 || !suffix.ends_with(&[0, 0]) {
            return Err(invalid_block());
        }
        let mut rebuilt = self.bytes[..self.value_start].to_vec();
        let value_length = encoded_length((name.len() + suffix.len()) / 2)?;
        rebuilt[2..4].copy_from_slice(&value_length);
        rebuilt.extend_from_slice(name);
        rebuilt.extend_from_slice(suffix);
        finish(rebuilt)
    }
}

fn utf16_bytes(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

fn align4(length: usize) -> usize {
    length.next_multiple_of(4)
}

fn append_aligned(output: &mut Vec<u8>, bytes: &[u8]) {
    output.resize(align4(output.len()), 0);
    output.extend_from_slice(bytes);
}

fn encoded_length(length: usize) -> io::Result<[u8; 2]> {
    u16::try_from(length).map(u16::to_le_bytes).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "installer version resource is too large",
        )
    })
}

fn finish(mut bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    let length = encoded_length(bytes.len())?;
    bytes[..2].copy_from_slice(&length);
    Ok(bytes)
}

fn invalid_block() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "invalid installer version resource",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(key: &str, kind: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
        let mut bytes = vec![0; HEADER_SIZE];
        let value_length = value.len() / (usize::from(kind) + 1);
        bytes[2..4].copy_from_slice(&(value_length as u16).to_le_bytes());
        bytes[4..6].copy_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(&utf16_bytes(key));
        bytes.extend_from_slice(&[0, 0]);
        append_aligned(&mut bytes, value);
        for child in children {
            append_aligned(&mut bytes, child);
        }
        finish(bytes).unwrap()
    }

    fn string(key: &str, value: &str) -> Vec<u8> {
        block(key, 1, &utf16_bytes(&format!("{value}\0")), &[])
    }

    fn template(name: &str) -> Vec<u8> {
        let metadata = |language: &str| {
            block(
                language,
                1,
                &[],
                &[
                    string("FileDescription", &format!("{name} Setup")),
                    string("FileVersion", "0.1.2"),
                    string("OriginalFilename", &format!("{name}-0.1.2-windows-x86.exe")),
                    string("ProductName", name),
                    string("ProductVersion", "0.1.2"),
                    string("UnknownField", "InstallRs remains here"),
                ],
            )
        };
        block(
            "VS_VERSION_INFO",
            0,
            &[7; 52],
            &[
                block(
                    "StringFileInfo",
                    1,
                    &[],
                    &[metadata("040904B0"), metadata("080404B0")],
                ),
                block(
                    "VarFileInfo",
                    1,
                    &[],
                    &[block("Translation", 0, &[9, 4, 176, 4, 4, 8, 176, 4], &[])],
                ),
                block("UnknownChild", 0, &[17, 18, 19], &[]),
            ],
        )
    }

    #[test]
    fn renames_every_string_table_and_keeps_other_metadata() {
        let original = template("InstallRs");
        for app_name in ["A", "演示应用 Demo 🚀"] {
            assert_eq!(rename(&original, app_name).unwrap(), template(app_name));
        }
    }

    #[test]
    fn rejects_truncated_and_invalid_nested_lengths() {
        let mut data = template("InstallRs");
        assert_eq!(
            rename(&data[..data.len() - 1], "App").unwrap_err().kind(),
            io::ErrorKind::InvalidData,
        );

        let string_info = align4(Block::read(&data).unwrap().value_end);
        data[string_info..string_info + 2].fill(0);
        assert_eq!(
            rename(&data, "App").unwrap_err().kind(),
            io::ErrorKind::InvalidData,
        );
    }

    #[test]
    fn rejects_names_that_cannot_be_stored_in_version_info() {
        let data = template("InstallRs");
        for app_name in ["App\0Name".to_owned(), "A".repeat(33_000)] {
            assert_eq!(
                rename(&data, &app_name).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
            );
        }
    }
}
