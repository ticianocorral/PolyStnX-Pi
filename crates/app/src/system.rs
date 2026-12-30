//! O PolyStnX Pi ligado: boot → lista → CD entrando → jogo → CD de volta à
//! caixa → lista. O que as telas pedem (`menu::Action`) acontece aqui.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant, UNIX_EPOCH};

use anyhow::Result;
use polystnx_domain::bios::{self, BiosInfo};
use polystnx_domain::fsutil::write_atomic;
use polystnx_domain::{scan, Config, Game, Library, SlotAction};
use sdl3::render::Texture;

use crate::facts::Deck;
use crate::menu::{Action, Dirs, Menu, Screen, UpdState};
use crate::netctl::{self, Done, Job};
use crate::paint::{ui_target, Assets, Painter, Scene};
use crate::player::{panel_scale, run_game, GameArgs, GameEnd};
use crate::session::Session;
use crate::zap::{socket_path, Zap};

/// Onde fica cada coisa. No Pi, o sistema em `~/polystnx` e o que é do
/// jogador em `~/dados`, a pasta da rede.
#[derive(Clone)]
pub struct Paths {
    pub roms: PathBuf,
    pub saves: PathBuf,
    pub states: PathBuf,
    pub shots: PathBuf,
    pub media: PathBuf,
    pub bios: PathBuf,
    pub cores: PathBuf,
    /// Arquivos de trabalho: seriais lidos, curiosidades, listas de discos.
    pub cache: PathBuf,
    /// `polystnx.cfg`, regravado quando as opções mudam.
    pub cfg: PathBuf,
}

impl Paths {
    pub fn core(&self) -> PathBuf {
        let ext = if cfg!(target_os = "macos") { "dylib" } else { "so" };
        self.cores.join(format!("pcsx_rearmed_libretro.{ext}"))
    }

    pub fn game_args(&self, game: Game) -> GameArgs {
        GameArgs {
            core: self.core(),
            game,
            system_dir: self.bios.clone(),
            save_dir: self.saves.clone(),
            states_dir: self.states.clone(),
            shots_dir: self.shots.clone(),
            media: self.media.clone(),
            cache: self.cache.clone(),
            shot: None,
            shot_seq: 0,
        }
    }

    /// Existe depois que a senha de fábrica do SSH foi trocada.
    fn ssh_mark(&self) -> PathBuf {
        self.cfg.with_file_name("ssh-trocada")
    }

    pub fn read_games(&self) -> (Library, Vec<BiosInfo>) {
        let lib = scan(&self.roms, Some(&self.cache.join("seriais.txt")));
        log::info!("{} jogos em {}", lib.games.len(), self.roms.display());
        (lib, bios::list(&self.bios))
    }
}

/// Captura de teste de uma tela, sem janela.
pub struct UiShot {
    pub screen: String,
    pub out: PathBuf,
    /// Segundos dentro da tela (animações).
    pub at: f32,
    /// Qual jogo da lista (parte do nome).
    pub game: Option<String>,
}

type Games = (Library, Vec<BiosInfo>);

/// Lê a pasta de jogos numa thread: no cartão, centenas de discos levam
/// segundos, e a tela não pode parar.
fn read_games(paths: &Paths) -> Receiver<Games> {
    let (tx, rx) = channel();
    let paths = paths.clone();
    std::thread::spawn(move || {
        let _ = tx.send(paths.read_games());
    });
    rx
}

/// O que há nas pastas que as telas mostram, para notar mudanças: cada jogo
/// e BIOS com tamanho e data; das artes, só a data das pastas.
fn fingerprint(paths: &Paths) -> Vec<(PathBuf, u64, u64)> {
    let stat = |p: PathBuf| {
        let m = std::fs::metadata(&p).ok()?;
        let at = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
        Some((p, if m.is_dir() { 0 } else { m.len() }, at))
    };
    let list = |d: &Path| std::fs::read_dir(d).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    // `.selected/` (a BIOS escolhida) é nossa: mudar a opção não é novidade.
    let mine = |p: &PathBuf| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
    let files = list(&paths.roms).into_iter().chain(list(&paths.bios));
    let art = list(&paths.media).into_iter().filter(|p| p.is_dir());
    let mut all: Vec<_> = files.chain(art).filter(mine).filter_map(stat).collect();
    all.sort();
    all
}

