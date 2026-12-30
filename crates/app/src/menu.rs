//! As telas do sistema: ligando, a lista de jogos e o que se abre dela
//! (histórico, memory card, screenshots, manual), configurações, Wi-Fi, a
//! espera do cartão NFC e as boas-vindas do primeiro boot. Aqui fica o
//! estado e o que cada botão faz; o desenho está em `menu_draw`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use polystnx_domain::bios::BiosInfo;
use polystnx_domain::fsutil::write_atomic;
use polystnx_domain::history::{history_dir, history_path, Date};
use polystnx_domain::memcard::{self, card_path, CardInfo};
use polystnx_domain::wifi::psk_ok;
use polystnx_domain::{Config, Game, History, Joypad, Library, Network, Osk, Slots};

use crate::facts::Deck;
use crate::ui::{self, GameArt};
use crate::views::{Manual, Out, Shots};

/// Segundos segurando START+SELECT para abrir as configurações no modo
/// Zaparoo.
pub const ZAP_OPTIONS_HOLD_S: f32 = 3.0;
/// Quanto tempo um recado ("Cartão não reconhecido") fica na tela.
const NOTE_S: f32 = 4.0;
/// O boot: tempo de ler a curiosidade enquanto a pasta de jogos é lida.
pub const BOOT_S: f32 = 4.5;
/// Carimbar o selo "Zerado".
pub const STAMP_S: f32 = 0.22;
/// Segurar cima/baixo na lista: espera e repetição.
const REPEAT_DELAY_S: f32 = 0.35;
const REPEAT_EVERY_S: f32 = 0.06;
pub const LIST_ROWS: usize = 20;

#[derive(Debug, Clone, PartialEq)]
pub enum Screen {
    /// O começo do primeiro boot (só a imagem; o app ainda nem roda).
    FirstBoot,
    Boot,
    /// Wi-Fi, BIOS, jogos e senha. Aparece enquanto falta BIOS ou jogo.
    Welcome { row: usize },
    List,
    History,
    Card(Box<CardView>),
    Shots(Shots),
    Manual(Manual),
    Options,
    Wifi,
    Keyboard(Kb),
    Reindex,
    /// "Encoste o cartão". A tela inicial no modo Zaparoo.
    Nfc,
    /// O CD voltando para a caixa.
    Eject { game: Box<Game>, played: u64 },
}

/// Para que é o teclado.
#[derive(Debug, Clone, PartialEq)]
pub enum Kb {
    /// Senha da rede com este nome.
    WifiPsk(String),
    /// Nova senha do usuário polystnx (SSH).
    SshPassword,
}

/// O memory card do jogo escolhido na lista.
#[derive(Debug, Clone, PartialEq)]
pub struct CardView {
    path: PathBuf,
    pub title: String,
    pub info: CardInfo,
    /// O bloco selecionado (0 a 14).
    pub cell: usize,
    /// A pergunta aberta: apagar tudo?, e o botão escolhido.
    pub ask: Option<(bool, usize)>,
    pub note: &'static str,
}

impl CardView {
    fn open(path: PathBuf, title: &str) -> CardView {
        let info = memcard::inspect(&path).unwrap_or_default();
        CardView { path, title: title.into(), info, cell: 0, ask: None, note: "" }
    }

    /// O save que ocupa o bloco `cell`.
    pub fn save_at(&self, cell: usize) -> Option<usize> {
        self.info.saves.iter().position(|s| s.blocks.contains(&(cell as u8 + 1)))
    }

    fn erase(&mut self, all: bool) {
        let blocks: Vec<u8> = match self.save_at(self.cell) {
            _ if all => (1..=15).collect(),
            Some(i) => self.info.saves[i].blocks.clone(),
            None => return,
        };
        let done = std::fs::read(&self.path).and_then(|mut card| {
            memcard::erase(&mut card, &blocks);
            write_atomic(&self.path, card)
        });
        self.note = match done {
            Ok(()) if all => "Memory card vazio.",
            Ok(()) => "Save apagado.",
            Err(e) => {
                log::warn!("{}: {e}", self.path.display());
                "Não deu para apagar."
            }
        };
        self.info = memcard::inspect(&self.path).unwrap_or_default();
    }

    /// `true`: voltar.
    fn update(&mut self, pressed: Joypad) -> bool {
        let on = |b| pressed.held(b);
        let (l, r, u, d) = (on(Joypad::LEFT), on(Joypad::RIGHT), on(Joypad::UP), on(Joypad::DOWN));
        if let Some((all, sel)) = &mut self.ask {
            if l || r || u || d {
                *sel ^= 1;
            } else if on(Joypad::CIRCLE) || (on(Joypad::CROSS) && *sel == 0) {
                self.ask = None;
            } else if on(Joypad::CROSS) {
                let all = *all;
                self.ask = None;
                self.erase(all);
            }
            return false;
        }
        if l || r || u || d {
            let (x, y) = (self.cell % 5, self.cell / 5);
            let x = (x + 5 + r as usize - l as usize) % 5;
            let y = (y + 3 + d as usize - u as usize) % 3;
            self.cell = y * 5 + x;
            self.note = "";
        } else if on(Joypad::SQUARE) && self.save_at(self.cell).is_some() {
            self.ask = Some((false, 0));
        } else if on(Joypad::TRIANGLE) && self.info.used > 0 {
            self.ask = Some((true, 0));
        }
        on(Joypad::CIRCLE)
    }
}

/// A atualização pela rede, como a linha "Atualização" mostra.
#[derive(Debug, Clone, Default)]
pub enum UpdState {
    /// Sem `update_url` no polystnx.cfg (ou rede desligada).
    #[default]
    Off,
    Checking,
    UpToDate,
    Available(polystnx_domain::update::Manifest),
    Installing(String),
    /// Instalada: o sistema reinicia.
    Installed(String),
    Failed(String),
}

