//! O desenho das telas do sistema (o estado está em `menu`). As medidas são
//! as do mock aprovado, em 1280×720.

use std::path::{Path, PathBuf};

use polystnx_domain::history::{duration, Date};
use polystnx_domain::osk::OskKey;
use polystnx_domain::{AspectMode, Game, Osk};
use sdl3::pixels::Color;

use crate::menu::{CardView, Kb, Menu, Opt, Screen, UpdState, BOOT_S, LIST_ROWS, STAMP_S, ZAP_OPTIONS_HOLD_S};
use crate::paint::{icons, pal, Align, Async, Painter, H, W};
use crate::ui::{self, ease, Key};

const VERSION: &str = concat!("v.", env!("CARGO_PKG_VERSION"));
const LIST: (f32, f32, f32) = (36.0, 84.0, 566.0);
const ROW_H: f32 = 28.0;

fn fade(c: Color, k: f32) -> Color {
    Color::RGBA(c.r, c.g, c.b, (255.0 * k.clamp(0.0, 1.0)) as u8)
}

fn ring(p: &mut Painter, cx: f32, cy: f32, r: f32, t: f32, c: Color) {
    let at = |i: usize| (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos();
    for i in 0..48 {
        let ((s0, c0), (s1, c1)) = (at(i), at(i + 1));
        p.line(cx + r * c0, cy + r * s0, cx + r * c1, cy + r * s1, t, c);
    }
}

/// O nome desta máquina na rede.
pub fn host_name() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let from_file = if cfg!(target_os = "linux") { std::fs::read_to_string("/etc/hostname").ok() } else { None };
        from_file.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "polystnx-pi".to_string())
    })
}

/// Um texto seguido do próximo: devolve onde ele termina.
fn run(p: &mut Painter, x: f32, cy: f32, px: f32, text: &str, c: Color) -> f32 {
    x + p.mid(text, px, x, cy, c, Align::Left)
}

impl Menu {
    pub fn draw(&mut self, p: &mut Painter, now: f32) {
        let t = now - self.since;
        p.fill(0.0, 0.0, W, H, pal::BG);
        // As telas com estado próprio saem do empréstimo de `self`.
        if let Screen::Manual(m) = &mut self.screen {
            return m.draw(p);
        }
        if let Screen::Shots(s) = &mut self.screen {
            if std::mem::take(&mut s.stale) {
                p.assets.evict_images(s.dir(), &[]);
            }
            return s.draw(p);
        }
        match &self.screen {
            Screen::FirstBoot => draw_first_boot(p),
            Screen::Boot => self.draw_boot(p, t),
            Screen::Welcome { row } => self.draw_welcome(p, *row, now),
            Screen::List => self.draw_list(p, now),
            Screen::History => self.draw_history(p, now),
            Screen::Card(c) => draw_card(p, c, t),
            Screen::Options => self.draw_options(p, now),
            Screen::Wifi => self.draw_wifi(p),
            Screen::Keyboard(kb) => self.draw_keyboard(p, kb, t),
            Screen::Reindex => self.draw_reindex(p, now),
            Screen::Nfc => self.draw_nfc(p, now),
            Screen::Eject { game, played } => {
                let status = match played {
                    0..60 => "Até a próxima".to_string(),
                    s => format!("Você jogou {}", duration(*s)),
                };
                let sub = ui::year_and_publisher(game.info.as_ref());
                ui::draw_travel(p, &self.art(&game.path), &game.title, &sub, &status, true, t);
            }
            Screen::Shots(_) | Screen::Manual(_) => {}
        }
    }

    fn draw_boot(&self, p: &mut Painter, t: f32) {
        ui::brand_tall(p);
        p.text(VERSION, 18.0, W / 2.0, 676.0, pal::DARK, Align::Center);
        // O resto entra devagar: o splash do Pi é só a marca, parada.
        let k = ((t - 0.2) / 0.4).clamp(0.0, 1.0);
        if k == 0.0 {
            return;
        }
        let ready = self.loaded && t >= BOOT_S;
        if !ready {
            // Uma cabeça girando e o rastro apagando atrás.
            for i in 0..10 {
                let i = i as f32;
                let (s, c) = (t * std::f32::consts::TAU - i * 0.34).sin_cos();
                let a = (1.0 - i / 10.0).powi(2);
                p.circle(W / 2.0 + 34.0 * c, 456.0 + 34.0 * s, 3.6 * (1.0 - i / 14.0), fade(pal::SOFT, a * k));
            }
            let pct = ((t / BOOT_S * 100.0) as u32).min(99);
            p.mid(&format!("{pct}%"), 20.0, W / 2.0, 456.0, fade(pal::LIGHT, k), Align::Center);
        } else {
            ui::hints_centered(p, &[(Key::X, "ver os jogos")], 442.0);
        }
        let k = ((t - 0.5) / 0.5).clamp(0.0, 1.0);
        let (tag, text) = self.fact.fact();
        p.text(&format!("Você sabia?  ·  {tag}"), 20.0, W / 2.0, 530.0, fade(pal::GREEN, k), Align::Center);
        for (i, line) in ui::wrap(p, text, 28.0, 860.0, 3).iter().enumerate() {
            p.mid(line, 28.0, W / 2.0, 585.0 + i as f32 * 38.0, fade(pal::LIGHT, k), Align::Center);
        }
    }

    // --- a lista ----------------------------------------------------------

