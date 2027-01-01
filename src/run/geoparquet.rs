//! Flat, uncompressed Parquet v1 with one 2D WKB geometry column.
//! The worker never gains a writable file. The parent computes the exact
//! byte count before allocating the result and writes into a fixed slice.

use std::io::{self, Write};

use polars_parquet_format as pq;
use pq::thrift::{protocol::TCompactOutputProtocol as Compact, Result};
use pq::{Encoding, FieldRepetitionType, Type};
use serde_json::{json, Value};

use super::encoding::Size;
use crate::job::{ColumnType, OutputColumn};
use crate::registry::{WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y};

fn geometry(column: &OutputColumn) -> bool {
    column.storage.and_then(ColumnType::geometry).is_some()
}

pub(super) fn supported(columns: &[OutputColumn]) -> bool {
    // Keep the schema, footer descriptors and the geo entry separately
    // bounded, even when the query returns no rows.
    columns.len() <= 4096
        && columns.iter().map(|c| c.name.len()).sum::<usize>() <= 1 << 20
        && columns
            .iter()
            .all(|c| c.storage.is_some() && c.json == geometry(c) && !(c.json && c.nullable))
        && columns.iter().filter(|c| geometry(c)).count() == 1
}

fn geo(columns: &[OutputColumn]) -> Result<pq::KeyValue> {
    let p = columns.iter().find(|c| geometry(c)).ok_or_else(invalid)?;
    let meta = p
        .storage
        .and_then(ColumnType::geometry)
        .ok_or_else(invalid)?;
    let mut field = json!({"encoding":"WKB", "geometry_types":[meta.kind], "edges":"planar"});
    if meta.crs == "EPSG:3857" {
        field["crs"] =
            serde_json::from_str(include_str!("../../worker/src/input/crs/epsg3857.json"))
                .map_err(|_| invalid())?;
    }
    let metadata = json!({
        "version":"1.1.0", "primary_column":p.name, "columns":{(p.name.clone()):field}
    })
    .to_string();
    if metadata.len() > 1 << 20 {
        return Err(invalid().into());
    }
    Ok(pq::KeyValue::new("geo".into(), metadata))
}

fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

