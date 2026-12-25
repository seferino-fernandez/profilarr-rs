//! One buffered write of stdout, where a closed reader is not a failure.

use std::io::{self, BufWriter, ErrorKind, Write};

/// Renders through one buffer and flushes it once.
///
/// A broken pipe ends rendering successfully, because the reader has all it
/// asked for; every other error reaches the caller.
pub(crate) fn write_buffered<W: Write>(
    writer: W,
    render: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> io::Result<()> {
    let mut writer = BufWriter::new(writer);
    let result = render(&mut writer).and_then(|()| writer.flush());
    // Prevent Drop from retrying buffered bytes after a failed write or flush.
    let _parts = writer.into_parts();
    match result {
        Err(error) if error.kind() == ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use std::io::{ErrorKind, Write};

    use super::write_buffered;

    #[derive(Default)]
    struct Writer {
        bytes: Vec<u8>,
        writes: usize,
        flushes: usize,
        write_error: Option<ErrorKind>,
        flush_error: Option<ErrorKind>,
    }

    impl Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.writes = self.writes.saturating_add(1);
            if let Some(kind) = self.write_error {
                return Err(kind.into());
            }
            self.bytes.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes = self.flushes.saturating_add(1);
            self.flush_error.map_or(Ok(()), |kind| Err(kind.into()))
        }
    }

    #[test]
    fn output_is_written_and_flushed_once() {
        let mut writer = Writer::default();
        write_buffered(&mut writer, |out| {
            out.write_all(b"a\n")?;
            out.write_all(b"b\n")
        })
        .unwrap();
        assert_eq!(writer.bytes, b"a\nb\n");
        assert_eq!(writer.writes, 1);
        assert_eq!(writer.flushes, 1);
    }

    #[test]
    fn write_and_flush_errors_follow_the_same_policy_without_retries() {
        for (kind, expected) in [
            (ErrorKind::BrokenPipe, Ok(())),
            (
                ErrorKind::PermissionDenied,
                Err(ErrorKind::PermissionDenied),
            ),
        ] {
            for during_flush in [false, true] {
                // Small data fails while draining at the final flush; large
                // data fails during rendering.
                for size in [16, 16_384] {
                    let mut writer = Writer {
                        write_error: (!during_flush).then_some(kind),
                        flush_error: during_flush.then_some(kind),
                        ..Writer::default()
                    };
                    let result =
                        write_buffered(&mut writer, |out| out.write_all(&vec![b'x'; size]));
                    assert_eq!(result.map_err(|error| error.kind()), expected);
                    assert_eq!(writer.writes, 1, "must not retry on drop");
                    assert_eq!(writer.flushes, usize::from(during_flush));
                }
            }
        }
    }
}
