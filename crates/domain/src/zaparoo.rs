//! Integração com o Zaparoo Core (https://zaparoo.org), que roda no Pi como
//! serviço e cuida do leitor NFC, do ZapScript e dos mappings.
//!
//! O caminho de um cartão:
//! 1. O Core lê o cartão e avisa pela API local (`tokens.added`). O PolyStnX Pi
//!    mostra o disco entrando.
//! 2. O Core resolve o ZapScript (`@PSX/Tekken 3`, um caminho,
//!    `**launch.random:PSX`...) e chama o launcher custom do PolyStnX Pi, que
//!    entrega `launch <sistema> <caminho>` ao app pelo socket local.
//! 3. O cartão sai do leitor: o Core avisa (`tokens.removed`) e o PolyStnX Pi
//!    cuida do resto (pergunta de fechar, ver `slot.rs`). O Core não controla
//!    um launcher `background`, então quem fecha o jogo é o PolyStnX Pi.

use std::path::{Path, PathBuf};

/// API local do Core: JSON-RPC 2.0 por WebSocket. Do localhost não precisa
/// de pareamento nem chave, e funciona com a rede desligada.
pub const API_URL: &str = "ws://127.0.0.1:7497/api/v0.1";

/// O ID do PlayStation no Zaparoo.
pub const SYSTEM: &str = "PSX";

/// Aceita o ID e os apelidos do Zaparoo, sem diferenciar maiúsculas.
fn is_psx(id: &str) -> bool {
    ["psx", "ps1", "playstation"].iter().any(|x| id.eq_ignore_ascii_case(x))
}

/// O que interessa ao PolyStnX Pi nas notificações da API do Core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZapEvent {
    /// Cartão encostou no leitor.
    TokenAdded { uid: String, text: String },
    /// Cartão saiu do leitor. A doc não mostra o payload desse evento, então
    /// o `uid` é opcional.
    TokenRemoved { uid: Option<String> },
    ReaderAdded,
    ReaderRemoved,
}

impl ZapEvent {
    /// Lê uma mensagem JSON-RPC do WebSocket. Respostas e notificações que
    /// o PolyStnX Pi não usa viram `None`.
    pub fn parse(json: &str) -> Option<ZapEvent> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        let params = v.get("params");
        let field = |k: &str| {
            params
                .and_then(|p| p.get(k))
                .and_then(|x| x.as_str())
                .map(str::to_string)
        };
        match v.get("method")?.as_str()? {
            "tokens.added" => Some(ZapEvent::TokenAdded {
                uid: field("uid").unwrap_or_default(),
                text: field("text").unwrap_or_default(),
            }),
            "tokens.removed" => Some(ZapEvent::TokenRemoved { uid: field("uid") }),
            "readers.added" => Some(ZapEvent::ReaderAdded),
            "readers.removed" => Some(ZapEvent::ReaderRemoved),
            _ => None,
        }
    }
}

/// O pedido que o launcher custom (`polystnx-ctl launch ...`) manda ao app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    pub path: PathBuf,
}

impl LaunchRequest {
    /// Uma linha por pedido, campos separados por TAB (caminhos podem ter
    /// espaço, não TAB).
    pub fn to_line(&self) -> String {
        format!("launch\t{}\t{}\n", SYSTEM, self.path.display())
    }

    pub fn parse_line(line: &str) -> Option<LaunchRequest> {
        let mut parts = line.trim_end_matches(['\n', '\r']).splitn(3, '\t');
        if parts.next()? != "launch" {
            return None;
        }
        if !is_psx(parts.next()?) {
            return None;
        }
        let path = parts.next().filter(|p| !p.is_empty())?;
        Some(LaunchRequest { path: PathBuf::from(path) })
    }
}

fn toml_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Gera o `.toml` do launcher custom do Core, apontando para a pasta de
/// jogos e chamando `polystnx-ctl`. `background` porque o `polystnx-ctl` só
/// entrega o pedido e sai; o jogo roda dentro do app.
pub fn launchers_toml(roms: &Path, ctl: &Path) -> String {
    let exts: Vec<String> = crate::library::EXTS.iter().map(|e| toml_str(&format!(".{e}"))).collect();
    // O `execute` roda sem shell: o Core separa programa e argumentos
    // respeitando aspas, então o caminho do jogo vai entre aspas.
    let execute = format!("{} launch [[system_id]] \"[[media_path]]\"", ctl.display());
    format!(
        "# Gerado pelo PolyStnX Pi.\n\n[[launchers.custom]]\nid = \"PolyStnXPi\"\nsystem = {}\nmedia_dirs = [{}]\nfile_exts = [{}]\nlifecycle = \"background\"\nexecute = {}\n",
        toml_str(SYSTEM),
        toml_str(&roms.display().to_string()),
        exts.join(", "),
        toml_str(&execute),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_token_events() {
        let added = r#"{"jsonrpc":"2.0","method":"tokens.added","params":{"type":"nfc","uid":"04E1234567890","text":"@PSX/Tekken 3"}}"#;
        assert_eq!(
            ZapEvent::parse(added),
            Some(ZapEvent::TokenAdded {
                uid: "04E1234567890".into(),
                text: "@PSX/Tekken 3".into()
            })
        );
        let removed = r#"{"jsonrpc":"2.0","method":"tokens.removed","params":{}}"#;
        assert_eq!(ZapEvent::parse(removed), Some(ZapEvent::TokenRemoved { uid: None }));
        let other = r#"{"jsonrpc":"2.0","method":"media.started","params":{"systemId":"PSX"}}"#;
        assert_eq!(ZapEvent::parse(other), None);
        assert_eq!(ZapEvent::parse("lixo"), None);
    }

    #[test]
    fn launch_line_roundtrip_with_spaces() {
        let req = LaunchRequest { path: PathBuf::from("/home/pi/roms/Tekken 3 (USA).poly") };
        assert_eq!(LaunchRequest::parse_line(&req.to_line()), Some(req.clone()));
        assert_eq!(LaunchRequest::parse_line("launch\tps1\t/home/pi/roms/Tekken 3 (USA).poly"), Some(req));
        assert_eq!(LaunchRequest::parse_line("launch\tPS2\t/x.iso"), None);
        assert_eq!(LaunchRequest::parse_line("launch\tPSX\t"), None);
    }

    #[test]
    fn the_launcher_points_at_the_games_folder() {
        let t = launchers_toml(Path::new("/home/pi/roms"), Path::new("/usr/bin/polystnx-ctl"));
        assert_eq!(t.matches("[[launchers.custom]]").count(), 1);
        assert!(t.contains("media_dirs = [\"/home/pi/roms\"]"));
        assert!(t.contains(r#"file_exts = [".poly", ".m3u", ".chd"]"#));
        assert!(t.contains(r#"execute = "/usr/bin/polystnx-ctl launch [[system_id]] \"[[media_path]]\"""#));
    }
}