pub(super) fn encode(
    columns: &[OutputColumn],
    rows: &[Vec<Value>],
    limit: usize,
) -> Result<Vec<u8>> {
    if !supported(columns) || rows.iter().any(|row| row.len() != columns.len()) {
        return Err(invalid().into());
    }
    let count = i32::try_from(rows.len())?;
    let mut size = Size { used: 0, limit };
    size.write_all(b"PAR1")?;
    let mut schema = vec![pq::SchemaElement {
        name: "schema".into(),
        num_children: Some(columns.len() as i32),
        type_: None,
        type_length: None,
        repetition_type: None,
        converted_type: None,
        scale: None,
        precision: None,
        field_id: None,
        logical_type: None,
    }];
    let mut headers = Vec::new();
    let mut chunks = Vec::new();
    for (index, column) in columns.iter().enumerate() {
        let ty = column.storage.ok_or_else(invalid)?;
        let physical = match ty {
            ColumnType::Bool => Type::BOOLEAN,
            ColumnType::Int64 => Type::INT64,
            ColumnType::Float64 => Type::DOUBLE,
            _ => Type::BYTE_ARRAY,
        };
        schema.push(pq::SchemaElement {
            name: column.name.clone(),
            type_: Some(physical),
            repetition_type: Some(if column.nullable {
                FieldRepetitionType::OPTIONAL
            } else {
                FieldRepetitionType::REQUIRED
            }),
            converted_type: matches!(ty, ColumnType::String | ColumnType::Timestamp)
                .then_some(pq::ConvertedType::UTF8),
            logical_type: matches!(ty, ColumnType::String | ColumnType::Timestamp)
                .then(|| pq::LogicalType::STRING(Default::default())),
            type_length: None,
            num_children: None,
            scale: None,
            precision: None,
            field_id: None,
        });
        if count == 0 {
            continue;
        }
        // Measure the body first. The actual file stores the header first.
        let offset = size.used;
        body(&mut size, rows, index, column)?;
        let len = i32::try_from(size.used - offset)?;
        let header = pq::PageHeader {
            type_: pq::PageType::DATA_PAGE,
            compressed_page_size: len,
            uncompressed_page_size: len,
            data_page_header: Some(pq::DataPageHeader::new(
                count,
                Encoding::PLAIN,
                Encoding::RLE,
                Encoding::RLE,
                None,
            )),
            data_page_header_v2: None,
            crc: None,
            index_page_header: None,
            dictionary_page_header: None,
        };
        header.write_to_out_protocol(&mut Compact::new(&mut size))?;
        headers.push(header);
        let bytes = (size.used - offset) as i64;
        let meta = pq::ColumnMetaData {
            type_: physical,
            encodings: vec![Encoding::PLAIN, Encoding::RLE],
            path_in_schema: vec![column.name.clone()],
            codec: pq::CompressionCodec::UNCOMPRESSED,
            num_values: i64::from(count),
            total_uncompressed_size: bytes,
            total_compressed_size: bytes,
            data_page_offset: offset as i64,
            key_value_metadata: None,
            index_page_offset: None,
            dictionary_page_offset: None,
            statistics: None,
            encoding_stats: None,
            bloom_filter_offset: None,
            bloom_filter_length: None,
            size_statistics: None,
        };
        chunks.push(pq::ColumnChunk {
            file_offset: 0,
            file_path: None,
            meta_data: Some(meta),
            offset_index_offset: None,
            offset_index_length: None,
            column_index_offset: None,
            column_index_length: None,
            crypto_metadata: None,
            encrypted_column_metadata: None,
        });
    }
    let bytes = (size.used - 4) as i64;
    let row_groups = if count == 0 {
        vec![]
    } else {
        vec![pq::RowGroup::new(
            chunks,
            bytes,
            i64::from(count),
            None,
            4,
            bytes,
            None,
        )]
    };
    let metadata = pq::FileMetaData {
        version: 1,
        schema,
        num_rows: i64::from(count),
        row_groups,
        key_value_metadata: Some(vec![geo(columns)?]),
        created_by: Some(concat!("GeoX ", env!("CARGO_PKG_VERSION")).into()),
        column_orders: None,
        encryption_algorithm: None,
        footer_signing_key_metadata: None,
    };
    let start = size.used;
    metadata.write_to_out_protocol(&mut Compact::new(&mut size))?;
    let footer_length = u32::try_from(size.used - start)?;
    size.write_all(&[0; 8])?;

    let mut file = vec![0; size.used];
    let mut out = file.as_mut_slice();
    out.write_all(b"PAR1")?;
    for (index, header) in headers.iter().enumerate() {
        header.write_to_out_protocol(&mut Compact::new(&mut out))?;
        body(&mut out, rows, index, &columns[index])?;
    }
    metadata.write_to_out_protocol(&mut Compact::new(&mut out))?;
    out.write_all(&footer_length.to_le_bytes())?;
    out.write_all(b"PAR1")?;
    if !out.is_empty() {
        return Err(invalid().into());
    }
    Ok(file)
}