/// O que a tela de Wi-Fi sabe, atualizado pelo sistema quando o
/// `polystnx-net` responde.
#[derive(Debug, Clone, Default)]
pub struct WifiView {
    pub networks: Vec<Network>,
    pub scanning: bool,
    /// Rede em que está conectando agora.
    pub connecting: Option<String>,
    /// Resultado da última tentativa.
    pub status: Option<String>,
}

impl WifiView {
    pub fn current(&self) -> Option<&Network> {
        self.networks.iter().find(|n| n.active)
    }
}

/// As linhas das configurações, na ordem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opt {
    Network,
    Wifi,
    Aspect,
    Curve,
    Composite,
    Scanlines,
    DriveSound,
    BiosIntro,
    Bios,
    Stats,
    Zaparoo,
    Rescan,
    /// Só com um endereço de atualização no `polystnx.cfg`.
    Update,
    PowerOff,
}

impl Opt {
    const ALL: [Opt; 14] = [
        Opt::Network,
        Opt::Wifi,
        Opt::Aspect,
        Opt::Curve,
        Opt::Composite,
        Opt::Scanlines,
        Opt::DriveSound,
        Opt::BiosIntro,
        Opt::Bios,
        Opt::Stats,
        Opt::Zaparoo,
        Opt::Rescan,
        Opt::Update,
        Opt::PowerOff,
    ];
}

/// O que a tela pede ao sistema.
#[derive(Debug)]
pub enum Action {
    Launch(Game),
    /// A config mudou: gravar `polystnx.cfg` e aplicar.
    Config,
    /// Rede mudou: ligar/desligar Wi-Fi, pasta de jogos e SSH.
    Network,
    /// Ler a pasta de jogos de novo.
    Rescan,
    /// Desligar o console (o Pi).
    PowerOff,
    /// Procurar redes Wi-Fi (`fresh`: de novo, não a última lista).
    WifiScan { fresh: bool },
    /// Conectar numa rede (sem senha se for aberta).
    WifiConnect { ssid: String, psk: Option<String> },
    /// Trocar a senha do usuário polystnx.
    SshPassword(String),
    /// Procurar atualização / instalar a encontrada.
    UpdateCheck,
    UpdateInstall(polystnx_domain::update::Manifest),
}

/// O andamento de "Reindexar jogos".
#[derive(Debug, Clone, Default)]
pub struct Reindex {
    /// A pasta foi lida: total de jogos, quantos entraram e quantos saíram.
    pub found: Option<(usize, usize, usize)>,
    /// Quando as miniaturas começaram a sair (para a estimativa de tempo).
    pub making_since: std::cell::Cell<Option<f32>>,
}

/// Onde ficam as coisas do jogador que as telas mostram.
#[derive(Debug, Clone, Default)]
pub struct Dirs {
    pub media: PathBuf,
    pub saves: PathBuf,
    pub shots: PathBuf,
}

pub struct Menu {
    pub lib: Library,
    /// As BIOS da pasta `bios/`.
    pub bios: Vec<BiosInfo>,
    /// A pasta de jogos já foi lida.
    pub loaded: bool,
    pub dirs: Dirs,
    pub cfg: Config,
    pub screen: Screen,
    /// As telas de onde se veio: ○ volta uma.
    back: Vec<Screen>,
    /// Instante (s) em que a tela atual começou.
    pub since: f32,
    pub fact: Deck,
    /// O jogador está passando as curiosidades: o boot espera por ele.
    pub fact_hold: bool,

    pub sel: usize,
    pub top: usize,
    held_since: Option<f32>,
    last_repeat: f32,
    /// O jogo que está mostrando a contracapa. Vale só para ele.
    pub back_shown: Option<PathBuf>,
    /// A arte de cada jogo, procurada uma vez (a lista não varre o disco a
    /// cada quadro), e as histórias já lidas.
    arts: RefCell<HashMap<PathBuf, Rc<GameArt>>>,
    histories: RefCell<HashMap<PathBuf, Rc<History>>>,
    /// A última capa e o último CD que ficaram prontos: continuam na tela
    /// enquanto os da seleção nova abrem na thread.
    pub shown: RefCell<[Option<PathBuf>; 2]>,
    /// O selo tirado por último: carimbar de novo devolve a data.
    unstamped: Option<(PathBuf, Option<Date>)>,
    /// Quando o selo foi carimbado (animação).
    pub stamped_at: Option<f32>,

    pub opt: usize,
    /// "Desligar" pede um segundo ✕ para confirmar.
    pub confirm_off: bool,
    pub wifi: WifiView,
    pub wifi_sel: usize,
    pub osk: Osk,
    pub osk_err: Option<&'static str>,
    pub reindex: Reindex,
    pub update_state: UpdState,
    /// A senha do SSH não é mais a de fábrica.
    pub ssh_changed: bool,

    /// Um recado e desde quando ("Cartão não reconhecido").
    note: Option<(String, f32)>,
    /// Cartão encostado, esperando o launcher do Zaparoo (desde quando).
    pub card_reading: Option<f32>,
    /// START+SELECT seguros desde quando (modo Zaparoo).
    pub hold_since: Option<f32>,
    pub zaparoo_online: bool,

    /// O sistema mantém em dia: endereço na rede, hora (vazia sem relógio
    /// de confiança), dia e o que há em cada porta.
    pub address: Option<String>,
    pub clock: String,
    pub today: Option<Date>,
    pub pads: [Option<bool>; crate::pad::MAX_PADS],
    /// A escala do painel do jogo nesta saída.
    pub panel_scale: f32,
}

