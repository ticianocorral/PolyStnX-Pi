//! O núcleo do PolyStnX Pi que não depende de tela nem de emulador: como a
//! pasta de jogos vira a lista, o que há dentro de um `.poly`, o memory
//! card, os estados e screenshots, a config (`polystnx.cfg`), os atalhos do
//! controle e o Zaparoo (cartões NFC como discos).

pub mod bios;
mod chd_disc;
pub mod config;
pub mod cover;
pub mod crt;
pub mod disc;
pub mod fsutil;
pub mod history;
pub mod infos;
pub mod input;
pub mod library;
pub mod manual;
pub mod media;
pub mod memcard;
pub mod osk;
pub mod playable;
pub mod poly;
pub mod slot;
pub mod slots;
pub mod update;
pub mod wifi;
pub mod zaparoo;

pub use config::{AspectMode, Config};
pub use cover::fit_without_upscale;
pub use disc::DiscId;
pub use history::History;
pub use infos::InfosData;
pub use input::Joypad;
pub use library::{scan, Game, Library};
pub use media::{art_path, Art};
pub use osk::{Osk, OskKey};
pub use poly::{is_poly, Poly};
pub use slot::{Slot, SlotAction};
pub use slots::Slots;
pub use wifi::Network;
pub use zaparoo::{LaunchRequest, ZapEvent};

/// O nome do jogo nos arquivos (memory card, estados, arte): o do arquivo
/// sem a extensão. Trocar `.chd` por `.poly` não perde nada.
pub fn stem(game: &std::path::Path) -> String {
    game.file_stem().and_then(|s| s.to_str()).unwrap_or("jogo").to_string()
}