fn body(
    out: &mut impl Write,
    rows: &[Vec<Value>],
    index: usize,
    column: &OutputColumn,
) -> io::Result<()> {
    // Flat optional fields have one-bit definition levels. Use bit-packed
    // hybrid runs of at most 63 groups of 8, so the ULEB128 header is always
    // one byte. Only the final group can need zero padding.
    if column.nullable {
        let groups = rows.len().div_ceil(8);
        let length = groups + groups.div_ceil(63);
        out.write_all(&(length as u32).to_le_bytes())?;
        for run in rows.chunks(63 * 8) {
            out.write_all(&[(run.len().div_ceil(8) as u8) * 2 + 1])?;
            for group in run.chunks(8) {
                let mut mask = 0_u8;
                for (bit, row) in group.iter().enumerate() {
                    mask |= u8::from(!row[index].is_null()) << bit;
                }
                out.write_all(&[mask])?;
            }
        }
    }
    let ty = column.storage.ok_or_else(invalid)?;
    let (mut bits, mut filled) = (0_u8, 0);
    for row in rows {
        let value = &row[index];
        if value.is_null() && column.nullable {
            continue;
        }
        match ty {
            ColumnType::Int64 => {
                out.write_all(&value.as_i64().ok_or_else(invalid)?.to_le_bytes())?
            }
            ColumnType::Float64 => {
                out.write_all(&value.as_f64().ok_or_else(invalid)?.to_le_bytes())?
            }
            ColumnType::String | ColumnType::Timestamp => {
                let bytes = value.as_str().ok_or_else(invalid)?.as_bytes();
                out.write_all(&(i32::try_from(bytes.len()).map_err(|_| invalid())?).to_le_bytes())?;
                out.write_all(bytes)?;
            }
            ColumnType::Bool => {
                bits |= u8::from(value.as_bool().ok_or_else(invalid)?) << filled;
                filled += 1;
                if filled == 8 {
                    out.write_all(&[bits])?;
                    bits = 0;
                    filled = 0;
                }
            }
            ColumnType::Polygon
            | ColumnType::WebMercatorPolygon
            | ColumnType::MultiPolygon
            | ColumnType::WebMercatorMultiPolygon => {
                let polygon = super::geojson::polygon(value, ty)?;
                let bytes = polygon.wkb();
                out.write_all(&(bytes.len() as i32).to_le_bytes())?;
                out.write_all(&bytes)?;
            }
            ColumnType::Point | ColumnType::WebMercator => {
                let [x, y] = if ty == ColumnType::Point {
                    super::geojson::coordinates(value).ok_or_else(invalid)?
                } else {
                    let x = value["x"].as_f64().ok_or_else(invalid)?;
                    let y = value["y"].as_f64().ok_or_else(invalid)?;
                    if value.as_object().ok_or_else(invalid)?.len() != 2
                        || x.abs() > WEB_MERCATOR_MAX_X
                        || y.abs() > WEB_MERCATOR_MAX_Y
                    {
                        return Err(invalid());
                    }
                    [x, y]
                };
                // PLAIN byte length, little-endian WKB marker and Point tag.
                out.write_all(&[21, 0, 0, 0, 1, 1, 0, 0, 0])?;
                out.write_all(&x.to_le_bytes())?;
                out.write_all(&y.to_le_bytes())?;
            }
        }
    }
    if filled != 0 {
        out.write_all(&[bits])?;
    }
    Ok(())
}

#[test]
fn exact_preflight_counts_headers_wkb_and_footer() {
    for ty in [ColumnType::Point, ColumnType::WebMercator] {
        let columns = [OutputColumn {
            name: "p".into(),
            json: true,
            storage: Some(ty),
            nullable: false,
        }];
        let value = if ty == ColumnType::Point {
            json!({"lon": -180, "lat": 90})
        } else {
            json!({"x": WEB_MERCATOR_MAX_X, "y": -WEB_MERCATOR_MAX_Y})
        };
        let rows = [vec![value]];
        let file = encode(&columns, &rows, 65536).unwrap();
        assert_eq!(encode(&columns, &rows, file.len()).unwrap(), file);
        for short in [0, 3, 8, 29, file.len() - 1] {
            assert!(encode(&columns, &rows, short).is_err());
        }
        for invalid in [
            Value::Null,
            json!({"lon":181, "lat":0}),
            json!({"x":0, "y":2.1e7}),
        ] {
            assert!(encode(&columns, &[vec![invalid]], 65536).is_err());
        }
    }
}