    /// O cabeçalho, na cor do plástico do console: a marca e quantos jogos;
    /// à direita, os controles, o Wi-Fi e a hora.
    fn draw_header(&self, p: &mut Painter) {
        p.fill(0.0, 0.0, W, 72.0, pal::PLASTIC);
        p.fill(0.0, 72.0, W, 2.0, pal::PLASTIC_EDGE);
        ui::brand(p, 19.0, 10.0, 50.0, true, false);
        p.bold(&ui::games_count(self.lib.games.len()), 18.0, 251.0, 25.0, pal::INK);
        let ink = pal::PLASTIC_INK;
        if !self.clock.is_empty() {
            p.mid(&self.clock, 24.0, W - 24.0, 35.0, ink, Align::Right);
        }
        let wifi = [icons::WIFI_0, icons::WIFI_1, icons::WIFI_2, icons::WIFI_3][self.wifi_level()];
        p.art(wifi, W - 103.0 - 32.0, 21.0, 32.0, 28.0, pal::WHITE, 0.0);
        p.fill(W - 151.0, 21.0, 2.0, 28.0, fade(ink, 0.35));

        let mut x = W - 168.0;
        for kind in self.pads.iter().rev() {
            let art = match kind {
                Some(true) => icons::PAD_ANALOG,
                Some(false) => icons::PAD_DIGITAL,
                None => icons::PAD_EMPTY,
            };
            x -= 44.0;
            p.art(art, x, 21.0, 44.0, 30.0, pal::WHITE, 0.0);
            x -= 12.0;
        }
        let label = match self.pads.iter().flatten().collect::<Vec<_>>()[..] {
            [] => "Nenhum controle",
            [true] => "1 controle com analógico",
            [false] => "1 controle sem analógico",
            _ => "2 controles",
        };
        p.mid(label, 18.0, x, 36.0, ink, Align::Right);
    }

    /// 0 sem rede, 1 a 3 pelo sinal. Com cabo, cheio.
    fn wifi_level(&self) -> usize {
        if !self.cfg.network || self.address.is_none() {
            return 0;
        }
        self.wifi.current().map_or(3, |n| match n.signal {
            0..=39 => 1,
            40..=64 => 2,
            _ => 3,
        })
    }

    /// Uma imagem da lista: a pedida se já abriu; senão a última que ficou
    /// pronta (`slot`). `None`: não há o que mostrar.
    fn ready_image(&self, p: &mut Painter, slot: usize, want: Option<&PathBuf>, max: (f32, f32)) -> Option<PathBuf> {
        let want = want?;
        match p.probe_image(want, max.0, max.1) {
            Async::Ready(..) => {
                self.shown.borrow_mut()[slot] = Some(want.clone());
                Some(want.clone())
            }
            Async::Loading => {
                let old = self.shown.borrow()[slot].clone()?;
                matches!(p.probe_image(&old, max.0, max.1), Async::Ready(..)).then_some(old)
            }
            Async::Missing => None,
        }
    }

    fn draw_list(&self, p: &mut Painter, now: f32) {
        self.draw_header(p);
        let (lx, ly, lw) = LIST;
        for (i, g) in self.lib.games.iter().enumerate().skip(self.top).take(LIST_ROWS) {
            let y = ly + (i - self.top) as f32 * ROW_H;
            let on = i == self.sel;
            if on {
                p.fill(lx, y, lw, ROW_H, pal::SEL);
                p.fill(lx, y, 4.0, ROW_H, pal::BLUE);
            }
            let top = y + ((ROW_H - p.assets.line_height(20.0)) / 2.0).round();
            p.text_fit(&g.title, 20.0, lx + 19.0, top, lw - 28.0, if on { pal::WHITE } else { pal::LIGHT }, Align::Left);
        }
        if let Some(note) = self.note(now) {
            p.text(note, 18.0, lx + 19.0, 690.0, pal::GREEN, Align::Left);
        }
        ui::hints(p, &[(Key::Named("SELECT"), "configurações")], 55.0, 656.0);
        let Some(g) = self.game() else { return };
        let art = self.art(&g.path);
        let h = self.history(&g.path);
        let back = art.back.as_ref().filter(|_| self.back_shown.as_ref() == Some(&g.path));
        let (cx, cy) = (648.0, 86.0);
        if let Some(b) = back {
            if p.image_async_at(b, ui::BACK, cx, cy) {
                // Na contracapa só ela aparece.
            } else {
                p.fill(cx, cy, ui::COVER.0, ui::COVER.1, pal::INK);
            }
        } else {
            let d = ui::DISC_LIST;
            match (&art.disc, self.ready_image(p, 1, art.disc.as_ref(), (d, d))) {
                (Some(_), Some(disc)) => {
                    p.spin(&disc, 862.0 + d / 2.0, 102.0 + d / 2.0, d, d, 0.0);
                }
                // Ainda abrindo: sem o CD por um instante.
                (Some(a), None) if p.assets.loading() && a.exists() => {}
                _ => ui::cd(p, None, &g.title, 862.0 + d / 2.0, 102.0 + d / 2.0, d, 0.0),
            }
            match self.ready_image(p, 0, art.cover.as_ref(), ui::COVER) {
                Some(c) => {
                    p.image_at(&c, ui::COVER, cx, cy, pal::WHITE);
                }
                None => ui::no_cover(p, &g.title, cx, cy, ui::COVER),
            }
            if h.beaten {
                let date = h.beaten_on.map(Date::short);
                p.stamp(1138.0, 457.0, 1.0, date.as_deref());
            }
        }
        // As vizinhas já vão abrindo, e só elas ficam na memória.
        self.keep_neighbours(p);
        self.draw_ficha(p, g, &h);

        ui::hint(p, Key::T, "histórico", 797.0, 604.0);
        if art.back.is_some() {
            ui::hint_left(p, Key::Q, if back.is_some() { "capa" } else { "contracapa" }, W - 493.0, 638.0);
        }
        if art.manual.is_some() {
            ui::hint(p, Key::O, "manual", 835.0, 638.0);
        }
        ui::hint(p, Key::X, "jogar", 797.0, 672.0);
        ui::hint(p, Key::Named("L2"), "memory card", 1046.0, 622.0);
        ui::hint(p, Key::Named("R2"), "screenshots", 1046.0, 660.0);
    }

