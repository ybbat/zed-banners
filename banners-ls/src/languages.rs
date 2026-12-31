pub fn markers(language_id: &str) -> &'static [&'static str] {
    match language_id {
        "c" | "cpp" | "javascript" | "typescript" | "typescriptreact" | "go" | "rust" => {
            &["//", "///"]
        }
        "cmake" | "python" | "shellscript" | "toml" => &["#", "##"],
        _ => &[],
    }
}