/// Avisa quando um jogo, uma BIOS ou uma arte foi copiada (ou apagada) pela
/// rede. Só depois que a cópia para de crescer.
fn watch(paths: &Paths) -> Receiver<()> {
    let (tx, rx) = channel();
    let paths = paths.clone();
    std::thread::spawn(move || {
        let mut known = fingerprint(&paths);
        let mut last = known.clone();
        loop {
            std::thread::sleep(Duration::from_secs(4));
            if crate::thumbs::paused() {
                continue; // jogando: o cartão é do jogo
            }
            let now = fingerprint(&paths);
            if now != known && now == last {
                known = now.clone();
                if tx.send(()).is_err() {
                    return;
                }
            }
            last = now;
        }
    });
    rx
}

pub fn run(cfg: Config, fullscreen: bool, from_splash: bool, paths: Paths, shot: Option<UiShot>) -> Result<()> {
    let mut s = Session::new(cfg, fullscreen, shot.is_some())?;
    let mut assets = Assets::new()?;
    let mut target = ui_target(&mut s.canvas)?;
    let deck = paths.cache.join("curiosidades.txt");
    let dirs = Dirs { media: paths.media.clone(), saves: paths.saves.clone(), shots: paths.shots.clone() };
    let mut menu = Menu::new(s.cfg.clone(), dirs, Deck::draw(shot.is_none().then_some(deck.as_path())));
    menu.panel_scale = panel_scale(s.output_size().1);
    menu.today = s.today();
    menu.ssh_changed = paths.ssh_mark().exists();
    if let Some(shot) = &shot {
        return take_shot(&mut s, &mut assets, &mut target, &mut menu, &paths, shot);
    }

    refresh_splash(&mut s, &mut assets, &mut target, &paths);
    // O splash do Pi já mostrou a marca: os textos entram direto.
    menu.since = if from_splash { -0.2 } else { 0.0 };
    menu.address = local_address();
    if cfg!(target_os = "linux") && !s.cfg.network {
        // A rede ficou desligada nas opções: mantém desligada ao ligar.
        set_network(false);
    }

    let start = Instant::now();
    let clock = || start.elapsed().as_secs_f32();
    let mut reading: Option<Receiver<Games>> = Some(read_games(&paths));
    let mut asked = false;
    let changes = watch(&paths);
    // Wi-Fi e SSH respondem por aqui, sem travar a tela.
    let (net_tx, net_rx) = channel::<Done>();
    // Zaparoo: cartões (API do Core) e o `polystnx-ctl` (launcher). Sempre
    // ligado; o modo Zaparoo só esconde a lista.
    let mut zap = Zap::start(&socket_path());
    // Atualização: procura uma vez ao ligar (com rede e endereço).
    if let Some(url) = s.cfg.update_url.clone().filter(|_| s.cfg.network) {
        menu.update_state = UpdState::Checking;
        netctl::spawn(Job::UpdateCheck { url }, net_tx.clone());
    }
    let frame = Duration::from_secs_f64(1.0 / 60.0);
    let mut next = Instant::now();
    // O último quadro na tela: igual, não desenha de novo. Uma vez por
    // segundo redesenha de qualquer jeito (rede de segurança para algo que
    // tenha mexido na tela por fora).
    let mut scene: Option<Scene> = None;
    let mut forced = Instant::now();
    let mut before = clock();
    let mut launch: Option<Game> = None;
    loop {
        if s.poll().quit {
            return Ok(());
        }
        let now = clock();
        while let Ok(done) = net_rx.try_recv() {
            net_done(&mut menu, done, &paths, &net_tx, now);
        }
        if changes.try_iter().count() > 0 && reading.is_none() {
            reading = Some(read_games(&paths));
        }
        if let Some((lib, bios)) = reading.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let old: Vec<PathBuf> = menu.lib.games.iter().map(|g| g.path.clone()).collect();
            menu.set_library(lib, bios);
            // Nas boas-vindas a tela se atualiza sozinha; se a BIOS sumiu,
            // a lista dá lugar a elas.
            if menu.screen == Screen::List && menu.missing_basics() {
                menu.go_home(now);
            }
            if asked {
                menu.reindexed(&old);
            }
            menu.warm_art(if asked { crate::thumbs::REINDEX_WORKERS } else { crate::thumbs::WARM_WORKERS });
            (reading, asked) = (None, false);
        }
        for act in zap.poll() {
            match act {
                SlotAction::ShowInserting => menu.card_reading(now),
                SlotAction::Boot { game } => launch = Some(menu.card_boot(game)),
                SlotAction::Unrecognized => menu.card_unknown(now),
                _ => {}
            }
        }
        menu.zaparoo_online = zap.online;
        menu.pads = s.pads.kinds();
        let (pressed, held) = s.menu_input();
        let action = menu.update(pressed, held, now, now - before);
        before = now;
        match action {
            Some(Action::Launch(game)) => launch = Some(game),
            Some(Action::Config) => {
                s.cfg = menu.cfg.clone();
                save_cfg(&s.cfg, &paths.cfg);
            }
            Some(Action::Network) => {
                s.cfg = menu.cfg.clone();
                save_cfg(&s.cfg, &paths.cfg);
                set_network(s.cfg.network);
                menu.address = if s.cfg.network { local_address() } else { None };
            }
            Some(Action::Rescan) => {
                reading = Some(read_games(&paths));
                asked = true;
            }
            Some(Action::WifiScan { fresh }) => netctl::spawn(Job::Scan { fresh }, net_tx.clone()),
            Some(Action::WifiConnect { ssid, psk }) => netctl::spawn(Job::Connect { ssid, psk }, net_tx.clone()),
            Some(Action::SshPassword(pw)) => netctl::spawn(Job::SshPassword(pw), net_tx.clone()),
            Some(Action::UpdateCheck) => {
                if let Some(url) = s.cfg.update_url.clone() {
                    netctl::spawn(Job::UpdateCheck { url }, net_tx.clone());
                }
            }
            Some(Action::UpdateInstall(m)) => netctl::spawn(Job::UpdateInstall(m), net_tx.clone()),
            Some(Action::PowerOff) => {
                power_off();
                return Ok(());
            }
            None => {}
        }
        if let Some(game) = launch.take() {
            crate::thumbs::pause(true);
            // As texturas da lista saem: a memória da GPU é do jogo.
            assets.evict_images(&paths.media, &[]);
            let end = run_game(&mut s, &paths.game_args(game.clone()), Some(&mut zap));
            crate::thumbs::pause(false);
            let now = clock();
            // O Core precisa saber que o jogo fechou, senão ignora o mesmo
            // cartão de novo. `Next` já é o Core ligando outro jogo.
            if !matches!(end, Ok((GameEnd::Quit | GameEnd::Next { .. }, _))) {
                crate::zap::tell_core_stopped();
            }
            match end {
                Ok((GameEnd::Quit, _)) => return Ok(()),
                Ok((GameEnd::Back, played)) => {
                    zap.game_closed();
                    menu.eject(game, played, now);
                }
                Ok((GameEnd::Eject, played)) => menu.eject(game, played, now),
                Ok((GameEnd::Swap, _)) => menu.card_reading(now),
                Ok((GameEnd::Next { game }, _)) => launch = Some(menu.card_boot(game)),
                Err(e) => {
                    log::error!("{}: {e:#}", game.path.display());
                    zap.game_closed();
                    menu.go_home(now);
                    menu.say(format!("{} não abriu.", game.title), now);
                }
            }
            // O botão que ligou o jogo, ou o atalho de saída, não contam
            // como aperto novo na lista.
            s.reset_menu_input();
            next = Instant::now();
            before = now;
            // A tela tem o último quadro do jogo: o menu desenha tudo de novo.
            scene = None;
            continue;
        }
        menu.clock = s.clock();
        if s.shot_due() {
            scene = None;
        }
        if forced.elapsed() >= Duration::from_secs(1) {
            menu.today = s.today();
            let had = menu.address.is_some();
            menu.address = if s.cfg.network { local_address() } else { None };
            if menu.address.is_some() && !had && !menu.wifi.scanning {
                // O Wi-Fi entrou depois do app: o nome e o sinal da rede.
                menu.wifi.scanning = true;
                netctl::spawn(Job::Scan { fresh: false }, net_tx.clone());
            }
            scene = None;
            forced = Instant::now();
        }
        if draw(&mut s, &mut assets, &mut target, &mut menu, now, &mut scene)? {
            s.present();
        }

        next += frame;
        let t = Instant::now();
        if next > t {
            std::thread::sleep(next - t);
        } else {
            next = t;
        }
    }
}