fn arrow(pressed: Joypad) -> isize {
    pressed.held(Joypad::DOWN) as isize - pressed.held(Joypad::UP) as isize
}

fn turn(i: usize, d: isize, n: usize) -> usize {
    (i as isize + d).rem_euclid(n.max(1) as isize) as usize
}

impl Menu {
    pub fn new(cfg: Config, dirs: Dirs, fact: Deck) -> Menu {
        Menu {
            lib: Library::default(),
            bios: Vec::new(),
            loaded: false,
            dirs,
            cfg,
            screen: Screen::Boot,
            back: Vec::new(),
            since: 0.0,
            fact,
            fact_hold: false,
            sel: 0,
            top: 0,
            held_since: None,
            last_repeat: 0.0,
            back_shown: None,
            arts: Default::default(),
            histories: Default::default(),
            shown: Default::default(),
            unstamped: None,
            stamped_at: None,
            opt: 0,
            confirm_off: false,
            wifi: WifiView::default(),
            wifi_sel: 0,
            osk: Osk::default(),
            osk_err: None,
            reindex: Reindex::default(),
            update_state: UpdState::Off,
            ssh_changed: false,
            note: None,
            card_reading: None,
            hold_since: None,
            zaparoo_online: false,
            address: None,
            clock: String::new(),
            today: None,
            pads: Default::default(),
            panel_scale: 1.0,
        }
    }

    // --- a biblioteca -----------------------------------------------------

    pub fn game(&self) -> Option<&Game> {
        self.lib.games.get(self.sel)
    }

    pub fn art(&self, game: &Path) -> Rc<GameArt> {
        let mut arts = self.arts.borrow_mut();
        arts.entry(game.to_path_buf()).or_insert_with(|| Rc::new(GameArt::of(&self.dirs.media, game))).clone()
    }

    fn history_file(&self, game: &Path) -> PathBuf {
        history_path(&history_dir(&self.dirs.saves), game)
    }

    pub fn history(&self, game: &Path) -> Rc<History> {
        let mut all = self.histories.borrow_mut();
        all.entry(game.to_path_buf())
            .or_insert_with(|| Rc::new(History::load(&self.history_file(game)).unwrap_or_default()))
            .clone()
    }

    /// Quantos dos 15 blocos do memory card deste jogo estão usados.
    pub fn blocks_used(&self, game: &Path) -> usize {
        memcard::inspect(&card_path(&self.dirs.saves, game)).map_or(0, |c| c.used as usize)
    }

    /// Troca a biblioteca sem perder o jogo selecionado, e prepara em
    /// segundo plano as imagens que faltam.
    pub fn set_library(&mut self, lib: Library, bios: Vec<BiosInfo>) {
        let current = self.game().map(|g| g.path.clone());
        self.lib = lib;
        self.bios = bios;
        self.loaded = true;
        self.arts.borrow_mut().clear();
        self.histories.borrow_mut().clear();
        let same = self.lib.games.iter().position(|g| Some(&g.path) == current.as_ref());
        self.sel = same.unwrap_or(self.sel.min(self.lib.games.len().saturating_sub(1)));
        self.scroll();
    }

    pub fn warm_art(&self, workers: usize) {
        let games: Vec<PathBuf> = self.lib.games.iter().map(|g| g.path.clone()).collect();
        let (media, scale) = (self.dirs.media.clone(), self.panel_scale);
        crate::thumbs::warm(move || ui::art_jobs(&media, &games, scale), workers);
    }

    pub fn start_reindex(&mut self, now: f32) {
        self.reindex = Reindex::default();
        self.go(Screen::Reindex, now);
    }

    /// A pasta lida de novo chegou (`Action::Rescan`): conta o que mudou.
    pub fn reindexed(&mut self, before: &[PathBuf]) {
        use std::collections::HashSet;
        let old: HashSet<&PathBuf> = before.iter().collect();
        let new: HashSet<&PathBuf> = self.lib.games.iter().map(|g| &g.path).collect();
        self.reindex.found = Some((new.len(), new.difference(&old).count(), old.difference(&new).count()));
    }

    pub fn reindex_done(&self) -> bool {
        self.reindex.found.is_some() && crate::thumbs::progress() == crate::thumbs::Progress::Idle
    }

    // --- o caminho entre as telas -----------------------------------------

    /// Falta algo sem o que nenhum jogo liga?
    pub fn missing_basics(&self) -> bool {
        self.loaded && (self.lib.games.is_empty() || !self.has_bios())
    }

    pub fn has_bios(&self) -> bool {
        self.bios.iter().any(|b| b.kb >= 128)
    }

    /// A tela de descanso: "Encoste o cartão" no modo Zaparoo; as
    /// boas-vindas se falta BIOS ou jogo; senão a lista.
    pub fn home(&self) -> Screen {
        if self.missing_basics() {
            let row = self.steps_done().iter().position(|d| !d).unwrap_or(0);
            Screen::Welcome { row }
        } else if self.cfg.zaparoo_mode {
            Screen::Nfc
        } else {
            Screen::List
        }
    }

    /// Wi-Fi (ou cabo), BIOS, jogos e senha.
    pub fn steps_done(&self) -> [bool; 4] {
        [self.address.is_some() && self.cfg.network, self.has_bios(), !self.lib.games.is_empty(), self.ssh_changed]
    }

    /// Troca de tela, sem volta.
    pub fn go(&mut self, s: Screen, now: f32) {
        self.back.clear();
        self.show(s, now);
    }

    pub fn go_home(&mut self, now: f32) {
        let home = self.home();
        self.go(home, now);
    }