    fn keep_neighbours(&self, p: &mut Painter) {
        let near = self.sel.saturating_sub(3)..(self.sel + 4).min(self.lib.games.len());
        let arts: Vec<_> = near.map(|i| self.art(&self.lib.games[i].path)).collect();
        let shown = self.shown.borrow().clone();
        let d = ui::DISC_LIST;
        for (slot, max) in [(0, ui::COVER), (1, (d, d))] {
            let mut keep: Vec<&Path> = arts.iter().filter_map(|a| if slot == 0 { a.cover.as_deref() } else { a.disc.as_deref() }).collect();
            for path in &keep {
                p.prefetch_image(path, max.0, max.1);
            }
            keep.extend(shown[slot].as_deref());
            p.assets.evict_sized((max.0 as u32, max.1 as u32), &keep);
        }
        // Contracapas: só a do jogo selecionado.
        let back = self.game().and_then(|g| self.art(&g.path).back.clone());
        p.assets.evict_sized((ui::BACK.0 as u32, ui::BACK.1 as u32), &back.as_deref().into_iter().collect::<Vec<_>>());
    }

    /// O nome, o ano, o seu tempo, a nota e quanto o jogo dura.
    fn draw_ficha(&self, p: &mut Painter, g: &Game, h: &polystnx_domain::History) {
        let (x, y) = (668.0, 502.0);
        ui::rule(p, 648.0, y, 90.0);
        p.text_fit(&g.title, 25.0, x, y - 2.0, W - 24.0 - x, pal::WHITE, Align::Left);
        let by = ui::year_and_publisher(g.info.as_ref());
        let mut rest: Vec<(String, Color)> = Vec::new();
        if h.plays > 0 {
            rest.push((format!("{} com você", duration(h.seconds)), pal::GREEN));
        }
        if g.discs > 1 {
            rest.push((format!("{} discos", g.discs), pal::GREY));
        }
        let tail: f32 = rest.iter().map(|(t, _)| p.assets.measure(&format!(" · {t}"), 18.0)).sum();
        let by = if by.is_empty() { "sem informações".to_string() } else { by };
        let by = ui::wrap(p, &by, 18.0, W - 24.0 - x - tail, 1).pop().unwrap_or_default();
        let cy = y + 46.0;
        let mut at = run(p, x, cy, 18.0, &by, pal::GREY);
        for (text, c) in rest {
            at = run(p, at, cy, 18.0, " · ", pal::GREY);
            at = run(p, at, cy, 18.0, &text, c);
        }

        let Some(i) = &g.info else { return };
        let cy = y + 76.0;
        let mut at = x;
        let mut first = true;
        let mut dot = |p: &mut Painter, at: f32| {
            if std::mem::take(&mut first) { at } else { run(p, at + 12.0, cy, 18.0, "·", pal::GREY) + 12.0 }
        };
        if let Some(r) = &i.region {
            at = dot(p, at);
            at = run(p, at, cy, 18.0, r, pal::GREY);
        }
        let sources = [(icons::IGDB, i.nota.as_ref().map(|n| n.to_string())), (icons::HLTB, i.hltb_main.map(ui::minutes))];
        for (icon, text) in sources {
            let Some(text) = text else { continue };
            at = dot(p, at);
            p.art(icon, at, cy - 10.5, 21.0, 21.0, pal::WHITE, 0.0);
            at = run(p, at + 33.0, cy, 18.0, &text, pal::GREY);
        }
    }

    // --- o histórico ------------------------------------------------------

    fn draw_history(&self, p: &mut Painter, now: f32) {
        let Some(g) = self.game() else { return };
        let art = self.art(&g.path);
        let h = self.history(&g.path);
        let d = ui::DISC_HISTORY;
        ui::cd(p, art.disc.as_deref(), &g.title, 84.0 + d / 2.0, 130.0 + d / 2.0, d, 0.0);
        if h.beaten {
            // Nasce maior e bate no lugar.
            let k = self.stamped_at.map_or(1.0, |at| ease((now - at) / STAMP_S));
            let date = h.beaten_on.map(Date::short);
            p.stamp(458.0, 523.0, 1.0 + 0.8 * (1.0 - k), date.as_deref());
        }
        let x = 641.0;
        p.text_fit(&g.title, 32.0, x, 84.0, 600.0, pal::WHITE, Align::Left);
        let by = ui::year_and_publisher(g.info.as_ref());
        let by = if by.is_empty() { "PlayStation".into() } else { format!("PlayStation · {by}") };
        p.text_fit(&by, 20.0, x, 130.0, 600.0, pal::GREY, Align::Left);

        if h.plays == 0 {
            p.text("Ainda sem histórico", 22.0, x, 190.0, pal::GREEN, Align::Left);
            p.text("Ele começa na primeira vez que você jogar.", 20.0, x, 232.0, pal::GREY, Align::Left);
        } else {
            let first = h.first.map_or("Tempo de jogo".into(), |d| format!("Primeira execução: {}", d.long()));
            p.text(&first, 22.0, x, 190.0, pal::GREEN, Align::Left);
            p.text(&duration(h.seconds), 46.0, x, 218.0, pal::WHITE, Align::Left);
            let plays = if h.plays == 1 { "em 1 partida".into() } else { format!("em {} partidas", h.plays) };
            p.text(&plays, 20.0, x, 288.0, pal::GREY, Align::Left);
            let info = g.info.as_ref();
            let bars = [
                ("Você", Some(h.seconds / 60), pal::GREEN),
                ("Principal", info.and_then(|i| i.hltb_main), pal::DARK),
                ("Completo", info.and_then(|i| i.hltb_extra), pal::DARK),
            ];
            let bars: Vec<_> = bars.into_iter().filter_map(|(n, m, c)| Some((n, m?, c))).collect();
            let max = bars.iter().map(|b| b.1).max().unwrap_or(1).max(1);
            for (i, (name, m, c)) in bars.into_iter().enumerate() {
                let y = 330.0 + i as f32 * 27.0;
                let w = (380.0 * m as f32 / max as f32).max(2.0).round();
                p.text(name, 17.0, x, y, pal::GREY, Align::Left);
                p.fill(730.0, y + 4.0, w, 14.0, c);
                p.text(&ui::minutes(m), 17.0, 742.0 + w, y, pal::LIGHT, Align::Left);
            }
            p.text("Últimas partidas", 19.0, x, 512.0, pal::GREEN, Align::Left);
            for (i, play) in h.last.iter().enumerate() {
                let y = 540.0 + i as f32 * 26.0;
                let day = play.date.map_or("sem data".into(), |d| d.relative(self.today));
                p.text(&day, 17.0, x, y, pal::GREY, Align::Left);
                p.text(&duration(play.seconds), 17.0, 881.0, y, pal::LIGHT, Align::Left);
            }
        }
        let used = self.blocks_used(&g.path);
        if h.plays > 0 || used > 0 {
            p.text("Memory card", 19.0, x, 438.0, pal::GREEN, Align::Left);
            p.text(&format!("{used} de 15 blocos usados"), 18.0, x, 468.0, pal::GREY, Align::Left);
            for i in 0..15 {
                p.fill(881.0 + i as f32 * 20.0, 470.0, 16.0, 16.0, if i < used { pal::GREEN } else { pal::SEL });
            }
        }
        let mark = if h.beaten { "desmarcar zerado" } else { "marcar zerado" };
        ui::hints(p, &[(Key::Q, mark), (Key::X, "jogar"), (Key::O, "voltar")], 640.0, 646.0);
    }