/// O que veio do `polystnx-net` e da atualização.
fn net_done(menu: &mut Menu, done: Done, paths: &Paths, tx: &Sender<Done>, now: f32) {
    match done {
        Done::Scan(nets) => menu.wifi_scanned(nets),
        Done::Connect(r) => {
            let ok = r.is_ok();
            menu.wifi_connected(r);
            if ok {
                menu.address = local_address();
                menu.wifi.scanning = true;
                netctl::spawn(Job::Scan { fresh: false }, tx.clone());
            }
        }
        Done::SshPassword(Ok(())) => {
            menu.ssh_changed = true;
            if let Err(e) = write_atomic(paths.ssh_mark(), "") {
                log::warn!("{}: {e}", paths.ssh_mark().display());
            }
            menu.say("Senha do SSH trocada.", now);
        }
        Done::SshPassword(Err(e)) => {
            log::warn!("senha do ssh: {e}");
            menu.say("Não deu para trocar a senha do SSH.", now);
        }
        Done::UpdateCheck(Ok(m)) => {
            menu.update_state =
                if m.is_newer_than(&crate::updater::current()) { UpdState::Available(m) } else { UpdState::UpToDate };
        }
        Done::UpdateInstall(Ok(v)) => {
            log::info!("atualizado para v{v}: reiniciando");
            menu.update_state = UpdState::Installed(v.to_string());
            crate::updater::restart();
        }
        Done::UpdateCheck(Err(e)) | Done::UpdateInstall(Err(e)) => {
            log::warn!("atualização: {e}");
            menu.update_state = UpdState::Failed(e);
        }
    }
}

