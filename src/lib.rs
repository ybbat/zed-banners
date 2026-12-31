use zed_extension_api::{
    self as zed, LanguageServerId, Result,
    serde_json::{self, json},
    settings::{LanguageSettings, LspSettings},
};

struct Banners;

const LANGUAGES: &[(&str, &str)] = &[
    ("C", "c"),
    ("C++", "cpp"),
    ("CMake", "cmake"),
    ("Rust", "rust"),
    ("Python", "python"),
    ("Shell Script", "shellscript"),
    ("TOML", "toml"),
    ("JavaScript", "javascript"),
    ("TypeScript", "typescript"),
    ("TSX", "typescriptreact"),
    ("Go", "go"),
];

impl zed::Extension for Banners {
    fn new() -> Self
    where
        Self: Sized,
    {
        Banners
    }

    fn language_server_command(
        &mut self,
        _: &LanguageServerId,
        worktree: &zed_extension_api::Worktree,
    ) -> Result<zed_extension_api::Command> {
        // TODO: after git repo need to use zed instead of checking ourselves
        let path = worktree
            .which("banners-ls")
            .ok_or("banners-ls not found on path")?;

        Ok(zed::Command {
            command: path,
            args: vec![],
            env: vec![],
        })
    }

    fn language_server_initialization_options(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed_extension_api::Worktree,
    ) -> Result<Option<zed_extension_api::serde_json::Value>> {
        Ok(Some(settings(language_server_id, worktree)))
    }

    fn language_server_workspace_configuration(
        &mut self,
        language_server_id: &LanguageServerId,
        worktree: &zed_extension_api::Worktree,
    ) -> Result<Option<serde_json::Value>> {
        Ok(Some(settings(language_server_id, worktree)))
    }
}

zed::register_extension!(Banners);

fn settings(id: &LanguageServerId, worktree: &zed::Worktree) -> serde_json::Value {
    let user = LspSettings::for_worktree(id.as_ref(), worktree)
        .ok()
        .and_then(|s| s.settings)
        .unwrap_or_default();

    let tab_sizes: serde_json::Map<String, serde_json::Value> = LANGUAGES
        .iter()
        .filter_map(|(name, lsp_id)| {
            let s = LanguageSettings::for_worktree(Some(name), worktree).ok()?;
            Some((lsp_id.to_string(), s.tab_size.get().into()))
        })
        .collect();
    json!({ "width": user.get("width"), "padding_chars": user.get("padding_chars"), "tab_sizes": tab_sizes })
}
