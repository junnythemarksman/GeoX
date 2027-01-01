//! Worker replies contain positional rows. Measure the published bytes
//! separately because each JSON record repeats all its property names.

use std::io::{self, Write};

use serde_json::Value;

use super::{geojson, OutputColumn, Record};

pub(super) struct Size {
    pub used: usize,
    pub limit: usize,
}

impl Write for Size {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.used {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
        self.used += bytes.len();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(super) fn json(
    columns: &[OutputColumn],
    rows: &[Vec<Value>],
    point: Option<usize>,
    limit: usize,
) -> io::Result<Vec<u8>> {
    let write = |mut out: &mut dyn Write| -> io::Result<()> {
        if let Some(index) = point {
            geojson::write(&mut out, columns, rows, index)?;
        } else {
            out.write_all(b"[")?;
            for (index, row) in rows.iter().enumerate() {
                if index != 0 {
                    out.write_all(b",")?;
                }
                serde_json::to_writer(&mut out, &Record { columns, row })?;
            }
            out.write_all(b"]")?;
        }
        out.write_all(b"\n")
    };
    let mut size = Size { used: 0, limit };
    write(&mut size)?;
    let mut bytes = vec![0; size.used];
    let mut remaining = bytes.as_mut_slice();
    write(&mut remaining)?;
    if !remaining.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(bytes)
}

#[test]
fn encoded_size_includes_repeated_names_escaping_and_newline() {
    use crate::job::ColumnType;
    use serde_json::json;
    let columns = [
        OutputColumn {
            name: "p".into(),
            json: true,
            storage: Some(ColumnType::Point),
            nullable: false,
        },
        OutputColumn {
            name: "attribute".repeat(100),
            json: false,
            storage: Some(ColumnType::String),
            nullable: true,
        },
    ];
    let rows = vec![vec![json!({"lon":40,"lat":45}), json!("東京\n\"")]; 3];
    for point in [None, Some(0)] {
        let bytes = json(&columns, &rows, point, 4096).unwrap();
        assert_eq!(bytes.last(), Some(&b'\n'));
        assert!(bytes.len() > 3 * columns[1].name.len());
        assert_eq!(json(&columns, &rows, point, bytes.len()).unwrap(), bytes);
        for limit in [0, 10, 1024, bytes.len() - 1] {
            assert_eq!(
                json(&columns, &rows, point, limit).unwrap_err().kind(),
                io::ErrorKind::FileTooLarge
            );
        }
    }
}