/// `polystnx shot <tela> <arquivo.bmp>`: desenha uma tela com dados de
/// exemplo onde o Mac não tem os de verdade (rede, controles).
fn take_shot(
    s: &mut Session,
    assets: &mut Assets,
    target: &mut Texture,
    menu: &mut Menu,
    paths: &Paths,
    shot: &UiShot,
) -> Result<()> {
    use crate::menu::Kb;
    use polystnx_domain::Joypad;
    let (lib, bios) = paths.read_games();
    menu.set_library(lib, bios);
    if shot.screen == "scroll" {
        return scroll_bench(s, assets, target, menu, &shot.out);
    }
    menu.clock = "22:41".into();
    menu.zaparoo_online = true;
    menu.pads = [Some(true), None];
    menu.address = Some("192.168.0.42".into());
    menu.wifi_scanned(netctl::sample());
    if let Some(name) = &shot.game {
        let name = name.to_lowercase();
        menu.sel = menu.lib.games.iter().position(|g| g.title.to_lowercase().contains(&name)).unwrap_or(0);
    }
    let now = 1000.0;
    let since = now - shot.at;
    let pick = menu.game().cloned();
    let mut press = 0;
    let screen = match shot.screen.as_str() {
        "firstboot" => Screen::FirstBoot,
        "welcome" => {
            (menu.lib, menu.bios) = (Library::default(), Vec::new());
            (menu.address, menu.wifi.networks) = (None, Vec::new());
            Screen::Welcome { row: 0 }
        }
        "ready" => Screen::Welcome { row: 3 },
        "list" => Screen::List,
        "backcover" => {
            press = Joypad::SQUARE;
            Screen::List
        }
        "history" => Screen::History,
        "card" => {
            press = Joypad::L2;
            Screen::List
        }
        "shots" => {
            press = Joypad::R2;
            Screen::List
        }
        "manual" => {
            press = Joypad::CIRCLE;
            Screen::List
        }
        "options" => Screen::Options,
        "wifi" => Screen::Wifi,
        "keyboard" => Screen::Keyboard(Kb::WifiPsk("Casa 5G".into())),
        "nfc" | "reading" => {
            menu.cfg.zaparoo_mode = true;
            menu.card_reading = (shot.screen == "reading").then_some(since);
            Screen::Nfc
        }
        // A reindexação: lendo a pasta, com as imagens andando e pronta.
        "reindex-scan" => Screen::Reindex,
        "reindex" | "reindex-done" => {
            menu.reindex.found = Some((213, 5, 1));
            crate::thumbs::show_progress((shot.screen == "reindex").then_some((318, 852)));
            Screen::Reindex
        }
        "eject" if pick.is_some() => Screen::Eject { game: Box::new(pick.unwrap()), played: 2520 },
        "boot" => Screen::Boot,
        other => anyhow::bail!("tela desconhecida (ou sem jogo): {other}"),
    };
    menu.go(screen, since);
    if press != 0 {
        menu.update(Joypad(press), Joypad(0), since, 0.0);
    }
    // As imagens abrem numa thread: a captura espera elas (até ~5 s).
    for i in 0..100 {
        draw(s, assets, target, menu, now, &mut None)?;
        if i > 1 && !assets.loading() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    crate::shot::save(&s.canvas, &shot.out)
}

/// A atualização pela rede troca só o binário: o `splash.bmp` (a imagem que
/// o Pi mostra antes do app abrir) ficaria com a tela da versão antiga. Na
/// primeira vez que uma versão nova abre, regrava o splash e anota a versão
/// em `splash.ver`. Só onde já existe um `splash.bmp` (no Pi).
fn refresh_splash(s: &mut Session, assets: &mut Assets, target: &mut Texture, paths: &Paths) {
    let Some(dir) = paths.cfg.parent().filter(|d| d.join("splash.bmp").exists()) else {
        return;
    };
    let ver_path = dir.join("splash.ver");
    let current = env!("CARGO_PKG_VERSION");
    if std::fs::read_to_string(&ver_path).is_ok_and(|v| v.trim() == current) {
        return;
    }
    let mut boot = Menu::new(s.cfg.clone(), Dirs::default(), Deck::draw(None));
    let r = draw(s, assets, target, &mut boot, 0.0, &mut None)
        .and_then(|_| crate::shot::save(&s.canvas, &dir.join("splash.bmp")))
        .and_then(|_| Ok(std::fs::write(&ver_path, current)?));
    if let Err(e) = r {
        log::warn!("splash: {e:#}");
    }
}

/// Grava a config (temporário + renomear: a energia pode cair).
fn save_cfg(cfg: &Config, path: &Path) {
    match write_atomic(path, cfg.to_string()) {
        Ok(()) => log::info!("config gravada em {}", path.display()),
        Err(e) => log::warn!("não deu para gravar {}: {e}", path.display()),
    }
}

/// O IP desta máquina na rede local (sem mandar nada: o UDP "conectado" só
/// escolhe a rota).
fn local_address() -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:9").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then(|| ip.to_string())
}