    // --- configurações ----------------------------------------------------

    fn draw_address(&self, p: &mut Painter) {
        let addr = match (&self.address, self.cfg.network) {
            (_, false) => "rede desligada".to_string(),
            (Some(ip), true) => format!("{}.local · {ip}", host_name()),
            (None, true) => format!("{}.local · sem conexão", host_name()),
        };
        p.text(&addr, 18.0, W - 56.0, 42.0, pal::GREY, Align::Right);
    }

    /// O nome da linha, o valor (e se é verde) e a explicação.
    fn option_text(&self, o: Opt) -> (&'static str, String, bool, String) {
        let c = &self.cfg;
        let sw = |on: bool, yes: &str, no: &str| (if on { yes } else { no }.to_string(), on);
        let (name, (value, on), help): (_, (String, bool), &str) = match o {
            Opt::Network => (
                "Rede (Wi-Fi, pasta de jogos, SSH)",
                sw(c.network, "ligada", "desligada"),
                "Desligada: Wi-Fi, pasta de jogos e SSH param.",
            ),
            Opt::Wifi => {
                let net = self.wifi.current().map(|n| n.ssid.clone());
                let value = match (net, &self.address) {
                    (Some(n), _) => (n, true),
                    (None, Some(_)) if c.network => ("pelo cabo".into(), true),
                    _ => ("sem rede".into(), false),
                };
                ("Wi-Fi", value, "Escolha a rede e digite a senha com o controle.")
            }
            Opt::Aspect => {
                let (v, on, help) = match c.aspect {
                    AspectMode::FourThreeConsole => ("4:3 + console", true, "Jogo à esquerda; à direita, o console com o CD."),
                    AspectMode::FourThree => ("4:3", false, "Só o jogo, no meio da tela."),
                    AspectMode::Stretched => ("esticada", false, "O jogo ocupa a tela toda, mais largo do que é."),
                };
                ("Tela do jogo", (v.to_string(), on), help)
            }
            Opt::Curve => (
                "Curva da tela (TV de tubo)",
                sw(c.curve, "ligada", "desligada"),
                "Só na imagem do jogo. Desligue se um jogo pesado perder quadros.",
            ),
            Opt::Composite => (
                "Cabo AV (vídeo composto)",
                sw(c.composite, "ligado", "desligado"),
                "Só na imagem do jogo: a cor borra um pouco para o lado, como no cabo amarelo. Igual ao PolyStnX.",
            ),
            Opt::Scanlines => ("Scanlines", sw(c.scanlines, "ligadas", "desligadas"), "Só na imagem do jogo: linhas bem suaves."),
            Opt::DriveSound => (
                "Som do leitor de CD",
                sw(c.drive_sound, "ligado", "desligado"),
                "O barulho do drive enquanto o jogo lê o disco, como no PolyStnX.",
            ),
            Opt::BiosIntro => (
                "Abertura do PlayStation",
                sw(c.bios_intro, "ligada", "desligada"),
                "Toca a abertura da BIOS antes do jogo. Desligada, o jogo entra direto.",
            ),
            Opt::Bios => match self.bios_in_use() {
                Some(b) if b.version.is_empty() => {
                    ("BIOS", (file_stem(&b.file), false), "Este arquivo não parece uma BIOS de PlayStation.")
                }
                Some(b) => ("BIOS", (file_stem(&b.file), true), "Encontrada em bios/ e conferida."),
                None => ("BIOS", ("falta".into(), false), "Copie a BIOS para a pasta bios/ da rede."),
            },
            Opt::Stats => (
                "Mostrar FPS e temperatura",
                sw(c.show_stats, "ligado", "desligado"),
                "Pequeno, no canto do painel.",
            ),
            Opt::Zaparoo => (
                "Modo Zaparoo (só cartão NFC)",
                sw(c.zaparoo_mode, "ligado", "desligado"),
                "Sem lista: o jogo liga e desliga pelo cartão NFC.",
            ),
            Opt::Rescan => (
                "Reindexar jogos",
                Default::default(),
                "Lê a pasta de jogos de novo e deixa as imagens prontas para a lista.",
            ),
            Opt::Update => {
                let (v, on) = match &self.update_state {
                    UpdState::Off => (VERSION.to_string(), false),
                    UpdState::Checking => ("procurando…".into(), false),
                    UpdState::UpToDate => ("em dia".into(), true),
                    UpdState::Available(m) => (format!("v.{} disponível", m.version), true),
                    UpdState::Installing(v) => (format!("instalando v.{v}"), true),
                    UpdState::Installed(_) => ("reiniciando".into(), true),
                    UpdState::Failed(_) => ("falhou".into(), false),
                };
                let help = match &self.update_state {
                    UpdState::Available(_) => "Aperte ✕ para baixar e instalar. O sistema reinicia sozinho.",
                    UpdState::Installed(v) => return ("Atualização", v.clone(), true, "Instalada. O sistema está reiniciando.".into()),
                    UpdState::Failed(e) => return ("Atualização", v, on, format!("{e}. Aperte ✕ para tentar de novo.")),
                    _ => "Procura uma versão nova do PolyStnX Pi.",
                };
                ("Atualização", (v, on), help)
            }
            Opt::PowerOff if self.confirm_off => ("Desligar", Default::default(), "Aperte ✕ de novo para desligar."),
            Opt::PowerOff => ("Desligar", Default::default(), "Desliga o PolyStnX Pi com segurança."),
        };
        (name, value, on, help.to_string())
    }

