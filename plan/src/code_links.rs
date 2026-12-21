//! The product link header is also the plan crate's build input. It selects
//! the representation before the registry that includes the links compiles.

/// Start a generated registry with its owned bytecode policy.
pub const fn header(paged: bool) -> &'static str {
    if paged {
        "{\n    const PAGED_CODE: bool = true;\n"
    } else {
        "{\n    const PAGED_CODE: bool = false;\n"
    }
}

/// This decoder selection also links the optional table into the product's plan type.
pub const FIELD_DEFAULTS: &str = ".with_field_defaults()";

/// Origin archives select their reader before the product links are available.
pub const ORIGIN_DEFAULTS: &str = "+defaults";