/// Liga/desliga Wi-Fi, pasta de jogos e SSH pelo `polystnx-net` (instalado
/// pelo `setup.sh`, liberado no sudoers). Fora do Pi só registra.
fn set_network(on: bool) {
    let arg = if on { "on" } else { "off" };
    if !cfg!(target_os = "linux") {
        log::info!("rede {arg} (só no Pi)");
        return;
    }
    match std::process::Command::new("sudo").args(["-n", "/usr/local/bin/polystnx-net", arg]).spawn() {
        Ok(_) => log::info!("rede {arg}"),
        Err(e) => log::warn!("polystnx-net {arg}: {e}"),
    }
}

/// Desliga o Pi. Fora do Pi, só fecha o app.
fn power_off() {
    if !cfg!(target_os = "linux") {
        log::info!("desligar (só no Pi): fechando o app");
        return;
    }
    if let Err(e) = std::process::Command::new("sudo").args(["-n", "/usr/bin/systemctl", "poweroff"]).spawn() {
        log::warn!("desligar: {e}");
    }
}

fn draw(
    s: &mut Session,
    assets: &mut Assets,
    target: &mut Texture,
    menu: &mut Menu,
    now: f32,
    scene: &mut Option<Scene>,
) -> Result<bool> {
    assets.begin_frame(crate::paint::CACHE_BUDGET);
    let mut p = Painter::new(&mut s.canvas, assets);
    menu.draw(&mut p, now);
    // Quadro igual ao que já está na tela: nada a fazer (`scene` vazio
    // sempre desenha).
    if !p.render_changed(target, scene)? {
        return Ok(false);
    }
    s.canvas.set_draw_color(sdl3::pixels::Color::RGB(0, 0, 0));
    s.canvas.clear();
    let _ = s.canvas.copy(target, None, None);
    Ok(true)
}

