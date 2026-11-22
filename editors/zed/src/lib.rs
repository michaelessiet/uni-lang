//! The Zed extension for Uni: starts `uni lsp` as the language server.

use zed_extension_api::{self as zed, settings::LspSettings, LanguageServerId, Result};

const SERVER: &str = "uni";

struct UniExtension;

impl zed::Extension for UniExtension {
    fn new() -> Self {
        UniExtension
    }

    fn language_server_command(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<zed::Command> {
        // `lsp.uni.binary` in the settings overrides the lookup on PATH.
        let binary = LspSettings::for_worktree(SERVER, worktree).ok().and_then(|s| s.binary);
        let args = binary.as_ref().and_then(|b| b.arguments.clone()).unwrap_or_else(|| vec!["lsp".to_string()]);
        let env = binary.as_ref().and_then(|b| b.env.clone()).map(|e| e.into_iter().collect()).unwrap_or_default();

        let command = match binary.and_then(|b| b.path) {
            Some(path) => path,
            None => worktree.which("uni").ok_or_else(|| {
                "the `uni` compiler was not found on PATH. Install Uni, or set \
                 \"lsp\": { \"uni\": { \"binary\": { \"path\": \"/path/to/uni\" } } } in the Zed settings"
                    .to_string()
            })?,
        };

        Ok(zed::Command { command, args, env })
    }

    fn language_server_initialization_options(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<zed::serde_json::Value>> {
        Ok(LspSettings::for_worktree(SERVER, worktree).ok().and_then(|s| s.initialization_options))
    }

    fn language_server_workspace_configuration(
        &mut self,
        _language_server_id: &LanguageServerId,
        worktree: &zed::Worktree,
    ) -> Result<Option<zed::serde_json::Value>> {
        Ok(LspSettings::for_worktree(SERVER, worktree).ok().and_then(|s| s.settings))
    }
}

zed::register_extension!(UniExtension);
