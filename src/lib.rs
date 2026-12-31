use std::fs;

use zed_extension_api::{
    self as zed, Architecture, GithubReleaseOptions, LanguageServerId, Os, Result,
    serde_json::{self, json},
    settings::{LanguageSettings, LspSettings},
};

struct Banners {
    cached_binary: Option<String>,
}

const REPO: &str = "ybbat/zed-banners";
const BINARY: &str = "banners-ls";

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
        Banners {
            cached_binary: None,
        }
    }

    fn language_server_command(
        &mut self,
        _: &LanguageServerId,
        worktree: &zed_extension_api::Worktree,
    ) -> Result<zed_extension_api::Command> {
        let path = self.binary_path(worktree)?;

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

impl Banners {
    fn binary_path(&mut self, worktree: &zed::Worktree) -> Result<String> {
        if let Some(path) = worktree.which(BINARY) {
            return Ok(path);
        }
        if let Some(path) = &self.cached_binary {
            return Ok(path.clone());
        }

        let release = zed::latest_github_release(
            REPO,
            GithubReleaseOptions {
                require_assets: true,
                pre_release: false,
            },
        )?;
        let (os, arch) = zed::current_platform();
        let target = match (os, arch) {
            (Os::Linux, Architecture::X8664) => "x86_64-unknown-linux-musl",
            (Os::Linux, Architecture::Aarch64) => "aarch64-unknown-linux-musl",
            (Os::Mac, Architecture::X8664) => "x86_64-apple-darwin",
            (Os::Mac, Architecture::Aarch64) => "aarch64-apple-darwin",
            (Os::Windows, Architecture::X8664) => "x86_64-pc-windows-msvc",
            (Os::Windows, Architecture::Aarch64) => "aarcg64-pc-windows-msvc",
            _ => return Err(format!("{BINARY}: no release for {os:?} {arch:?}")),
        };
        let asset_name = format!("{BINARY}-{target}.gz");
        let asset = release
            .assets
            .iter()
            .find(|a| a.name == asset_name)
            .ok_or(format!("no release asset {asset_name}"))?;

        let path = format!(
            "{BINARY}-{}{}",
            release.version,
            if os == Os::Windows { ".exe" } else { "" }
        );
        if fs::metadata(&path).is_err() {
            zed::download_file(
                &asset.download_url,
                &path,
                zed_extension_api::DownloadedFileType::Gzip,
            )?;
            zed::make_file_executable(&path)?;
        }

        self.cached_binary = Some(path.clone());
        Ok(path)
    }
}