    fn show(&mut self, s: Screen, now: f32) {
        self.screen = s;
        self.since = now;
    }

    /// Abre uma tela por cima desta.
    pub fn open(&mut self, s: Screen, now: f32) {
        self.back.push(self.screen.clone());
        self.show(s, now);
    }

    fn close(&mut self, now: f32) {
        // O que mudou enquanto a tela estava aberta (um jogo novo na pasta,
        // o modo Zaparoo) vale na volta.
        let s = self.back.pop().filter(|s| !matches!(s, Screen::List | Screen::Nfc | Screen::Welcome { .. }));
        let s = s.unwrap_or_else(|| self.home());
        self.show(s, now);
    }

    pub fn say(&mut self, text: impl Into<String>, now: f32) {
        self.note = Some((text.into(), now));
    }

    pub fn note(&self, now: f32) -> Option<&str> {
        self.note.as_ref().filter(|(_, at)| now - at < NOTE_S).map(|(t, _)| t.as_str())
    }

    /// O CD volta para a caixa, e então a tela de descanso.
    pub fn eject(&mut self, game: Game, played: u64, now: f32) {
        self.histories.borrow_mut().remove(&game.path);
        self.go(Screen::Eject { game: Box::new(game), played }, now);
    }

    // --- o cartão NFC -----------------------------------------------------

    /// Cartão encostou: "Lendo o cartão…" até o launcher chegar.
    pub fn card_reading(&mut self, now: f32) {
        self.go(Screen::Nfc, now);
        self.card_reading = Some(now);
        self.note = None;
    }

    /// O launcher chegou: o jogo a ligar.
    pub fn card_boot(&mut self, path: PathBuf) -> Game {
        self.card_reading = None;
        self.note = None;
        match self.lib.games.iter().position(|g| g.path == path) {
            Some(i) => {
                self.sel = i;
                self.scroll();
                self.lib.games[i].clone()
            }
            None => Game::bare(path),
        }
    }

    /// Nenhum launcher em 3 s.
    pub fn card_unknown(&mut self, now: f32) {
        self.go(Screen::Nfc, now);
        self.card_reading = None;
        self.say("Cartão não reconhecido.", now);
    }

    // --- rede -------------------------------------------------------------

    fn scan(&mut self, fresh: bool) -> Option<Action> {
        if !self.cfg.network || self.wifi.scanning {
            return None;
        }
        self.wifi.scanning = true;
        Some(Action::WifiScan { fresh })
    }

    /// O `polystnx-net scan` respondeu.
    pub fn wifi_scanned(&mut self, nets: Vec<Network>) {
        self.wifi.networks = nets;
        self.wifi.scanning = false;
        self.wifi_sel = self.wifi_sel.min(self.wifi.networks.len().saturating_sub(1));
    }

    /// O `polystnx-net connect` respondeu.
    pub fn wifi_connected(&mut self, r: Result<String, String>) {
        let ssid = self.wifi.connecting.take().unwrap_or_default();
        self.wifi.status = Some(match r {
            Ok(s) => format!("Conectado em {s}."),
            Err(e) => {
                log::warn!("wi-fi {ssid}: {e}");
                format!("Não conectou em {ssid}. Senha errada ou rede longe?")
            }
        });
    }

    fn open_wifi(&mut self, now: f32) -> Option<Action> {
        self.wifi_sel = 0;
        self.wifi.status = None;
        self.open(Screen::Wifi, now);
        self.scan(true)
    }

    fn open_keyboard(&mut self, kb: Kb, now: f32) {
        self.osk = Osk::default();
        self.osk_err = None;
        self.open(Screen::Keyboard(kb), now);
    }

    /// START (ou "ok") no teclado: confere e manda.
    fn submit(&mut self, kb: Kb, now: f32) -> Option<Action> {
        let text = self.osk.text.clone();
        let bad = match kb {
            Kb::WifiPsk(_) => (!psk_ok(&text)).then_some("A senha do Wi-Fi tem de 8 a 63 caracteres."),
            Kb::SshPassword => (text.chars().count() < 6).then_some("A senha precisa de pelo menos 6 caracteres."),
        };
        if bad.is_some() {
            self.osk_err = bad;
            return None;
        }
        self.osk = Osk::default();
        self.close(now);
        Some(match kb {
            Kb::WifiPsk(ssid) => {
                self.wifi.connecting = Some(ssid.clone());
                self.wifi.status = None;
                Action::WifiConnect { ssid, psk: Some(text) }
            }
            Kb::SshPassword => {
                self.say("Trocando a senha do SSH…", now);
                Action::SshPassword(text)
            }
        })
    }

    // --- configurações ----------------------------------------------------

    pub fn options(&self) -> Vec<Opt> {
        Opt::ALL.into_iter().filter(|o| *o != Opt::Update || self.cfg.update_url.is_some()).collect()
    }

    fn open_options(&mut self, now: f32) -> Option<Action> {
        self.opt = 0;
        self.confirm_off = false;
        self.open(Screen::Options, now);
        // A linha do Wi-Fi mostra a rede atual.
        self.scan(false)
    }

    /// A BIOS em uso: a escolhida ou a primeira.
    pub fn bios_in_use(&self) -> Option<&BiosInfo> {
        let chosen = self.bios.iter().find(|b| Some(&b.file) == self.cfg.bios.as_ref());
        chosen.or(self.bios.first())
    }

