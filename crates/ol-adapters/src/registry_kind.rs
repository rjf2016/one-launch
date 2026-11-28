use ol_platform_api::{Hive, RegistryKind, RegistryReader};

use crate::AdapterError;

const fn type_name(kind: RegistryKind) -> &'static str {
    match kind {
        RegistryKind::Text => "REG_SZ",
        RegistryKind::Dword => "REG_DWORD",
        RegistryKind::Binary => "REG_BINARY",
        RegistryKind::Other => "the types One Launch writes",
    }
}

// A value a switch writes has to be absent or of the type it writes: one of another type would read as absent, be written over, and be deleted by a rollback or a restore. The sentence names the value, never its data.
pub fn unclear_value(
    registry: &dyn RegistryReader,
    hive: Hive,
    key: &str,
    name: &str,
    written: RegistryKind,
) -> Result<Option<String>, AdapterError> {
    Ok(registry
        .kind_of(hive, key, name)?
        .filter(|kind| *kind != written)
        .map(|_| {
            format!(
                "{}\\{key}\\{name} is in the registry with a type other than {}. One Launch does not switch accounts or restore a snapshot while it is: it could not put the value back as it was.",
                hive.as_str(),
                type_name(written)
            )
        }))
}