    fn draw_options(&self, p: &mut Painter, now: f32) {
        p.text("Configurações", 30.0, 56.0, 34.0, pal::LIGHT, Align::Left);
        self.draw_address(p);
        let rows = self.options();
        let pitch = if rows.len() > 13 { 34.0 } else { 37.0 };
        let mut help = String::new();
        for (i, o) in rows.iter().enumerate() {
            let y = 92.0 + i as f32 * pitch;
            let on = i == self.opt;
            let (name, value, green, text) = self.option_text(*o);
            if on {
                p.fill(260.0, y, 760.0, pitch - 1.0, pal::SEL);
                p.fill(260.0, y, 4.0, pitch - 1.0, pal::BLUE);
                help = text;
            }
            let cy = y + (pitch - 1.0) / 2.0;
            p.mid(name, 23.0, 282.0, cy, if on { pal::WHITE } else { pal::LIGHT }, Align::Left);
            if !value.is_empty() {
                let value = ui::wrap(p, &value, 19.0, 300.0, 1).pop().unwrap_or_default();
                ui::chip(p, &value, 19.0, 1002.0, cy, green);
            }
        }
        match self.note(now) {
            Some(n) => p.text(n, 20.0, W / 2.0, 582.0, pal::GREEN, Align::Center),
            None => p.text(&help, 20.0, W / 2.0, 582.0, if self.confirm_off { pal::RED } else { pal::GREY }, Align::Center),
        };
        if rows.get(self.opt) == Some(&Opt::Network) {
            // A senha do SSH também está nas boas-vindas; daqui dá para trocar depois.
            ui::hints_centered(p, &[(Key::X, "mudar"), (Key::T, "senha do SSH"), (Key::O, "voltar")], 640.0);
        } else {
            ui::hints_centered(p, &[(Key::X, "mudar"), (Key::O, "voltar")], 640.0);
        }
    }

    fn draw_wifi(&self, p: &mut Painter) {
        p.text("Wi-Fi", 30.0, 56.0, 34.0, pal::LIGHT, Align::Left);
        self.draw_address(p);
        let (x, y0, w, row_h, rows) = (260.0, 120.0, 760.0, 52.0, 8usize);
        let nets = &self.wifi.networks;
        let empty = if !self.cfg.network {
            "A rede está desligada. Ligue na linha Rede das configurações."
        } else if !nets.is_empty() {
            ""
        } else if self.wifi.scanning {
            "Procurando redes…"
        } else {
            "Nenhuma rede encontrada."
        };
        p.text(empty, 24.0, W / 2.0, 320.0, pal::LIGHT, Align::Center);
        let top = self.wifi_sel.saturating_sub(rows - 1);
        for (i, net) in nets.iter().enumerate().skip(top).take(rows) {
            let y = y0 + (i - top) as f32 * row_h;
            let on = i == self.wifi_sel;
            let bg = if on { pal::SEL } else { pal::BG };
            if on {
                p.fill(x, y, w, row_h - 6.0, pal::SEL);
                p.fill(x, y, 4.0, row_h - 6.0, pal::BLUE);
            }
            p.text_fit(&net.ssid, 24.0, x + 22.0, y + 8.0, 440.0, if on { pal::WHITE } else { pal::LIGHT }, Align::Left);
            // Sinal: quatro tracinhos subindo.
            let bx = x + w - 52.0;
            for k in 0..4u8 {
                let h = 8.0 + k as f32 * 6.0;
                p.fill(bx + k as f32 * 9.0, y + 34.0 - h, 6.0, h, if k < net.bars() { pal::SOFT } else { pal::DARK });
            }
            // Cadeado: rede com senha.
            if net.secure {
                let lx = bx - 34.0;
                p.frame(lx + 3.0, y + 10.0, 12.0, 12.0, 2.5, pal::GREY, bg);
                p.fill(lx, y + 18.0, 18.0, 14.0, pal::GREY);
            }
            if net.active {
                ui::chip(p, "conectado", 17.0, bx - 52.0, y + 23.0, true);
            }
        }
        let status = match (&self.wifi.connecting, &self.wifi.status) {
            (Some(ssid), _) => format!("Conectando em {ssid}…"),
            (None, Some(s)) => s.clone(),
            (None, None) if self.wifi.scanning && !nets.is_empty() => "Procurando redes…".into(),
            _ => String::new(),
        };
        p.text(&status, 22.0, W / 2.0, y0 + rows as f32 * row_h + 20.0, pal::LIGHT, Align::Center);
        ui::hints_centered(p, &[(Key::X, "conectar"), (Key::T, "procurar"), (Key::O, "voltar")], 640.0);
    }