    fn update_options(&mut self, pressed: Joypad, now: f32) -> Option<Action> {
        let rows = self.options();
        let step = arrow(pressed);
        if step != 0 {
            self.opt = turn(self.opt, step, rows.len());
            self.confirm_off = false;
        }
        if pressed.held(Joypad::CIRCLE) || pressed.held(Joypad::SELECT) {
            self.close(now);
            return None;
        }
        let row = rows[self.opt.min(rows.len() - 1)];
        if pressed.held(Joypad::TRIANGLE) && row == Opt::Network {
            self.open_keyboard(Kb::SshPassword, now);
            return None;
        }
        let press = pressed.held(Joypad::CROSS);
        if !(press || pressed.held(Joypad::LEFT) || pressed.held(Joypad::RIGHT)) {
            return None;
        }
        let c = &mut self.cfg;
        match row {
            Opt::Network => {
                c.network = !c.network;
                return Some(Action::Network);
            }
            Opt::Aspect => c.aspect = c.aspect.toggled(),
            Opt::Curve => c.curve = !c.curve,
            Opt::Composite => c.composite = !c.composite,
            Opt::Scanlines => c.scanlines = !c.scanlines,
            Opt::DriveSound => c.drive_sound = !c.drive_sound,
            Opt::BiosIntro => c.bios_intro = !c.bios_intro,
            Opt::Stats => c.show_stats = !c.show_stats,
            Opt::Zaparoo => c.zaparoo_mode = !c.zaparoo_mode,
            Opt::Bios => {
                let now = self.bios_in_use().and_then(|b| self.bios.iter().position(|x| x.file == b.file))?;
                let step = if pressed.held(Joypad::LEFT) { -1 } else { 1 };
                self.cfg.bios = Some(self.bios[turn(now, step, self.bios.len())].file.clone());
            }
            _ if !press => return None,
            Opt::Wifi => return self.open_wifi(now),
            Opt::Rescan => {
                self.start_reindex(now);
                return Some(Action::Rescan);
            }
            Opt::Update => {
                return match self.update_state.clone() {
                    UpdState::Available(m) => {
                        self.update_state = UpdState::Installing(m.version.to_string());
                        Some(Action::UpdateInstall(m))
                    }
                    UpdState::Checking | UpdState::Installing(_) | UpdState::Installed(_) => None,
                    _ if self.cfg.network => {
                        self.update_state = UpdState::Checking;
                        Some(Action::UpdateCheck)
                    }
                    _ => None,
                }
            }
            Opt::PowerOff => {
                if self.confirm_off {
                    return Some(Action::PowerOff);
                }
                self.confirm_off = true;
                return None;
            }
        }
        Some(Action::Config)
    }

    // --- a lista ----------------------------------------------------------

    fn scroll(&mut self) {
        self.top = self.top.min(self.sel);
        if self.sel >= self.top + LIST_ROWS {
            self.top = self.sel + 1 - LIST_ROWS;
        }
    }

    /// Anda na lista: direcional (com repetição ao segurar), páginas e, com
    /// L1 e R1, a letra anterior ou a próxima.
    fn walk(&mut self, pressed: Joypad, held: Joypad, now: f32) {
        let games = &self.lib.games;
        let last = games.len().saturating_sub(1);
        let mut sel = self.sel;
        let mut step = |d: isize| sel = (sel as isize + d).clamp(0, last as isize) as usize;
        let dir = arrow(held);
        if arrow(pressed) != 0 {
            step(arrow(pressed));
            self.held_since = Some(now);
            self.last_repeat = now;
        } else if dir == 0 {
            self.held_since = None;
        } else if self.held_since.is_some_and(|h| now - h > REPEAT_DELAY_S) && now - self.last_repeat > REPEAT_EVERY_S {
            step(dir);
            self.last_repeat = now;
        }
        if pressed.held(Joypad::LEFT) {
            step(-(LIST_ROWS as isize));
        }
        if pressed.held(Joypad::RIGHT) {
            step(LIST_ROWS as isize);
        }
        let letter = |i: usize| games[i].title.chars().next().map(|c| c.to_ascii_lowercase());
        if pressed.held(Joypad::R) {
            sel = (sel..games.len()).find(|&i| letter(i) != letter(sel)).unwrap_or(sel);
        } else if pressed.held(Joypad::L) && sel > 0 {
            sel -= 1;
            while sel > 0 && letter(sel - 1) == letter(sel) {
                sel -= 1;
            }
        }
        if sel != self.sel {
            self.sel = sel;
            self.back_shown = None;
            self.scroll();
        }
    }

    fn update_list(&mut self, pressed: Joypad, held: Joypad, now: f32) -> Option<Action> {
        if pressed.held(Joypad::SELECT) {
            return self.open_options(now);
        }
        self.walk(pressed, held, now);
        let g = self.game()?.clone();
        if pressed.held(Joypad::CROSS) {
            return Some(Action::Launch(g));
        } else if pressed.held(Joypad::TRIANGLE) {
            self.stamped_at = None;
            self.open(Screen::History, now);
        } else if pressed.held(Joypad::SQUARE) {
            let show = self.back_shown.is_none() && self.art(&g.path).back.is_some();
            self.back_shown = show.then_some(g.path);
        } else if pressed.held(Joypad::CIRCLE) {
            let manual = self.art(&g.path).manual.as_deref().map(Manual::open);
            match manual {
                Some(Some(m)) => self.open(Screen::Manual(m), now),
                Some(None) => self.say("O manual não abre.", now),
                None => {}
            }
        } else if pressed.held(Joypad::L2) {
            let card = CardView::open(card_path(&self.dirs.saves, &g.path), &g.title);
            self.open(Screen::Card(Box::new(card)), now);
        } else if pressed.held(Joypad::R2) {
            let shots = Shots::new(Slots::shots(&self.dirs.shots, &g.path), &g.title, false);
            self.open(Screen::Shots(shots), now);
        }
        None
    }

