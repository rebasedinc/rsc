fn place(value: Value) {
    match value {
        Value::Minimum => write!(
            formatter,
            "a message with {} and {} fits the row of a block",
            first, two
        ),
        Value::Decimal(ref decimal) => serde_json::Number::from_str(&decimal.to_string())
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer),
        Value::Missing => {
            return Ok(Self {
                utc_offset,
                is_daylight,
                abbreviation: None,
            });
        }
        Value::Size(size) => {
            if size == 0 {
                first(size)
            } else {
                second(size)
            }
        }
        Value::Struct(record) => Ok(derive_projection_struct_union(
            context,
            record,
            Client::ProjectDerive,
            attributes,
        )),
        Value::Inline(left, right) => {
            left == right
                && (0..CAPACITY)
                    .filter(|&i| i < left as usize)
                    .all(|i| a[i] == b[i])
        }
        Value::Range(ref start, ref end) => Relative {
            start: start.clone(),
            end: end.clone(),
        },
        Value::Unsafe => unsafe { release(pointer) },
        Value::Header => {
            match translation_table_with_a_long_name.runtime_data_map(segment, value) {
                _ => {}
            }
        }
    }
}
