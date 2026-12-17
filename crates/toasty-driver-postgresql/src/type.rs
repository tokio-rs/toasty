use toasty_core::schema::db;
use tokio_postgres::types::Type;

/// Converts a database storage type to a PostgreSQL wire type.
pub(crate) fn to_postgres_type(ty: &db::Type) -> &'static Type {
    match ty {
        db::Type::Boolean => &Type::BOOL,
        db::Type::Float(4) => &Type::FLOAT4,
        db::Type::Float(8) => &Type::FLOAT8,
        // Same widths as the column DDL: `int(N)` and `uint(N)` may use any
        // width from 1 to 8 bytes.
        db::Type::Integer(1..=2) => &Type::INT2,
        db::Type::Integer(3..=4) => &Type::INT4,
        db::Type::Integer(5..=8) => &Type::INT8,
        db::Type::UnsignedInteger(1) => &Type::INT2,
        db::Type::UnsignedInteger(2) => &Type::INT4,
        db::Type::UnsignedInteger(3..=8) => &Type::INT8,
        db::Type::Text | db::Type::VarChar(_) => &Type::TEXT,
        db::Type::Uuid => &Type::UUID,
        db::Type::Numeric(_) => &Type::NUMERIC,
        db::Type::Blob | db::Type::Binary(_) => &Type::BYTEA,
        db::Type::Timestamp(_) => &Type::TIMESTAMPTZ,
        db::Type::Date => &Type::DATE,
        db::Type::Time(_) => &Type::TIME,
        db::Type::DateTime(_) => &Type::TIMESTAMP,
        db::Type::Cidr => &Type::CIDR,
        db::Type::Inet => &Type::INET,
        db::Type::MacAddr => &Type::MACADDR,
        db::Type::MacAddr8 => &Type::MACADDR8,
        // Enum types are handled separately via the cached OID map;
        // fall back to TEXT if we reach here (shouldn't happen in practice).
        db::Type::Enum(_) => &Type::TEXT,
        db::Type::List(elem) => array_type_of(to_postgres_type(elem)),
        // `#[document]` columns: `jsonb` for the binary encoding. The text
        // encoding (`#[document(text)]`) is not yet wired up.
        db::Type::Document { binary: true } => &Type::JSONB,
        db::Type::Document { binary: false } => &Type::JSON,
        db::Type::Json => &Type::JSON,
        db::Type::Jsonb => &Type::JSONB,
        _ => todo!("to_postgres_type; db_ty={ty:#?}"),
    }
}

/// Returns the PostgreSQL array type whose element type is `elem`.
pub(crate) fn array_type_of(elem: &Type) -> &'static Type {
    match *elem {
        Type::BOOL => &Type::BOOL_ARRAY,
        Type::INT2 => &Type::INT2_ARRAY,
        Type::INT4 => &Type::INT4_ARRAY,
        Type::INT8 => &Type::INT8_ARRAY,
        Type::FLOAT4 => &Type::FLOAT4_ARRAY,
        Type::FLOAT8 => &Type::FLOAT8_ARRAY,
        Type::TEXT => &Type::TEXT_ARRAY,
        Type::VARCHAR => &Type::VARCHAR_ARRAY,
        Type::BYTEA => &Type::BYTEA_ARRAY,
        Type::UUID => &Type::UUID_ARRAY,
        Type::NUMERIC => &Type::NUMERIC_ARRAY,
        Type::TIMESTAMP => &Type::TIMESTAMP_ARRAY,
        Type::TIMESTAMPTZ => &Type::TIMESTAMPTZ_ARRAY,
        Type::DATE => &Type::DATE_ARRAY,
        Type::TIME => &Type::TIME_ARRAY,
        Type::CIDR => &Type::CIDR_ARRAY,
        Type::INET => &Type::INET_ARRAY,
        Type::MACADDR => &Type::MACADDR_ARRAY,
        Type::MACADDR8 => &Type::MACADDR8_ARRAY,
        _ => todo!("no PostgreSQL array type for element type {elem:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_widths_match_column_ddl() {
        let (int2, int4, int8) = (&Type::INT2, &Type::INT4, &Type::INT8);
        let signed = [int2, int2, int4, int4, int8, int8, int8, int8];
        let unsigned = [int2, int4, int8, int8, int8, int8, int8, int8];

        for (size, (signed, unsigned)) in (1..=8).zip(signed.into_iter().zip(unsigned)) {
            assert_eq!(to_postgres_type(&db::Type::Integer(size)), signed);
            assert_eq!(to_postgres_type(&db::Type::UnsignedInteger(size)), unsigned);
        }
    }
}