/// `polystnx shot scroll <relatório.txt>`: mede a rolagem da lista como a
/// pessoa faz, segurando baixo do primeiro ao último jogo a 60 quadros por
/// segundo, e depois tocando baixo jogo a jogo. Grava os quadros lentos
/// (acima de 20 ms) com onde o tempo foi: `update`, montar a tela (que
/// sobe texturas, abre imagens e rasteriza textos) e desenhar.
fn scroll_bench(
    s: &mut Session,
    assets: &mut Assets,
    target: &mut sdl3::render::Texture,
    menu: &mut Menu,
    out: &Path,
) -> Result<()> {
    use crate::paint::stats;
    use polystnx_domain::Joypad;
    menu.go(Screen::List, 0.0);
    let len = menu.lib.games.len();
    let frame = Duration::from_secs_f64(1.0 / 60.0);
    let started = Instant::now();
    let mut next = Instant::now();
    let mut scene = None;
    let mut report = String::new();
    let mut times = Vec::new();
    let mut i = 0usize;
    // Segurando: ~ a lista toda; depois 40 toques, um a cada 12 quadros.
    let hold_frames = 60 + len * 8;
    let total = hold_frames + 40 * 12 + 60;
    while i < total {
        let now = started.elapsed().as_secs_f32();
        let (pressed, held) = if i < 30 {
            (Joypad(0), Joypad(0))
        } else if i < hold_frames {
            (Joypad(if i == 30 { Joypad::DOWN } else { 0 }), Joypad(Joypad::DOWN))
        } else if (i - hold_frames).is_multiple_of(12) && i < hold_frames + 40 * 12 {
            // Do fim para cima, um toque a cada 12 quadros.
            (Joypad(Joypad::UP), Joypad(Joypad::UP))
        } else {
            (Joypad(0), Joypad(0))
        };
        let t0 = Instant::now();
        let _ = menu.update(pressed, held, now, 1.0 / 60.0);
        let t1 = Instant::now();
        assets.begin_frame(crate::paint::CACHE_BUDGET);
        let mut p = Painter::new(&mut s.canvas, assets);
        menu.draw(&mut p, now);
        let t2 = Instant::now();
        let changed = p.render_changed(target, &mut scene)?;
        if changed {
            s.canvas.set_draw_color(sdl3::pixels::Color::RGB(0, 0, 0));
            s.canvas.clear();
            let _ = s.canvas.copy(&*target, None, None);
            s.present();
        }
        let t3 = Instant::now();
        let ms = |a: Instant, b: Instant| (b - a).as_secs_f32() * 1000.0;
        let total_ms = ms(t0, t3);
        let [up, sync, text] = stats::take();
        times.push(total_ms);
        if total_ms > 20.0 {
            let sel = menu.sel;
            report.push_str(&format!(
                "quadro {i:4} jogo {sel:3}: {total_ms:6.1} ms = update {:5.1} + montar {:5.1} (texturas {}x {:.1} ms, abertas na hora {}x {:.1} ms, textos {}x {:.1} ms) + desenhar {:5.1}\n",
                ms(t0, t1),
                ms(t1, t2),
                up.0,
                up.1,
                sync.0,
                sync.1,
                text.0,
                text.1,
                ms(t2, t3),
            ));
        }
        i += 1;
        next += frame;
        let t = Instant::now();
        if next > t {
            std::thread::sleep(next - t);
        } else {
            next = t;
        }
    }
    let slow = times.iter().filter(|t| **t > 20.0).count();
    let mut sorted = times.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let pct = |q: f32| sorted[((sorted.len() - 1) as f32 * q) as usize];
    let head = format!(
        "{} jogos, {} quadros: mediana {:.1} ms, p95 {:.1} ms, pior {:.1} ms, {} acima de 20 ms\n",
        len,
        times.len(),
        pct(0.5),
        pct(0.95),
        pct(1.0),
        slow
    );
    print!("{head}");
    std::fs::write(out, head + &report)?;
    Ok(())
}