    fn draw_keyboard(&self, p: &mut Painter, kb: &Kb, t: f32) {
        let (title, sub) = match kb {
            Kb::WifiPsk(ssid) => ("Senha do Wi-Fi", ssid.as_str()),
            Kb::SshPassword => ("Nova senha do SSH", "usuário polystnx"),
        };
        p.text(title, 30.0, 56.0, 34.0, pal::LIGHT, Align::Left);
        p.text_fit(sub, 20.0, W - 56.0, 42.0, 560.0, pal::GREY, Align::Right);

        // O campo, com o cursor piscando no fim.
        let (fx, fy, fw, fh) = (260.0, 112.0, 760.0, 64.0);
        p.frame(fx, fy, fw, fh, 2.0, pal::SOFT, pal::SLOT);
        let mut shown = self.osk.display();
        // Comprida demais: mostra o fim.
        while p.assets.measure(&shown, 30.0) > fw - 60.0 {
            shown.remove(0);
        }
        let tw = if shown.is_empty() {
            p.mid("digite com o controle", 26.0, fx + 36.0, fy + fh / 2.0, pal::DARK, Align::Left);
            0.0
        } else {
            p.mid(&shown, 30.0, fx + 22.0, fy + fh / 2.0, pal::WHITE, Align::Left)
        };
        if (t * 2.0) as i32 % 2 == 0 {
            p.fill(fx + 24.0 + tw, fy + 14.0, 3.0, 36.0, pal::SOFT);
        }
        if let Some(e) = self.osk_err {
            p.text(e, 20.0, W / 2.0, fy + fh + 12.0, pal::RED, Align::Center);
        }

        let (kw, kh, gap) = (64.0, 54.0, 8.0);
        for row in 0..Osk::ROWS {
            let keys = self.osk.row_keys(row);
            let width = |k: &OskKey| match k {
                OskKey::Char(_) => kw,
                OskKey::Space => 220.0,
                OskKey::Done => 130.0,
                _ => 120.0,
            };
            let total: f32 = keys.iter().map(|k| width(k) + gap).sum::<f32>() - gap;
            let mut kx = (W - total) / 2.0;
            let ky = 230.0 + row as f32 * (kh + gap) + if row == 4 { 10.0 } else { 0.0 };
            for (col, k) in keys.iter().enumerate() {
                let w = width(k);
                let on = row == self.osk.row && col == self.osk.col;
                p.fill(kx, ky, w, kh, if on { pal::BLUE } else { pal::INK });
                let label = match k {
                    OskKey::Char(c) => c.to_string(),
                    OskKey::Layer => ["ABC", "#?!", "abc"][self.osk.layer].to_string(),
                    OskKey::Space => "espaço".into(),
                    OskKey::Show => (if self.osk.show { "esconder" } else { "ver" }).into(),
                    OskKey::Delete => "apagar".into(),
                    OskKey::Done => "ok".into(),
                };
                let px = if matches!(k, OskKey::Char(_)) { 28.0 } else { 20.0 };
                p.mid(&label, px, kx + w / 2.0, ky + kh / 2.0, if on { pal::WHITE } else { pal::LIGHT }, Align::Center);
                kx += w + gap;
            }
        }
        let start = Key::Named("START");
        ui::hints_centered(p, &[(Key::X, "digitar"), (Key::O, "apagar"), (Key::Q, "espaço"), (Key::T, "aA#"), (start, "pronto")], 640.0);
    }

    // --- reindexar --------------------------------------------------------

    fn draw_reindex(&self, p: &mut Painter, now: f32) {
        use crate::thumbs::Progress;
        ui::brand(p, W / 2.0, 46.0, 60.0, false, true);
        let done = self.reindex_done();
        let title = if done { "Jogos reindexados" } else { "Reindexando jogos" };
        p.text(title, 34.0, W / 2.0, 150.0, pal::LIGHT, Align::Center);

        // 1. A pasta.
        match self.reindex.found {
            None => step(p, 250.0, 1, "Lendo a pasta de jogos", "lendo…", now),
            Some((total, added, removed)) => {
                step(p, 250.0, 2, "Lendo a pasta de jogos", &ui::games_count(total), now);
                let change = [(added, "novo", "novos"), (removed, "saiu", "saíram")];
                let d: Vec<String> =
                    change.iter().filter(|c| c.0 > 0).map(|(n, one, many)| format!("{n} {}", if *n == 1 { one } else { many })).collect();
                let detail = if d.is_empty() { "nada mudou".to_string() } else { d.join(" · ") };
                p.text(&detail, 18.0, 340.0, 286.0, pal::GREY, Align::Left);
            }
        }

        // 2. As imagens.
        let prog = if self.reindex.found.is_some() { Some(crate::thumbs::progress()) } else { None };
        let (state, status, frac) = match prog {
            None => (0, String::new(), 0.0),
            Some(Progress::Counting) => (1, "conferindo…".to_string(), 0.0),
            Some(Progress::Making { done, total }) => (1, format!("{done} de {total}"), done as f32 / total.max(1) as f32),
            Some(Progress::Idle) => (2, "prontas".to_string(), 1.0),
        };
        step(p, 350.0, state, "Preparando as imagens", &status, now);
        let (bx, by, bw, bh) = (340.0, 396.0, 630.0, 12.0);
        p.fill(bx, by, bw, bh, pal::SEL);
        p.fill(bx, by, (bw * frac).round(), bh, pal::BLUE);
        let note = match prog {
            Some(Progress::Making { done, total }) => {
                let since = self.reindex.making_since.get().unwrap_or_else(|| {
                    self.reindex.making_since.set(Some(now));
                    now
                });
                let el = now - since;
                let eta = if done >= 3 && el > 2.0 {
                    let left = (el / done as f32 * total.saturating_sub(done) as f32).ceil() as u32;
                    if left < 60 { "menos de 1 min · ".to_string() } else { format!("~{} min · ", left.div_ceil(60)) }
                } else {
                    String::new()
                };
                format!("{}% · {eta}as imagens são reduzidas uma vez só", (frac * 100.0) as u32)
            }
            Some(Progress::Idle) => "a lista vai rolar sem esperar as imagens".to_string(),
            _ => String::new(),
        };
        p.text(&note, 18.0, bx, by + 24.0, pal::GREY, Align::Left);
        let hint = if done { (Key::X, "ver os jogos") } else { (Key::O, "continuar em segundo plano") };
        ui::hints_centered(p, &[hint], 620.0);
    }