    /// Marca ou desmarca o jogo como zerado e grava.
    fn toggle_beaten(&mut self, game: &Path, now: f32) {
        let path = self.history_file(game);
        let mut h = match History::load(&path) {
            Ok(h) => h,
            Err(e) => {
                log::warn!("{}: {e}", path.display());
                return;
            }
        };
        if h.beaten {
            self.unstamped = Some((game.to_path_buf(), h.beaten_on));
            (h.beaten, h.beaten_on) = (false, None);
            self.stamped_at = None;
        } else {
            h.beaten = true;
            h.beaten_on = match self.unstamped.take() {
                Some((g, date)) if g == game => date,
                _ => self.today,
            };
            self.stamped_at = Some(now);
        }
        if let Err(e) = h.save(&path) {
            log::warn!("{}: {e}", path.display());
        }
        self.histories.borrow_mut().insert(game.to_path_buf(), Rc::new(h));
    }

    // --- os botões --------------------------------------------------------

    pub fn update(&mut self, pressed: Joypad, held: Joypad, now: f32, dt: f32) -> Option<Action> {
        let t = now - self.since;
        let back = pressed.held(Joypad::CIRCLE);
        // As telas com estado próprio.
        match &mut self.screen {
            Screen::Card(c) => {
                if c.update(pressed) {
                    self.close(now);
                }
                return None;
            }
            Screen::Shots(s) => {
                if s.update(pressed) == Some(Out::Back) {
                    self.close(now);
                }
                return None;
            }
            Screen::Manual(m) => {
                if m.update(pressed, held, dt) {
                    self.close(now);
                }
                return None;
            }
            _ => {}
        }
        match self.screen.clone() {
            Screen::Boot => {
                let d = pressed.held(Joypad::RIGHT) as isize - pressed.held(Joypad::LEFT) as isize;
                if d != 0 {
                    self.fact.turn(d);
                    self.fact_hold = true;
                }
                let skip = t > 1.0 && (pressed.held(Joypad::CROSS) || pressed.held(Joypad::START));
                if self.loaded && (skip || (t >= BOOT_S && !self.fact_hold)) {
                    self.go_home(now);
                    // O ícone do Wi-Fi no cabeçalho.
                    return self.scan(false);
                }
            }
            Screen::Welcome { row } => {
                let row = turn(row, arrow(pressed), 4);
                self.screen = Screen::Welcome { row };
                if pressed.held(Joypad::SELECT) {
                    return self.open_options(now);
                }
                if pressed.held(Joypad::START) && !self.missing_basics() {
                    self.go_home(now);
                    return None;
                }
                if pressed.held(Joypad::CROSS) && (!self.steps_done()[row] || row == 3) {
                    match row {
                        0 => return self.open_wifi(now),
                        3 => self.open_keyboard(Kb::SshPassword, now),
                        _ => {
                            self.say("Procurando…", now);
                            return Some(Action::Rescan);
                        }
                    }
                }
            }
            Screen::List => return self.update_list(pressed, held, now),
            Screen::History => {
                let g = self.game()?.clone();
                if pressed.held(Joypad::CROSS) {
                    self.close(now);
                    return Some(Action::Launch(g));
                } else if back || pressed.held(Joypad::TRIANGLE) {
                    self.close(now);
                } else if pressed.held(Joypad::SQUARE) {
                    self.toggle_beaten(&g.path, now);
                }
            }
            Screen::Options => return self.update_options(pressed, now),
            Screen::Wifi => {
                if back || pressed.held(Joypad::SELECT) {
                    self.close(now);
                    return None;
                }
                self.wifi_sel = turn(self.wifi_sel, arrow(pressed), self.wifi.networks.len());
                if pressed.held(Joypad::TRIANGLE) {
                    return self.scan(true);
                }
                if pressed.held(Joypad::CROSS) && self.wifi.connecting.is_none() {
                    let net = self.wifi.networks.get(self.wifi_sel).filter(|n| !n.active)?.clone();
                    if net.secure {
                        self.open_keyboard(Kb::WifiPsk(net.ssid), now);
                    } else {
                        self.wifi.connecting = Some(net.ssid.clone());
                        self.wifi.status = None;
                        return Some(Action::WifiConnect { ssid: net.ssid, psk: None });
                    }
                }
            }
            Screen::Keyboard(kb) => {
                if pressed.0 != 0 {
                    self.osk_err = None;
                }
                let dx = pressed.held(Joypad::RIGHT) as i32 - pressed.held(Joypad::LEFT) as i32;
                self.osk.step(dx, arrow(pressed) as i32);
                if pressed.held(Joypad::TRIANGLE) {
                    self.osk.next_layer();
                }
                if pressed.held(Joypad::SQUARE) {
                    self.osk.type_char(' ');
                }
                if back {
                    if self.osk.text.is_empty() {
                        self.close(now);
                        return None;
                    }
                    self.osk.delete();
                }
                if (pressed.held(Joypad::CROSS) && self.osk.press()) || pressed.held(Joypad::START) {
                    return self.submit(kb, now);
                }
            }
            Screen::Reindex => {
                if back || (self.reindex_done() && pressed.held(Joypad::CROSS)) {
                    self.go_home(now);
                }
            }
            Screen::Nfc if !self.cfg.zaparoo_mode => {
                let idle = self.card_reading.is_none() && self.note(now).is_none();
                if back || idle {
                    self.card_reading = None;
                    self.go_home(now);
                } else if pressed.held(Joypad::SELECT) {
                    return self.open_options(now);
                }
            }
            // Modo Zaparoo: só segurando START+SELECT por 3 s.
            Screen::Nfc => {
                if !held.held(Joypad::START | Joypad::SELECT) {
                    self.hold_since = None;
                } else if now - *self.hold_since.get_or_insert(now) >= ZAP_OPTIONS_HOLD_S {
                    self.hold_since = None;
                    return self.open_options(now);
                }
            }
            Screen::Eject { .. } => {
                if t >= ui::DISC_OUT_S || pressed.held(Joypad::CROSS) || back {
                    self.go_home(now);
                }
            }
            Screen::FirstBoot | Screen::Card(_) | Screen::Shots(_) | Screen::Manual(_) => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Joypad = Joypad(0);

    fn bios() -> Vec<BiosInfo> {
        let b = |file: &str| BiosInfo { file: file.into(), version: "2.2".into(), date: String::new(), region: "EUA".into(), kb: 512 };
        vec![b("SCPH1001.BIN"), b("SCPH5500.BIN")]
    }

    fn menu(titles: &[&str]) -> Menu {
        let games = titles.iter().map(|t| Game::bare(format!("/r/{t}.chd").into())).collect();
        let mut m = Menu::new(Config::default(), Dirs::default(), Deck::draw(None));
        m.set_library(Library { games }, bios());
        m.go_home(0.0);
        m
    }

    fn tap(m: &mut Menu, bit: u16, now: f32) -> Option<Action> {
        let a = m.update(Joypad(bit), Joypad(bit), now, 0.016);
        m.update(NONE, NONE, now, 0.016);
        a
    }

    #[test]
    fn boot_waits_for_the_games_and_for_who_is_reading() {
        let mut m = Menu::new(Config::default(), Dirs::default(), Deck::draw(None));
        m.update(NONE, NONE, BOOT_S + 1.0, 0.0);
        assert_eq!(m.screen, Screen::Boot, "a pasta ainda não foi lida");
        m.set_library(Library { games: vec![Game::bare("/r/A.chd".into())] }, bios());
        tap(&mut m, Joypad::RIGHT, BOOT_S + 1.0);
        assert_eq!(m.screen, Screen::Boot, "passando curiosidades");
        tap(&mut m, Joypad::CROSS, BOOT_S + 2.0);
        assert_eq!(m.screen, Screen::List);
    }

    #[test]
    fn without_bios_or_games_it_welcomes() {
        let mut m = menu(&[]);
        assert_eq!(m.screen, Screen::Welcome { row: 0 });
        assert!(tap(&mut m, Joypad::START, 1.0).is_none());
        assert!(matches!(m.screen, Screen::Welcome { .. }));
        m.set_library(Library { games: vec![Game::bare("/r/A.chd".into())] }, bios());
        tap(&mut m, Joypad::START, 1.0);
        assert_eq!(m.screen, Screen::List);
        // A BIOS sumiu: volta para cá.
        m.set_library(m.lib.clone(), Vec::new());
        assert!(matches!(m.home(), Screen::Welcome { .. }));
    }

    #[test]
    fn list_repeats_pages_and_jumps_by_letter() {
        let titles: Vec<String> = (0..30).map(|i| format!("{} {i:02}", if i < 10 { "Alfa" } else if i < 20 { "Beta" } else { "Gama" })).collect();
        let mut m = menu(&titles.iter().map(String::as_str).collect::<Vec<_>>());
        tap(&mut m, Joypad::R, 1.0);
        assert_eq!(m.sel, 10);
        tap(&mut m, Joypad::R, 1.0);
        tap(&mut m, Joypad::L, 1.0);
        assert_eq!(m.sel, 10);
        tap(&mut m, Joypad::RIGHT, 1.0);
        assert_eq!((m.sel, m.top), (29, 10));
        tap(&mut m, Joypad::LEFT, 1.0);
        assert_eq!((m.sel, m.top), (9, 9));
        m.update(Joypad(Joypad::DOWN), Joypad(Joypad::DOWN), 2.0, 0.0);
        m.update(NONE, Joypad(Joypad::DOWN), 2.2, 0.0);
        assert_eq!(m.sel, 10);
        m.update(NONE, Joypad(Joypad::DOWN), 2.4, 0.0);
        m.update(NONE, Joypad(Joypad::DOWN), 2.5, 0.0);
        assert_eq!(m.sel, 12);
    }

    #[test]
    fn a_new_library_keeps_the_selected_game() {
        let mut m = menu(&["A", "C", "D"]);
        m.sel = 1;
        let games = ["A", "B", "C", "D"].map(|t| Game::bare(format!("/r/{t}.chd").into())).to_vec();
        let before: Vec<PathBuf> = m.lib.games.iter().map(|g| g.path.clone()).collect();
        m.set_library(Library { games }, bios());
        m.reindexed(&before);
        assert_eq!(m.game().unwrap().title, "C");
        assert_eq!(m.reindex.found, Some((4, 1, 0)));
    }

    #[test]
    fn every_button_of_the_list() {
        let mut m = menu(&["A"]);
        assert!(matches!(tap(&mut m, Joypad::CROSS, 1.0), Some(Action::Launch(g)) if g.title == "A"));
        for (bit, name) in [(Joypad::TRIANGLE, "hist"), (Joypad::L2, "card"), (Joypad::R2, "shots"), (Joypad::SELECT, "opt")] {
            tap(&mut m, bit, 1.0);
            let ok = match m.screen {
                Screen::History => name == "hist",
                Screen::Card(_) => name == "card",
                Screen::Shots(_) => name == "shots",
                Screen::Options => name == "opt",
                _ => false,
            };
            assert!(ok, "{name}: {:?}", m.screen);
            tap(&mut m, Joypad::CIRCLE, 1.0);
            assert_eq!(m.screen, Screen::List);
        }
        // Sem manual, sem contracapa; START não faz nada aqui.
        for bit in [Joypad::CIRCLE, Joypad::SQUARE, Joypad::START] {
            assert!(tap(&mut m, bit, 1.0).is_none());
            assert_eq!(m.screen, Screen::List);
        }
    }

    #[test]
    fn options_change_the_config() {
        let mut m = menu(&["A"]);
        tap(&mut m, Joypad::SELECT, 1.0);
        assert!(!m.options().contains(&Opt::Update));
        let go = |m: &mut Menu, o: Opt| m.opt = m.options().iter().position(|x| *x == o).unwrap();
        go(&mut m, Opt::Composite);
        assert!(matches!(tap(&mut m, Joypad::CROSS, 1.0), Some(Action::Config)));
        assert!(!m.cfg.composite, "vem ligado de fábrica");
        go(&mut m, Opt::Bios);
        tap(&mut m, Joypad::CROSS, 1.0);
        assert_eq!(m.cfg.bios.as_deref(), Some("SCPH5500.BIN"));
        go(&mut m, Opt::PowerOff);
        assert!(tap(&mut m, Joypad::CROSS, 1.0).is_none());
        assert!(matches!(tap(&mut m, Joypad::CROSS, 1.0), Some(Action::PowerOff)));
        // Ligar o modo Zaparoo muda para onde se volta.
        go(&mut m, Opt::Zaparoo);
        tap(&mut m, Joypad::CROSS, 1.0);
        tap(&mut m, Joypad::CIRCLE, 1.0);
        assert_eq!(m.screen, Screen::Nfc);
        let hold = Joypad(Joypad::START | Joypad::SELECT);
        m.update(hold, hold, 2.0, 0.0);
        m.update(NONE, hold, 5.1, 0.0);
        assert_eq!(m.screen, Screen::Options);
    }

    #[test]
    fn wifi_password_goes_and_comes_back() {
        let mut m = menu(&["A"]);
        tap(&mut m, Joypad::SELECT, 1.0);
        m.wifi_scanned(crate::netctl::sample());
        tap(&mut m, Joypad::DOWN, 1.0);
        assert!(matches!(tap(&mut m, Joypad::CROSS, 1.0), Some(Action::WifiScan { fresh: true })));
        m.wifi_scanned(crate::netctl::sample());
        tap(&mut m, Joypad::DOWN, 1.0);
        tap(&mut m, Joypad::CROSS, 1.0);
        assert_eq!(m.screen, Screen::Keyboard(Kb::WifiPsk("Casa 5G".into())));
        assert!(tap(&mut m, Joypad::START, 1.0).is_none());
        assert!(m.osk_err.is_some());
        m.osk.text = "12345678".into();
        assert!(matches!(tap(&mut m, Joypad::START, 1.0), Some(Action::WifiConnect { psk: Some(p), .. }) if p == "12345678"));
        assert_eq!(m.screen, Screen::Wifi);
        m.wifi_connected(Err("x".into()));
        assert!(m.wifi.status.as_ref().unwrap().contains("Casa 5G"));
    }

    #[test]
    fn unknown_card_shows_a_note_and_returns_to_the_list() {
        let mut m = menu(&["A"]);
        m.card_reading(1.0);
        m.update(NONE, NONE, 2.0, 0.0);
        assert_eq!(m.screen, Screen::Nfc);
        m.card_unknown(4.0);
        m.update(NONE, NONE, 5.0, 0.0);
        assert_eq!(m.screen, Screen::Nfc);
        m.update(NONE, NONE, 4.0 + NOTE_S, 0.0);
        assert_eq!(m.screen, Screen::List);
        assert_eq!(m.card_boot("/r/A.chd".into()).title, "A");
    }

    #[test]
    fn beaten_stamp_keeps_its_date() {
        let root = std::env::temp_dir().join(format!("polystnx-stamp-{}", std::process::id()));
        let mut m = menu(&["A"]);
        m.dirs.saves = root.clone();
        let day = Date { year: 2026, month: 12, day: 14 };
        m.today = Some(day);
        tap(&mut m, Joypad::TRIANGLE, 1.0);
        tap(&mut m, Joypad::SQUARE, 1.0);
        m.today = Some(Date { day: 20, ..day });
        tap(&mut m, Joypad::SQUARE, 1.0);
        assert!(!m.history(Path::new("/r/A.chd")).beaten);
        tap(&mut m, Joypad::SQUARE, 1.0);
        assert_eq!(m.history(Path::new("/r/A.chd")).beaten_on, Some(day));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn erasing_the_whole_card_asks_first() {
        let root = std::env::temp_dir().join(format!("polystnx-card-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("A.mcr");
        let mut card = memcard::blank();
        card[128] = 0x51;
        card[8192..8194].copy_from_slice(b"SC");
        card[8192 + 0x04..8192 + 0x08].copy_from_slice(b"SAVE");
        card[8192 + 0x60] = 1;
        std::fs::write(&path, &card).unwrap();
        let mut v = CardView::open(path.clone(), "A");
        assert_eq!(v.info.used, 1);
        v.update(Joypad(Joypad::TRIANGLE));
        v.update(Joypad(Joypad::CROSS));
        assert_eq!(v.info.used, 1, "o primeiro botão é cancelar");
        v.update(Joypad(Joypad::TRIANGLE));
        v.update(Joypad(Joypad::RIGHT));
        v.update(Joypad(Joypad::CROSS));
        assert_eq!((v.info.used, v.note), (0, "Memory card vazio."));
        assert!(v.update(Joypad(Joypad::CIRCLE)));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
