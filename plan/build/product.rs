//! The wire reader and admission catalog must agree about which tables exist.
#[path = "../src/code_links.rs"]
mod code_links;

pub fn selected(plan: &str) -> (bool, bool) {
    println!("cargo:rerun-if-env-changed=EXACT_ORIGIN_CODE");
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    println!("cargo:rerun-if-changed={plan}/src/code_links.rs");
    println!("cargo:rerun-if-changed={plan}/build/product.rs");
    if let Ok(storage) = std::env::var("EXACT_ORIGIN_CODE") {
        let code = storage.strip_suffix(code_links::ORIGIN_DEFAULTS);
        let flat = match code.unwrap_or(&storage) {
            "flat" => true,
            "paged" => false,
            _ => panic!("regenerate the origin archive with flat or paged code"),
        };
        return (flat, code.is_some());
    }
    let Some(path) = std::env::var_os("EXACT_CORE_LINKS") else {
        return (false, true);
    };
    let path = std::path::Path::new(&path);
    println!("cargo:rerun-if-changed={}", path.display());
    let links = std::fs::read_to_string(path).expect("read the generated core links");
    (
        links.starts_with(code_links::header(false)),
        links.contains(code_links::FIELD_DEFAULTS),
    )
}