    // --- o cartão NFC -----------------------------------------------------

    fn draw_nfc(&self, p: &mut Painter, now: f32) {
        ui::brand(p, W / 2.0, 18.0, 52.0, false, true);
        let right = W - 60.0;
        p.text(&self.clock, 36.0, right, 30.0, pal::LIGHT, Align::Right);
        let (state, dot) = if self.zaparoo_online { ("Zaparoo conectado", pal::GREEN) } else { ("Zaparoo desligado", pal::RED) };
        let sw = p.text(state, 18.0, right, 82.0, pal::GREY, Align::Right);
        p.circle(right - sw - 14.0, 93.0, 5.0, dot);

        ui::rule(p, 104.0, 226.0, 104.0);
        p.text("Encoste o cartão", 46.0, 130.0, 226.0, pal::WHITE, Align::Left);
        let (sub, c) = if self.card_reading.is_some() {
            ("Lendo o cartão…", pal::GREEN)
        } else {
            self.note(now).map_or(("no leitor NFC para começar a jogar", pal::GREY), |n| (n, pal::GREEN))
        };
        p.text(sub, 24.0, 130.0, 290.0, c, Align::Left);

        // O console vazio, com as ondas do leitor saindo de onde o CD entra.
        ui::console(p, icons::CONSOLE_430, 726.0, 122.0, 430.0, None);
        let u = 430.0 / 320.0;
        if self.card_reading.is_some() {
            for k in 0..3 {
                let t = (now / 1.8 + k as f32 / 3.0).fract();
                ring(p, 726.0 + 160.0 * u, 122.0 + 100.0 * u, 56.0 + 46.0 * t, 3.0, fade(pal::GREEN, (1.0 - t) * 0.8));
            }
        }

        // Quatro capas da biblioteca, trocando a cada 8 s.
        let max = (226.0, 204.0);
        let covers: Vec<PathBuf> = self.lib.games.iter().filter_map(|g| self.art(&g.path).cover.clone()).collect();
        let n = covers.len();
        let first = if n > 4 { (now / 8.0) as usize * 4 % n } else { 0 };
        let shown: Vec<&PathBuf> = (0..n.min(4)).map(|i| &covers[(first + i) % n]).collect();
        let x0 = W / 2.0 - (shown.len() as f32 * 254.0 - 28.0) / 2.0;
        for (i, c) in shown.into_iter().enumerate() {
            if let Async::Ready(_, w, h) = p.probe_image(c, max.0, max.1) {
                p.image_at(c, max, x0 + i as f32 * 254.0 + (max.0 - w as f32) / 2.0, 655.0 - h as f32, pal::WHITE);
            }
        }
        if self.cfg.zaparoo_mode {
            p.text("Segure START + SELECT por 3 s para as configurações", 17.0, W / 2.0, 680.0, pal::GREY, Align::Center);
            if let Some(since) = self.hold_since {
                let k = ((now - since) / ZAP_OPTIONS_HOLD_S).min(1.0);
                p.fill(W / 2.0 - 180.0, 708.0, 360.0, 4.0, pal::SEL);
                p.fill(W / 2.0 - 180.0, 708.0, 360.0 * k, 4.0, pal::GREEN);
            }
        } else {
            ui::hints_centered(p, &[(Key::O, "voltar"), (Key::Named("SELECT"), "configurações")], 676.0);
        }
    }

    // --- boas-vindas ------------------------------------------------------

    fn draw_welcome(&self, p: &mut Painter, row: usize, now: f32) {
        let h = 84.0;
        p.art(icons::P, 240.0, 52.0, h * 330.0 / 386.0, h, pal::WHITE, 0.0);
        let ready = !self.missing_basics();
        let games = self.lib.games.len();
        let (title, sub) = if ready {
            let found = if games == 1 { "1 jogo encontrado".into() } else { format!("{games} jogos encontrados") };
            ("Tudo pronto", format!("{found}. A senha pode ficar para depois."))
        } else {
            ("Boas-vindas ao PolyStnX Pi", "Faltam só estes passos. Cada um se marca sozinho quando fica pronto.".into())
        };
        p.text(title, 36.0, 336.0, 50.0, pal::WHITE, Align::Left);
        p.text(&sub, 20.0, 336.0, 102.0, pal::GREY, Align::Left);

        let done = self.steps_done();
        let host = host_name();
        let network = match (&self.address, self.wifi.current()) {
            (Some(ip), Some(n)) => format!("{} · {ip}", n.ssid),
            (Some(ip), None) => format!("Pelo cabo · {ip}"),
            _ => String::new(),
        };
        let bios = self.bios_in_use().map(|b| {
            let checked = if b.version.is_empty() { "copiada" } else { "conferida" };
            format!("{}, {checked}", file_stem(&b.file))
        });
        let wait = if done[0] { "esperando" } else { "depois da rede" };
        let steps = [
            ("Conectar o Wi-Fi", "Escolha a rede com o controle. Com cabo, já fica pronto".to_string(), network, "falta"),
            ("Copiar a BIOS", format!("Em smb://{host}.local/polystnx-pi, na pasta bios"), bios.unwrap_or_default(), wait),
            (
                "Copiar os jogos",
                "Na mesma pasta da rede, em roms. Aceita .poly, .chd e .m3u".to_string(),
                format!("{} na lista", ui::games_count(games)),
                wait,
            ),
            ("Trocar a senha do SSH", "A de fábrica é psx, igual para todo mundo".to_string(), "Senha trocada".to_string(), "opcional"),
        ];
        for (i, (name, todo, ok, chip)) in steps.into_iter().enumerate() {
            let y = 180.0 + i as f32 * 98.0;
            if i == row {
                p.fill(240.0, y, 800.0, 86.0, pal::SEL);
                p.fill(240.0, y, 4.0, 86.0, pal::BLUE);
            }
            let (cx, cy) = (282.0, y + 43.0);
            p.circle(cx, cy, 18.0, if done[i] { pal::GREEN } else { pal::INK });
            if done[i] {
                p.art(icons::CHECK_SMALL, cx - 9.0, cy - 9.0, 18.0, 18.0, pal::WHITE, 0.0);
            } else {
                p.mid(&(i + 1).to_string(), 19.0, cx, cy, pal::WHITE, Align::Center);
            }
            p.text(name, 24.0, 320.0, y + 14.0, pal::WHITE, Align::Left);
            p.text_fit(if done[i] { &ok } else { &todo }, 18.0, 320.0, y + 49.0, 560.0, pal::GREY, Align::Left);
            ui::chip(p, if done[i] { "pronto" } else { chip }, 17.0, 1022.0, cy, done[i]);
        }
        if let Some(n) = self.note(now) {
            p.text(n, 19.0, 240.0, 578.0, pal::GREEN, Align::Left);
        }
        let mut h = vec![(Key::Named("SELECT"), "configurações")];
        if ready {
            h.push((Key::Named("START"), "ver os jogos"));
        }
        if !done[row] || row == 3 {
            h.push((Key::X, ["escolher a rede", "procurar de novo", "procurar de novo", "trocar a senha"][row]));
        }
        ui::hints(p, &h, 240.0, 610.0);
    }
}

fn file_stem(name: &str) -> String {
    polystnx_domain::stem(Path::new(name))
}

/// Uma etapa da reindexação: a bolinha (0 esperando, 1 andando, 2 feita), o
/// nome e o estado à direita.
fn step(p: &mut Painter, y: f32, state: u8, name: &str, status: &str, now: f32) {
    let (cx, cy) = (312.0, y + 15.0);
    p.circle(cx, cy, 13.0, if state == 2 { pal::BLUE } else { pal::SEL });
    match state {
        2 => p.art(icons::CHECK, cx - 13.0, cy - 13.0, 26.0, 26.0, pal::WHITE, 0.0),
        1 => p.circle(cx, cy, 8.0 + 2.0 * (now * 4.0).sin(), pal::CROSS),
        _ => {}
    }
    p.text(name, 24.0, 340.0, y, if state == 0 { pal::DARK } else { pal::LIGHT }, Align::Left);
    p.text(status, 22.0, 970.0, y + 2.0, if state == 2 { pal::GREY } else { pal::CROSS }, Align::Right);
}

fn draw_first_boot(p: &mut Painter) {
    let h = 170.0;
    let w = h * 330.0 / 386.0;
    p.art(icons::P, W / 2.0 - w / 2.0, 130.0, w, h, pal::WHITE, 0.0);
    p.text("Preparando o PolyStnX Pi", 36.0, W / 2.0, 340.0, pal::LIGHT, Align::Center);
    let wait = "É a primeira vez ligando. Leva até 2 minutos e o Pi reinicia sozinho.";
    p.text(wait, 22.0, W / 2.0, 400.0, pal::GREY, Align::Center);
    p.text("Não desligue nem tire o cartão.", 22.0, W / 2.0, 440.0, pal::GREEN, Align::Center);
}

/// O memory card: os 15 blocos com os ícones de verdade.
fn draw_card(p: &mut Painter, c: &CardView, t: f32) {
    p.text("Memory card", 32.0, 78.0, 34.0, pal::LIGHT, Align::Left);
    let free = 15 - c.info.used.min(15);
    p.text_fit(&format!("{} · {free} de 15 blocos livres", c.title), 20.0, 78.0, 84.0, 1100.0, pal::GREY, Align::Left);
    let here = c.save_at(c.cell);
    for i in 0..15 {
        let (x, y) = (78.0 + (i % 5) as f32 * 132.0, 150.0 + (i / 5) as f32 * 132.0);
        let save = c.save_at(i);
        let (on, same) = (i == c.cell, save.is_some() && save == here);
        let bg = if on || same { pal::SEL } else { pal::INK };
        p.frame(x, y, 120.0, 120.0, 3.0, if on { pal::BLUE } else if same { pal::DARK } else { bg }, bg);
        if let Some(icon) = save.and_then(|s| c.info.saves[s].icons.first()) {
            p.pixels(icon, 16, x + 20.0, y + 20.0, 80.0);
        }
    }
    let save = here.map(|i| &c.info.saves[i]);
    let y = if save.is_some() { 306.0 } else { 150.0 };
    ui::rule(p, 800.0, y, 70.0);
    let (name, sub) = match save {
        Some(s) => {
            // Um título em japonês não existe na nossa fonte: fica o código.
            let title = if s.title.is_empty() || !p.assets.can_draw(&s.title) { &s.product } else { &s.title };
            let n = s.blocks.len();
            (title.as_str(), format!("{n} {}", if n == 1 { "bloco" } else { "blocos" }))
        }
        None => ("Bloco livre", "Pronto para o jogo salvar aqui.".into()),
    };
    if let Some(s) = save.filter(|s| !s.icons.is_empty()) {
        let frame = (t / 0.2) as usize % s.icons.len();
        p.pixels(&s.icons[frame], 16, 800.0, 150.0, 128.0);
    }
    p.text_fit(name, 24.0, 820.0, y, 400.0, pal::WHITE, Align::Left);
    p.text(&sub, 19.0, 820.0, y + 40.0, pal::GREY, Align::Left);
    p.text(c.note, 20.0, 800.0, 420.0, pal::GREEN, Align::Left);
    let mut h = Vec::new();
    if save.is_some() {
        h.push((Key::Q, "apagar"));
    }
    if c.info.used > 0 {
        h.push((Key::T, "apagar tudo"));
    }
    h.push((Key::O, "voltar"));
    ui::hints(p, &h, 78.0, 616.0);
    if let Some((all, sel)) = c.ask {
        let (title, what) = if all { ("Apagar todos os saves?", c.title.as_str()) } else { ("Apagar este save?", name) };
        ui::ask(p, title, &format!("{what}. Não dá para desfazer."), &["Cancelar", "Apagar"], sel);
    }
}
