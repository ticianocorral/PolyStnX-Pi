//! Um jogo rodando: o core do PlayStation no processo, numa thread só dele,
//! e a tela com o jogo em 4:3 e o painel do console ao lado, com o CD
//! girando. O memory card vai para o disco assim que o jogo grava; estados,
//! screenshots e troca de disco saem do menu (`game_menu`).

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use polystnx_domain::fsutil::write_atomic;
use polystnx_domain::history::{duration, history_dir, history_path, stopwatch, Date, History};
use polystnx_domain::input::{Hold, DISC_COMBO, EXIT_COMBO, MENU_COMBO, RESET_COMBO};
use polystnx_domain::memcard::{self, card_path};
use polystnx_domain::{playable::playable, AspectMode, Config, Game, Joypad, SlotAction, Slots};
use polystnx_emulation::{AnalogStick, Core, Drive, Frame, PadKind, MEMORY_SAVE_RAM};
use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};
use sdl3::render::{BlendMode, FRect, Texture};

use crate::game_menu::{draw_toast, About, Act, GameMenu};
use crate::pad::{Port, BUTTON_BITS, MAX_PADS};
use crate::paint::{free_texture, icons, pal, scaled_target, ui_target, Align, Assets, Painter, Scene, CACHE_BUDGET};
use crate::session::Session;
use crate::sfx::{DriveSound, Foley};
use crate::ui::{self, GameArt};
use crate::video::{game_rect, Video};
use crate::zap::Zap;

/// Um jogo para ligar.
pub struct GameArgs {
    pub core: PathBuf,
    pub game: Game,
    /// A pasta `bios/`.
    pub system_dir: PathBuf,
    pub save_dir: PathBuf,
    pub states_dir: PathBuf,
    pub shots_dir: PathBuf,
    /// Artes (`assets/`).
    pub media: PathBuf,
    /// Arquivos de trabalho (a lista de discos de um `.poly`).
    pub cache: PathBuf,
    /// Captura de teste: roda `frames` quadros, salva a tela e sai.
    pub shot: Option<(PathBuf, u32)>,
    /// Com `shot`: salvar uma sequência de tantos quadros (a cada 3), em
    /// `<nome>-00.bmp`, `<nome>-01.bmp`... Para ver animações.
    pub shot_seq: u32,
}

/// Como o jogo terminou.
#[derive(Debug, PartialEq, Eq)]
pub enum GameEnd {
    /// Saiu pelo menu ou pelo atalho: volta para a lista.
    Back,
    /// Fechar a janela / desligar.
    Quit,
    /// Cartão tirado e ✕ na pergunta: fecha e volta para "encoste o cartão".
    Eject,
    /// Outro cartão no lugar: fecha e mostra o disco novo sendo lido.
    Swap,
    /// Um jogo novo chegou sem cartão (app do Zaparoo no celular).
    Next { game: PathBuf },
}

/// De quantos em quantos quadros o memory card é conferido (2 s).
const CARD_CHECK_FRAMES: u32 = 120;

/// O memory card do jogo: uma cópia do que está no disco, para gravar só
/// quando o jogo muda algo.
struct Card {
    path: PathBuf,
    disk: Vec<u8>,
    /// Mudou na última conferência: grava na próxima, se tiver parado de
    /// mudar (o jogo leva alguns segundos escrevendo um save).
    moving: Vec<u8>,
    /// `false`: captura, ou há no lugar um arquivo que não é um memory card.
    record: bool,
}

impl Card {
    /// Põe o card no console.
    fn insert(core: &mut Core, path: PathBuf, record: bool) -> Card {
        let record = record && {
            let ok = memcard::can_write(&path);
            if !ok {
                log::warn!("{} não é um memory card: nada será gravado", path.display());
            }
            ok
        };
        match std::fs::read(&path) {
            Ok(b) if b.len() == memcard::CARD_SIZE && b.starts_with(b"MC") => {
                core.load_sram(&b);
                log::info!("memory card de {}", path.display());
            }
            // Um jogo novo ganha um card já formatado.
            _ => {
                core.load_sram(&memcard::blank());
            }
        }
        let disk = core.sram().unwrap_or_default();
        Card { path, disk, moving: Vec::new(), record }
    }

    /// Confere e grava se o jogo salvou; `leaving`: na saída, grava já.
    /// Devolve se gravou.
    fn flush(&mut self, core: &mut Core, leaving: bool) -> bool {
        let (mut dirty, mut still) = (false, false);
        core.with_memory(MEMORY_SAVE_RAM, |b| {
            dirty = !b.is_empty() && b != self.disk;
            still = b == self.moving;
        });
        if !dirty {
            self.moving.clear();
            return false;
        }
        let Some(now) = core.sram() else { return false };
        if !still && !leaving {
            self.moving = now;
            return false;
        }
        if self.record {
            if let Err(e) = write_atomic(&self.path, &now) {
                log::warn!("não deu para gravar {}: {e}", self.path.display());
                return false;
            }
            log::info!("memory card gravado em {}", self.path.display());
        }
        self.disk = now;
        self.moving.clear();
        true
    }

    fn blocks(&self) -> usize {
        memcard::parse(&self.disk).map_or(0, |c| c.used as usize)
    }
}

/// De quanto em quanto tempo a história vai para o disco com o jogo
/// ligado: no Pi a energia pode cair a qualquer hora.
const HISTORY_EVERY: Duration = Duration::from_secs(60);

/// Conta o tempo da partida (parado numa pergunta não conta) e grava a
/// história do jogo.
struct PlayClock {
    path: PathBuf,
    /// A história antes desta partida.
    before: History,
    /// `false`: captura, ou o arquivo não pôde ser lido (não grava por cima).
    record: bool,
    played: Duration,
    last: Option<Instant>,
    saved: Duration,
    writer: Option<std::thread::JoinHandle<()>>,
}

impl PlayClock {
    fn new(g: &GameArgs) -> Self {
        let path = history_path(&history_dir(&g.save_dir), &g.game.path);
        let (before, readable) = match History::load(&path) {
            Ok(h) => (h, true),
            Err(e) => {
                log::warn!("história de {}: {e}", g.game.path.display());
                (History::default(), false)
            }
        };
        let record = readable && g.shot.is_none();
        PlayClock { path, before, record, played: Duration::ZERO, last: None, saved: Duration::ZERO, writer: None }
    }

    /// Um quadro do jogo rodou.
    fn tick(&mut self, now: Instant, today: impl FnOnce() -> Option<Date>) {
        if let Some(last) = self.last.replace(now) {
            // Um engasgo longo não vira tempo de jogo.
            self.played += (now - last).min(Duration::from_secs(1));
        }
        if self.record && self.played >= self.saved + HISTORY_EVERY {
            self.saved = self.played;
            self.write(today());
        }
    }

    /// O jogo parou (pergunta na tela): o tempo não corre.
    fn pause(&mut self) {
        self.last = None;
    }

    /// Grava numa thread: o cartão SD pode demorar, e o quadro não espera.
    fn write(&mut self, today: Option<Date>) {
        self.wait();
        let (h, path) = (self.before.with_play(self.played.as_secs(), today), self.path.clone());
        self.writer = Some(std::thread::spawn(move || {
            if let Err(e) = h.save(&path) {
                log::warn!("não deu para gravar {}: {e}", path.display());
            }
        }));
    }

    /// O jogador ligou ou desligou o controle analógico: fica anotado para a
    /// próxima vez deste jogo.
    fn set_analog(&mut self, on: bool, today: Option<Date>) {
        self.before.analog_off = !on;
        if self.record {
            self.write(today);
        }
    }

    fn wait(&mut self) {
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }

    /// O jogo fechou: grava o total e devolve os segundos jogados.
    fn finish(mut self, today: Option<Date>) -> u64 {
        let secs = self.played.as_secs();
        if self.record && secs >= polystnx_domain::history::MIN_PLAY_S {
            self.write(today);
        }
        self.wait();
        secs
    }
}

/// Tempo somado de cada parte do quadro: core, envio da imagem, desenho e
/// `present`. O pior quadro do segundo vai junto.
#[derive(Default)]
struct Prof {
    run: Duration,
    upload: Duration,
    draw: Duration,
    present: Duration,
    worst: Duration,
}

impl Prof {
    /// Média de core + envio + desenho por quadro (ms): o que o quadro
    /// custa sem contar a espera do `present`.
    fn busy_ms(&self, n: u32) -> f64 {
        (self.run + self.upload + self.draw).as_secs_f64() * 1000.0 / n.max(1) as f64
    }

    fn add(&mut self, run: Duration, upload: Duration, draw: Duration, present: Duration) {
        self.run += run;
        self.upload += upload;
        self.draw += draw;
        self.present += present;
        self.worst = self.worst.max(run + upload + draw + present);
    }

    /// "core 9,1 · envio 0,8 · desenho 2,0 · present 4,2 · pior 21 ms" (médias por quadro).
    fn text(&self, n: u32) -> String {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0 / n.max(1) as f64;
        format!(
            "ms/quadro: core {:.1} · envio {:.1} · desenho {:.1} · present {:.1} · pior {:.0}",
            ms(self.run),
            ms(self.upload),
            ms(self.draw),
            ms(self.present),
            self.worst.as_secs_f64() * 1000.0
        )
    }
}

/// Temperatura do processador em °C (no Pi, `thermal_zone0`). Fora do
/// Linux, ou sem o arquivo, `None`.
fn cpu_temp() -> Option<f32> {
    let t = std::fs::read_to_string("/sys/class/thermal/thermal_zone0/temp").ok()?;
    Some(t.trim().parse::<f32>().ok()? / 1000.0)
}

/// O texto do canto, em duas linhas: "60 fps · 52 °C" e "1400 MHz · 612
/// MB livres". O que não der para ler (fora do Pi) fica de fora.
fn stats_text(fps: f64, temp: Option<f32>, mhz: Option<u64>, ram_free: Option<u64>) -> String {
    let mut first = format!("{fps:.0} fps");
    if let Some(t) = temp {
        first += &format!(" · {t:.0} °C");
    }
    let second = [mhz.map(|m| format!("{m} MHz")), ram_free.map(|b| format!("{} MB livres", b / (1024 * 1024)))]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" · ");
    if second.is_empty() {
        first
    } else {
        format!("{first}\n{second}")
    }
}

/// As medidas do Pi agora, no texto do canto.
fn stats_now(fps: f64) -> String {
    stats_text(fps, cpu_temp(), crate::sysinfo::cpu_mhz(), crate::sysinfo::mem_available())
}


/// O painel ao lado do jogo, em pixels de 720p.
const PANEL_X: f32 = 978.0;
const CONSOLE_Y: f32 = 476.0;
const LINE_H: f32 = 25.0;
/// Uma volta do CD no painel.
const SPIN_S: f64 = 1.6;

/// Quanto o painel é maior que em 720p (1,5 em 1080p).
pub fn panel_scale(out_h: u32) -> f32 {
    (out_h as f32 / 720.0).max(0.5)
}

/// Uma linha "rótulo ... valor" do painel.
fn panel_line(p: &mut Painter, label: &str, value: &str, px: f32, y: f32) {
    p.text(label, px, PANEL_X, y, pal::GREY, Align::Left);
    p.text(value, px, PANEL_X + ui::PANEL_W, y, pal::LIGHT, Align::Right);
}

/// O que não muda no painel: logo, nome, histórico, atalhos e o console sem
/// o CD. Devolve a altura das linhas que mudam (a partida e o memory card).
pub fn draw_panel(p: &mut Painter, a: &About, game: &Game, history: &History, zaparoo_mode: bool) -> (f32, f32) {
    let cx = PANEL_X + ui::PANEL_W / 2.0;
    if let Some(l) = &a.art.logo {
        p.game_logo(l, cx - ui::LOGO.0 / 2.0, 22.0, ui::LOGO.0, ui::LOGO.1);
    }
    let lines = ui::wrap_balanced(p, &a.title, 18.0, ui::PANEL_W, 2);
    for (i, l) in lines.iter().enumerate() {
        p.mid(l, 18.0, cx, 124.0 + i as f32 * 24.0, pal::WHITE, Align::Center);
    }
    let by = ui::year_and_publisher(game.info.as_ref());
    let y = 124.0 + lines.len() as f32 * 24.0;
    if let Some(l) = ui::wrap(p, &by, 16.0, ui::PANEL_W, 1).first() {
        p.mid(l, 16.0, cx, y, pal::GREY, Align::Center);
    }

    p.text("Seu histórico", 17.0, cx, 204.0, pal::GREEN, Align::Center);
    let top = 230.0;
    panel_line(p, "Tempo de jogo", &duration(history.seconds), 17.0, top);
    p.text("Nesta partida", 17.0, PANEL_X, top + LINE_H, pal::GREY, Align::Left);
    p.text("Memory card", 17.0, PANEL_X, top + 2.0 * LINE_H, pal::GREY, Align::Left);
    let sep = top + 3.0 * LINE_H + 12.0;
    p.fill(PANEL_X, sep, ui::PANEL_W, 1.0, sdl3::pixels::Color::RGB(0x33, 0x37, 0x41));
    p.text("Controles", 17.0, cx, sep + 12.0, pal::GREEN, Align::Center);
    let mut keys = vec![
        if zaparoo_mode { ("Tirar o cartão", "sair") } else { ("L1 + R1 + START + SELECT", "sair") },
        ("R1 + SELECT (3 s)", "reiniciar"),
        ("L2 + R2 + SELECT", "opções"),
    ];
    if a.discs > 1 {
        keys.push(("L1 + SELECT (3 s)", "trocar disco"));
    }
    for (i, (k, v)) in keys.iter().enumerate() {
        panel_line(p, k, v, 15.0, sep + 38.0 + i as f32 * 23.0);
    }
    let body = if p.out_scale() > 1.2 { icons::CONSOLE_426 } else { icons::CONSOLE_284 };
    ui::console(p, body, PANEL_X, CONSOLE_Y, ui::PANEL_W, None);
    (top + LINE_H, top + 2.0 * LINE_H)
}

/// O que muda no painel, por cima dele a cada quadro.
pub struct Live<'a> {
    pub angle: f64,
    pub seconds: u64,
    pub blocks: usize,
    pub stats: Option<&'a str>,
    /// As alturas que `draw_panel` devolveu.
    pub lines: (f32, f32),
}

pub fn draw_live(p: &mut Painter, a: &About, l: &Live) {
    let u = ui::PANEL_W / 320.0;
    ui::seat(p, PANEL_X, CONSOLE_Y, ui::PANEL_W, l.angle);
    ui::cd(p, a.art.disc.as_deref(), &a.title, PANEL_X + 160.0 * u, CONSOLE_Y + 100.0 * u, ui::disc_of(ui::PANEL_W), l.angle);
    ui::lid(p, PANEL_X, CONSOLE_Y, ui::PANEL_W);
    let right = PANEL_X + ui::PANEL_W;
    p.ticker(&stopwatch(l.seconds), 17.0, right, l.lines.0, pal::LIGHT);
    p.text(&format!("{} de 15 blocos", l.blocks), 17.0, right, l.lines.1, pal::LIGHT, Align::Right);
    if let Some(st) = l.stats {
        p.ticker(&st.replace('\n', " · "), 15.0, right, 684.0, pal::DARK);
    }
}

/// O painel numa textura do tamanho da saída (só a barra da direita é
/// usada): em 1080p a logo, os textos e o console saem com 1,5× mais pixels
/// de lado que em 720p.
fn panel_texture(s: &mut Session, ui: &mut Assets, a: &About, game: &Game, history: &History) -> Option<(Texture, (f32, f32))> {
    let k = panel_scale(s.output_size().1);
    let mut tex = scaled_target(&mut s.canvas, k).ok()?;
    let mut p = Painter::scaled(&mut s.canvas, ui, k);
    let lines = draw_panel(&mut p, a, game, history, s.cfg.zaparoo_mode);
    p.render(&mut tex).ok()?;
    Some((tex, lines))
}

/// Copia a barra da direita do painel (x de 960 a 1280 em 720p) para o lado
/// direito da saída, ao lado do jogo.
fn copy_panel(s: &mut Session, tex: &Texture) {
    let (ow, oh) = s.output_size();
    let rect = game_rect(ow, oh, AspectMode::FourThreeConsole);
    let x = (rect.0 + rect.2 as i32) as f32;
    let k = panel_scale(oh);
    let src = FRect::new(960.0 * k, 0.0, 320.0 * k, 720.0 * k);
    let _ = s.canvas.copy(tex, src, FRect::new(x, 0.0, ow as f32 - x, oh as f32));
}

/// Uma camada transparente de 1280×720 por cima do jogo.
fn overlay_layer(s: &mut Session) -> Result<Texture> {
    let mut t = ui_target(&mut s.canvas)?;
    t.set_blend_mode(BlendMode::Blend);
    Ok(t)
}

/// As opções do core. Valem antes do `init`.
fn set_options(core: &mut Core, cfg: &Config) {
    let intro = if cfg.bios_intro { "enabled" } else { "disabled" };
    for (key, value) in [
        ("show_bios_bootlogo", intro),
        ("bios", "auto"),
        ("memcard1", "libretro"),
        // Um memory card por jogo, no slot 1.
        ("memcard2", "none"),
        // Sem pontilhado: mais leve, e a imagem fica mais limpa.
        ("dithering", "disabled"),
        ("vibration", "enabled"),
        // L1 + R1 + SELECT é meio caminho do nosso atalho de sair.
        ("analog_combo", "disabled"),
        ("spu_thread", "disabled"),
    ] {
        core.set_variable(&format!("pcsx_rearmed_{key}"), value);
    }
}

/// O core, do `dlopen` até o disco girando.
fn load_core(g: &GameArgs, cfg: &Config) -> Result<Core> {
    let t0 = Instant::now();
    let mut core = Core::load(&g.core).with_context(|| format!("core {}", g.core.display()))?;
    std::fs::create_dir_all(&g.save_dir).ok();
    // A escolhida nas opções ou a primeira que houver.
    let bios = cfg.bios.clone().filter(|b| g.system_dir.join(b).is_file());
    let bios = bios.or_else(|| polystnx_domain::bios::list(&g.system_dir).into_iter().next().map(|b| b.file));
    let system = polystnx_domain::bios::selected_system_dir(&g.system_dir, bios.as_deref());
    core.set_directories(&system, &g.save_dir);
    set_options(&mut core, cfg);
    core.init();
    let disc = playable(&g.game.path, &g.cache).with_context(|| format!("abrindo {}", g.game.path.display()))?;
    core.load_game(&disc, &[]).map_err(|e| anyhow!("o core recusou o disco: {e}"))?;
    log::info!("carregou em {:?} · BIOS {}", t0.elapsed(), bios.as_deref().unwrap_or("nenhuma"));
    Ok(core)
}

/// Só para atravessar a thread do carregamento.
struct SendBox<T>(T);
// SAFETY: o `Core` guarda ponteiros para o próprio estado e para a biblioteca
// (sem estado preso à thread: o estado dos callbacks é posto a cada chamada
// por `Core::enter`), e só uma thread usa o core por vez: esta carrega e, ao
// terminar, entrega para a thread do jogo.
unsafe impl<T> Send for SendBox<T> {}

impl<T> SendBox<T> {
    /// Tira de dentro (numa closure `move`, pega a caixa inteira, que é
    /// `Send`, e não só o campo).
    fn into_inner(self) -> T {
        self.0
    }
}


/// Carrega o core numa thread enquanto o CD sai da caixa para o console. A
/// tela dura o bastante para ele chegar e girar um pouco, mesmo que o core
/// carregue antes. `None` se o jogador fechou a janela no meio.
fn load_animated(s: &mut Session, g: &GameArgs, a: &About, assets: &mut Assets, layer: &mut Texture) -> Result<Option<Core>> {
    if g.shot.is_some() {
        return load_core(g, &s.cfg).map(Some);
    }
    let started = Instant::now();
    let min = Duration::from_secs_f32(ui::DISC_IN_S + 1.3);
    let sub = ui::year_and_publisher(g.game.info.as_ref());
    let cfg = s.cfg.clone();
    let mut foley = Foley::default();
    let mut quit = false;
    let res = std::thread::scope(|sc| {
        let h = sc.spawn(|| load_core(g, &cfg).map(SendBox));
        while !h.is_finished() || (started.elapsed() < min && !quit) {
            quit |= s.poll().quit;
            let t = started.elapsed().as_secs_f32();
            foley.update(&s.audio_sys, cfg.drive_sound.then_some(t > ui::DISC_IN_S - 0.2));
            assets.begin_frame(CACHE_BUDGET);
            let mut p = Painter::new(&mut s.canvas, assets);
            p.fill(0.0, 0.0, 1280.0, 720.0, pal::BG);
            ui::draw_travel(&mut p, &a.art, &a.title, &sub, "Lendo o disco…", false, t);
            if p.render(layer).is_ok() {
                let _ = s.canvas.copy(&*layer, None, None);
            }
            s.present();
            std::thread::sleep(Duration::from_millis(8));
        }
        h.join()
    });
    foley.update(&s.audio_sys, None);
    match res {
        Ok(Ok(core)) if !quit => Ok(Some(core.into_inner())),
        Ok(Ok(_)) => Ok(None),
        Ok(Err(e)) => Err(e),
        Err(_) => bail!("o carregamento do core caiu"),
    }
}

/// Um pedido para a thread do core.
enum Job {
    /// Roda um quadro com estes controles; o `Vec` volta com o áudio dele
    /// (reaproveitado, sem alocar a cada quadro).
    Run([Port; MAX_PADS], Vec<i16>),
    /// O que está ligado em cada porta mudou.
    Pads([PadKind; MAX_PADS]),
    Reset,
    SaveState,
    LoadState(Vec<u8>),
    /// Abre a tampa, põe este disco e fecha.
    SwapDisc(usize),
}

/// O que um `Run` devolve.
struct Ran {
    frame: Option<Frame>,
    audio: Vec<i16>,
    /// Tempo do `retro_run`.
    took: Duration,
    drive: Drive,
    rumble: [(u16, u16); 2],
    /// Blocos usados, quando o jogo acabou de gravar no memory card.
    blocks: Option<usize>,
}

enum Reply {
    Ran(Ran),
    State(Option<Vec<u8>>),
    /// Deu certo? E o disco que ficou no console.
    Disc(bool, usize),
}

fn set_ports(core: &mut Core, kinds: &[PadKind; MAX_PADS], ports: &[Port; MAX_PADS]) {
    for (i, (port, kind)) in ports.iter().zip(kinds).enumerate() {
        // No controle sem analógico, o direcional esquerdo de quem tem um
        // vale como o digital.
        let analog = *kind == PadKind::DualShock;
        let pad = if analog { port.buttons } else { port.with_stick() };
        for (bit, button) in BUTTON_BITS {
            core.set_button(i, button, pad.0 & bit != 0);
        }
        let (l, r) = if analog { (port.left, port.right) } else { Default::default() };
        core.set_analog(i, AnalogStick::Left, l.0, l.1);
        core.set_analog(i, AnalogStick::Right, r.0, r.1);
    }
}

/// Carrega um estado sem mexer no memory card: o que foi salvo nele depois
/// do estado continua lá.
fn load_state(core: &mut Core, state: &[u8]) -> bool {
    let card = core.sram();
    let ok = core.load_state(state);
    if let Some(card) = card {
        core.load_sram(&card);
    }
    ok
}

fn swap_disc(core: &mut Core, i: usize) -> bool {
    core.set_eject_state(true);
    let ok = core.set_image_index(i as u32);
    // O core segura a tampa aberta por uns 2 s, para o jogo perceber.
    core.set_eject_state(false);
    ok
}

/// A thread do core: roda os quadros pedidos e grava o memory card quando
/// ele muda (o disco também sai da thread do desenho). Acaba quando o jogo
/// fecha o canal, com a última gravação.
fn core_worker(core: &mut Core, jobs: Receiver<Job>, out: Sender<Reply>, mut card: Card) {
    let mut frames = 0u32;
    let mut kinds = [PadKind::Digital, PadKind::None];
    while let Ok(job) = jobs.recv() {
        let reply = match job {
            Job::Reset => {
                core.reset();
                continue;
            }
            Job::Pads(now) => {
                for (i, kind) in now.iter().enumerate() {
                    core.set_pad(i as u32, *kind);
                }
                kinds = now;
                continue;
            }
            Job::Run(ports, mut audio) => {
                set_ports(core, &kinds, &ports);
                let t = Instant::now();
                core.run();
                let took = t.elapsed();
                audio.clear();
                audio.extend_from_slice(core.audio());
                frames += 1;
                let saved = frames.is_multiple_of(CARD_CHECK_FRAMES) && card.flush(core, false);
                Reply::Ran(Ran {
                    frame: core.take_frame(),
                    audio,
                    took,
                    drive: core.drive(),
                    rumble: polystnx_emulation::rumble(),
                    blocks: saved.then(|| card.blocks()),
                })
            }
            // ~4,5 MB que viram ~1 MB; no nível 1, rápido até no Pi.
            Job::SaveState => Reply::State(core.save_state().and_then(|s| zstd::bulk::compress(&s, 1).ok())),
            Job::LoadState(z) => {
                let ok = zstd::stream::decode_all(&z[..]).is_ok_and(|s| load_state(core, &s));
                Reply::Disc(ok, core.image_index().unwrap_or(0) as usize)
            }
            Job::SwapDisc(i) => {
                let ok = swap_disc(core, i);
                Reply::Disc(ok, core.image_index().unwrap_or(0) as usize)
            }
        };
        if out.send(reply).is_err() {
            break;
        }
    }
    card.flush(core, true);
}

/// Acima disto (ms de core + envio + desenho por quadro, na média do
/// segundo) o jogo não cabe nos 16,7 ms de um quadro: o core passa a
/// calcular o próximo quadro enquanto este vai para a tela (um jogo
/// pesado leva ~13 ms de core no Pi). Custa
/// um quadro de atraso, então só liga quando precisa e desliga abaixo de
/// `PIPELINE_OFF_MS`.
const PIPELINE_ON_MS: f64 = 12.0;
const PIPELINE_OFF_MS: f64 = 9.0;
/// A média acima não conta o `present`, que em 1080p leva mais de 4 ms com a
/// tela em movimento e varia com a espera da GPU. Por isso o atraso também
/// liga: neste tanto de quadros pulados dentro do segundo, na hora.
const PIPELINE_ON_SKIPS: u32 = 2;

/// O core deve rodar em paralelo com o desenho?
fn want_pipeline(on: bool, busy_ms: f64, skipped: u32) -> bool {
    if on {
        busy_ms >= PIPELINE_OFF_MS || skipped >= PIPELINE_ON_SKIPS
    } else {
        busy_ms > PIPELINE_ON_MS || skipped >= PIPELINE_ON_SKIPS
    }
}


fn jpeg(img: &image::RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90);
    if let Err(e) = img.write_with_encoder(enc) {
        log::warn!("jpeg: {e}");
    }
    out
}

/// A tela do jogo: o último quadro e tudo o que vai por cima dele.
struct Stage {
    video: Video,
    ui: Assets,
    layer: Texture,
    scene: Option<Scene>,
    panel: Option<(Texture, (f32, f32))>,
}

impl Stage {
    /// O quadro do jogo com o painel. `live`: o que muda no painel.
    fn draw_game(&mut self, s: &mut Session, a: &About, angle: f64, seconds: u64, blocks: usize, stats: Option<&str>) {
        let (ow, oh) = s.output_size();
        let rect = game_rect(ow, oh, s.cfg.aspect);
        self.video.draw(&mut s.canvas, rect);
        let k = panel_scale(oh);
        self.ui.begin_frame(CACHE_BUDGET);
        if let Some((tex, lines)) = &self.panel {
            copy_panel(s, tex);
            let mut p = Painter::scaled(&mut s.canvas, &mut self.ui, k);
            draw_live(&mut p, a, &Live { angle, seconds, blocks, stats, lines: *lines });
            p.draw_now();
        } else if let Some(st) = stats {
            // Em 4:3, na barra preta da esquerda; esticado, por cima da
            // imagem com um fundo escuro para ler.
            let on_bar = rect.0 as f32 >= 140.0 * k;
            let mut p = Painter::scaled(&mut s.canvas, &mut self.ui, k);
            for (i, line) in st.lines().enumerate() {
                let (w, y) = (p.assets.measure(line, 16.0), 12.0 + 22.0 * i as f32);
                if !on_bar {
                    p.fill(8.0, y - 2.0, w + 12.0, 22.0, sdl3::pixels::Color::RGBA(0, 0, 0, 150));
                }
                p.ticker(line, 16.0, 14.0 + w, y, pal::GREY);
            }
            p.draw_now();
        }
    }

    /// Solta tudo da GPU: com `unsafe_textures` nada se libera sozinho, e
    /// cada jogo deixaria dezenas de MB da CMA do Pi para trás.
    fn free(mut self) {
        self.video.free();
        self.ui.free();
        free_texture(self.layer);
        if let Some((t, _)) = self.panel {
            free_texture(t);
        }
    }
}

/// Roda o jogo até ele fechar. Com o Zaparoo (`zap`), o cartão também
/// manda: tirou, 3 s depois pausa e pergunta; voltou, continua. Devolve como
/// acabou e quantos segundos foram jogados.
pub fn run_game(s: &mut Session, g: &GameArgs, mut zap: Option<&mut Zap>) -> Result<(GameEnd, u64)> {
    let mut clock = PlayClock::new(g);
    let mut about = About {
        title: g.game.title.clone(),
        discs: g.game.discs,
        disc: 0,
        states: Slots::states(&g.states_dir, &g.game.path),
        shots: Slots::shots(&g.shots_dir, &g.game.path),
        art: GameArt::of(&g.media, &g.game.path),
        analog_on: !clock.before.analog_off,
    };
    let mut ui_assets = Assets::new()?;
    let mut layer = overlay_layer(s)?;
    let mut core = match load_animated(s, g, &about, &mut ui_assets, &mut layer) {
        Ok(Some(c)) => c,
        other => {
            ui_assets.free();
            free_texture(layer);
            return other.map(|_| (GameEnd::Quit, 0));
        }
    };
    // As imagens da tela do disco entrando não servem mais.
    ui_assets.free();
    let av = core.av_info();
    log::info!(
        "{} {} · {}x{} · {:.2} fps · {} Hz",
        core.system_name(),
        core.system_version(),
        av.base_width,
        av.base_height,
        av.fps,
        av.sample_rate
    );
    let shooting = g.shot.is_some();
    if about.discs > 1 && core.num_images().unwrap_or(1) as usize != about.discs {
        about.discs = core.num_images().unwrap_or(1).max(1) as usize;
        log::warn!("o core vê {} discos", about.discs);
    }
    let card = Card::insert(&mut core, card_path(&g.save_dir, &g.game.path), !shooting);
    let mut blocks = card.blocks();

    let rate = av.sample_rate.round().max(8000.0) as u32;
    let audio: Option<AudioStreamOwner> = s
        .audio_sys
        .default_playback_device()
        .open_device_stream(Some(&AudioSpec::new(Some(rate as i32), Some(2), Some(AudioFormat::S16LE))))
        .and_then(|st| st.resume().map(|_| st))
        .map_err(|e| log::warn!("sem áudio: {e}"))
        .ok();
    if audio.is_some() {
        log::info!("áudio: {} · {rate} Hz", s.audio_sys.current_audio_driver());
    }
    // ~80 ms na fila: nem falta, nem atraso que se sinta.
    let audio_cap = rate as usize * 80 / 1000;
    let mut drive_sound = DriveSound::default();

    let console_layout = s.cfg.aspect == AspectMode::FourThreeConsole;
    let panel = if console_layout { panel_texture(s, &mut ui_assets, &about, &g.game, &clock.before) } else { None };
    // O painel já está na textura: a logo e os textos dele saem da GPU.
    ui_assets.free();
    let mut stage = Stage {
        video: Video::new(s.cfg.curve, s.cfg.scanlines, s.cfg.composite),
        ui: ui_assets,
        layer,
        scene: None,
        panel,
    };
    // O meio da imagem do jogo, para os avisos.
    let toast_x = if console_layout { 480.0 } else { 640.0 };

    let fps = if av.fps > 1.0 { av.fps } else { 60.0 };
    let frame_time = Duration::from_secs_f64(1.0 / fps);
    let show_stats = s.cfg.show_stats;
    let started = Instant::now();

    let worker_core = SendBox(&mut core);
    let res = std::thread::scope(|sc| -> Result<GameEnd> {
        // Os canais nascem aqui dentro: em qualquer saída (até um erro no
        // meio), `job_tx` some antes do `scope` esperar a thread, e ela acaba.
        let (job_tx, job_rx) = channel::<Job>();
        let (out_tx, out_rx) = channel::<Reply>();
        let worker = std::thread::Builder::new()
            .name("core".into())
            .spawn_scoped(sc, move || core_worker(worker_core.into_inner(), job_rx, out_tx, card))
            .context("thread do core")?;
        // Um pedido com resposta, com o core parado (na pausa).
        let ask = |job: Job| -> Result<Reply> {
            job_tx.send(job).map_err(|_| anyhow!("a thread do core parou"))?;
            out_rx.recv().map_err(|_| anyhow!("a thread do core parou"))
        };

        let mut next = Instant::now();
        let mut frames = 0u32;
        let mut fps_t = Instant::now();
        let mut fps_n = 0u32;
        // Onde vai o tempo de cada quadro, somado no segundo (vai para o log).
        let mut prof = Prof::default();
        let mut stats = if show_stats { stats_now(fps) } else { String::new() };
        // Um quadro pedido e ainda não recebido (só com `pipelined`).
        let mut in_flight = false;
        let mut pipelined = false;
        // Frame skip: atrasado (o quadro passou do seu tempo), o próximo roda
        // o core e toca o som mas não é desenhado, e o jogo segue na
        // velocidade certa. Nunca dois seguidos.
        let mut late = false;
        let mut skipped_last = false;
        let mut skipped = 0u32;
        // Quadro repetido: o core entregou a mesma imagem (jogo a 20 ou 30
        // fps) e nada mudou por cima dela: sem desenho nem `present`, a GPU e
        // a CPU descansam. O CD girando pede desenho, mas só enquanto sobra
        // tempo (`pipelined` diz que não sobra).
        let mut redraw = true;
        let mut repeated = 0u32;
        // A imagem de um quadro pulado: se o core disser em seguida "repete o
        // anterior" (quadro sem imagem), o anterior é esta, não a da tela.
        let mut dropped: Option<Frame> = None;
        // Os buffers de áudio vão e voltam da thread do core.
        let mut spare_audio: Vec<Vec<i16>> = Vec::new();

        let mut menu: Option<GameMenu> = None;
        let mut toast: Option<(String, Instant)> = None;
        // Os botões que fecharam o menu (ou abriram o jogo) só chegam ao
        // jogo depois de soltos.
        let mut muted = [u16::MAX; MAX_PADS];
        // Os atalhos só valem de novo depois de soltos.
        let mut combo_held = true;
        let mut reset_hold = Hold::new(RESET_COMBO);
        let mut disc_hold = Hold::new(DISC_COMBO);
        let mut kinds = [PadKind::None; MAX_PADS];
        let mut had_pad = s.pads.kinds()[0].is_some();
        let mut rumbling = [(Instant::now(), false); MAX_PADS];
        // O CD só gira com o jogo rodando.
        let mut angle = 0.0f64;
        let mut menu_t = Instant::now();

        // O ritmo: dorme até a hora do próximo quadro. Atrasado mais de meio
        // quadro, marca `late` e tenta alcançar; muito atrás (4 quadros),
        // desiste e recomeça daqui.
        let pace = |next: &mut Instant, late: &mut bool| {
            *next += frame_time;
            let now = Instant::now();
            if *next > now {
                std::thread::sleep(*next - now);
                *late = false;
            } else {
                *late = now - *next > frame_time / 2;
                if now - *next > frame_time * 4 {
                    *next = now;
                }
            }
        };

        let end = 'game: loop {
            if s.poll().quit {
                break GameEnd::Quit;
            }
            let mut input = s.input();
            // Os controles: entrou, saiu ou mudou de tipo.
            let now_kinds = s.pads.for_game(about.analog_on);
            if now_kinds != kinds {
                log::info!("portas: {now_kinds:?}");
                kinds = now_kinds;
                let _ = job_tx.send(Job::Pads(kinds));
            }
            let has_pad = s.pads.kinds()[0].is_some();
            let analog_pad = s.pads.kinds().contains(&Some(true));
            if had_pad && !has_pad && menu.is_none() {
                log::info!("controle da porta 1 desconectado: pausa");
                menu = Some(GameMenu::pad_lost());
            }
            had_pad = has_pad;

            let pad = input[0].buttons;
            let exit = s.cfg.exit_combo_enabled() && pad.held(EXIT_COMBO);
            let combo = exit || pad.held(MENU_COMBO);
            let t = started.elapsed().as_secs_f32();
            if menu.is_none() {
                if combo && !combo_held {
                    menu = Some(if exit { GameMenu::exit() } else { GameMenu::options() });
                } else if reset_hold.update(pad, t) {
                    log::info!("R1 + SELECT por 3 s: reiniciando o jogo");
                    let _ = job_tx.send(Job::Reset);
                    toast = Some(("Jogo reiniciado".into(), Instant::now()));
                } else if about.discs > 1 && disc_hold.update(pad, t) {
                    menu = Some(GameMenu::discs(&about));
                }
                if menu.is_some() {
                    s.reset_menu_input();
                    menu_t = Instant::now();
                }
            }
            combo_held = combo;

            if let Some(z) = zap.as_deref_mut() {
                for act in z.poll() {
                    match act {
                        SlotAction::AskClose => {
                            log::info!("cartão fora há 3 s: pausa e pergunta");
                            menu = Some(GameMenu::card_out());
                            s.reset_menu_input();
                        }
                        SlotAction::Resume => {
                            log::info!("cartão voltou: continua");
                            menu = None;
                        }
                        SlotAction::CloseAndInsert => break 'game GameEnd::Swap,
                        SlotAction::Boot { game } => break 'game GameEnd::Next { game },
                        SlotAction::Eject => break 'game GameEnd::Eject,
                        _ => {}
                    }
                }
            }

            if let Some(m) = menu.as_mut() {
                clock.pause();
                // O core parado: recebe o quadro que faltava, para a tela (e
                // o estado, e o screenshot) ser o último do jogo.
                if std::mem::take(&mut in_flight) {
                    if let Ok(Reply::Ran(r)) = out_rx.recv() {
                        if let Some(f) = r.frame {
                            let _ = stage.video.upload(&mut s.canvas, f);
                        }
                        spare_audio.push(r.audio);
                    }
                } else if let Some(f) = dropped.take() {
                    let _ = stage.video.upload(&mut s.canvas, f);
                }
                for (i, r) in rumbling.iter_mut().enumerate() {
                    if std::mem::take(&mut r.1) {
                        s.pads.rumble(i, (0, 0), 0);
                    }
                }
                let (pressed, held) = s.menu_input();
                if m.is_card_out() && pressed.held(Joypad::CROSS) {
                    if let Some(z) = zap.as_deref_mut() {
                        if z.slot.confirm_close() == SlotAction::Eject {
                            break GameEnd::Eject;
                        }
                    }
                }
                let dt = menu_t.elapsed().as_secs_f32();
                menu_t = Instant::now();
                let act = if m.is_pad_lost() && (has_pad || pressed.held(Joypad::START)) {
                    Act::Resume
                } else {
                    m.update(&about, analog_pad, pressed, held, dt)
                };
                let mut say = |text: String| toast = Some((text, Instant::now()));
                let mut resume = act == Act::Resume;
                match act {
                    Act::Stay | Act::Resume => {}
                    Act::Exit => {
                        log::info!("sair confirmado: fechando o jogo");
                        break GameEnd::Back;
                    }
                    Act::SaveState(i) => {
                        let done = match (ask(Job::SaveState)?, stage.video.snapshot(256, 192)) {
                            (Reply::State(Some(state)), Some(img)) => {
                                about.states.write(i, &s.stamp(), &jpeg(&img), Some(&state)).map_err(|e| e.to_string())
                            }
                            _ => Err("o core não entregou o estado".into()),
                        };
                        stage.ui.evict_images(about.states.dir(), &[]);
                        say(match done {
                            Ok(()) => format!("Estado salvo no espaço {}", i + 1),
                            Err(e) => {
                                log::warn!("estado {}: {e}", i + 1);
                                "Não deu para salvar o estado".into()
                            }
                        });
                        resume = true;
                    }
                    Act::LoadState(i) => {
                        let ok = match about.states.read_state(i) {
                            Ok(z) => match ask(Job::LoadState(z))? {
                                Reply::Disc(ok, disc) => {
                                    about.disc = disc;
                                    ok
                                }
                                _ => false,
                            },
                            Err(e) => {
                                log::warn!("estado {}: {e}", i + 1);
                                false
                            }
                        };
                        say(if ok { format!("Estado {} carregado", i + 1) } else { "Este estado não abre".into() });
                        resume = true;
                    }
                    Act::TakeShot(i) => {
                        let done = stage.video.snapshot(960, 720).map(|img| about.shots.write(i, &s.stamp(), &jpeg(&img), None));
                        match done {
                            Some(Ok(())) => m.shot_taken(),
                            Some(Err(e)) => log::warn!("screenshot {}: {e}", i + 1),
                            None => {}
                        }
                    }
                    Act::SwapDisc(i) => {
                        if let Reply::Disc(ok, disc) = ask(Job::SwapDisc(i))? {
                            about.disc = disc;
                            say(if ok { format!("Disco {} no console", disc + 1) } else { "Não deu para trocar o disco".into() });
                        }
                        resume = true;
                    }
                    Act::Analog(on) => {
                        about.analog_on = on;
                        clock.set_analog(on, s.today());
                    }
                }
                if resume {
                    menu = None;
                } else {
                    if let Some(dir) = m.take_stale() {
                        stage.ui.evict_images(&dir, &[]);
                    }
                    // Jogo parado: só desenha quando algo muda na tela.
                    if s.shot_due() {
                        stage.scene = None;
                    }
                    stage.ui.begin_frame(CACHE_BUDGET);
                    let mut p = Painter::new(&mut s.canvas, &mut stage.ui);
                    m.draw(&mut p, &about, analog_pad);
                    match p.render_overlay_changed(&mut stage.layer, &mut stage.scene) {
                        Ok(true) => {
                            stage.draw_game(s, &about, angle, clock.played.as_secs(), blocks, None);
                            let _ = s.canvas.copy(&stage.layer, None, None);
                            s.present();
                        }
                        Ok(false) => {}
                        Err(e) => log::warn!("{e}"),
                    }
                    std::thread::sleep(frame_time);
                    continue;
                }
            }
            if stage.scene.take().is_some() {
                // Voltou da pausa: as imagens do menu saem da GPU, e o que
                // está apertado agora não é do jogo.
                stage.ui.free();
                muted = input.map(|p| p.buttons.0);
                next = Instant::now();
                redraw = true;
            }
            for (p, m) in input.iter_mut().zip(&mut muted) {
                *m &= p.buttons.0;
                p.buttons.0 &= !*m;
            }

            clock.tick(Instant::now(), || s.today());
            // Sem pipeline: pede o quadro e espera. Com pipeline: recebe o
            // quadro pedido na volta anterior e já pede o próximo, que o core
            // calcula enquanto este é desenhado.
            if !in_flight {
                let buf = spare_audio.pop().unwrap_or_default();
                if job_tx.send(Job::Run(input, buf)).is_err() {
                    bail!("a thread do core parou");
                }
            }
            let Ok(Reply::Ran(mut ran)) = out_rx.recv() else {
                bail!("a thread do core parou");
            };
            in_flight = false;
            if pipelined {
                let buf = spare_audio.pop().unwrap_or_default();
                in_flight = job_tx.send(Job::Run(input, buf)).is_ok();
            }
            if let Some(n) = ran.blocks {
                blocks = n;
                redraw = true;
            }
            for (i, (on, last)) in ran.rumble.iter().zip(&mut rumbling).enumerate() {
                let want = *on != (0, 0) && kinds[i] == PadKind::DualShock;
                // Cada pedido dura 250 ms: repete antes de acabar.
                if want && (!last.1 || last.0.elapsed() > Duration::from_millis(100)) {
                    s.pads.rumble(i, *on, 250);
                    *last = (Instant::now(), true);
                } else if !want && std::mem::take(&mut last.1) {
                    s.pads.rumble(i, (0, 0), 0);
                }
            }
            if s.cfg.drive_sound {
                drive_sound.mix(&mut ran.audio, rate, ran.drive);
            }
            if let Some(st) = &audio {
                let queued = st.queued_bytes().map(|b| b.max(0) as usize / 4).unwrap_or(0);
                if queued < audio_cap {
                    let _ = st.put_data_i16(&ran.audio);
                }
            }
            frames += 1;
            angle = (angle + 360.0 / (SPIN_S * fps)) % 360.0;
            // Frame skip (ver `late`): o quadro rodou e tocou, mas não vai para a tela.
            let skip_draw = late && !skipped_last && !shooting;
            skipped_last = skip_draw;
            if skip_draw {
                skipped += 1;
                dropped = ran.frame.or(dropped.take());
                spare_audio.push(ran.audio);
                if !pipelined && want_pipeline(false, 0.0, skipped) {
                    log::info!("{skipped} quadros pulados: o core passa a rodar em paralelo com o desenho");
                    pipelined = true;
                }
                pace(&mut next, &mut late);
                continue;
            }
            let t1 = Instant::now();
            let mut changed = false;
            if let Some(frame) = ran.frame.or(dropped.take()) {
                match stage.video.upload(&mut s.canvas, frame) {
                    Ok(c) => changed = c,
                    Err(e) => log::warn!("{e}"),
                }
            }
            let t2 = Instant::now();
            spare_audio.push(ran.audio);
            let forced = std::mem::take(&mut redraw);
            let spinning = stage.panel.is_some() && !pipelined;

            if !(changed || forced || spinning || toast.is_some() || shooting) {
                repeated += 1;
                prof.add(ran.took, t2 - t1, Duration::ZERO, Duration::ZERO);
            } else {
                stage.draw_game(s, &about, angle, clock.played.as_secs(), blocks, show_stats.then_some(stats.as_str()));
                if let Some((text, since)) = &toast {
                    if since.elapsed() < Duration::from_millis(2500) {
                        let mut p = Painter::scaled(&mut s.canvas, &mut stage.ui, panel_scale(s.cfg.height));
                        draw_toast(&mut p, text, toast_x);
                        p.draw_now();
                    } else {
                        toast = None;
                    }
                }

                if let Some((path, at)) = &g.shot {
                    if frames >= *at && g.shot_seq == 0 {
                        crate::shot::save(&s.canvas, path)?;
                        break GameEnd::Quit;
                    }
                    if frames >= *at && (frames - at).is_multiple_of(3) {
                        let n = (frames - at) / 3;
                        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("shot");
                        crate::shot::save(&s.canvas, &path.with_file_name(format!("{stem}-{n:02}.bmp")))?;
                        if n + 1 >= g.shot_seq {
                            break GameEnd::Quit;
                        }
                    }
                }
                let t3 = Instant::now();
                s.present();
                let t4 = Instant::now();
                prof.add(ran.took, t2 - t1, t3 - t2, t4 - t3);
            }

            fps_n += 1;
            if fps_t.elapsed() >= Duration::from_secs(1) {
                // Na captura o laço roda sem freio: mostra o fps do core.
                let measured = if shooting { fps } else { fps_n as f64 / fps_t.elapsed().as_secs_f64() };
                // As medidas leem /sys e /proc: só quando aparecem na tela ou
                // vão para o log (a cada ~5 s).
                let log_now = frames % 300 < 60;
                if show_stats || log_now {
                    stats = stats_now(measured);
                }
                if log_now {
                    let mode = if pipelined { " · core em paralelo" } else { "" };
                    let line = stats.replace('\n', " · ");
                    log::info!("{line} · {}{mode} · {skipped} pulados · {repeated} repetidos", prof.text(fps_n));
                }
                // O jogo cabe no quadro? Senão, o core corre em paralelo.
                let busy = prof.busy_ms(fps_n);
                let want = !shooting && want_pipeline(pipelined, busy, skipped);
                if want != pipelined {
                    let how = if want { "passa a rodar em paralelo com o desenho" } else { "volta a rodar em sequência" };
                    log::info!("{busy:.1} ms por quadro: o core {how}");
                    pipelined = want;
                }
                skipped = 0;
                repeated = 0;
                redraw = true;
                prof = Prof::default();
                fps_t = Instant::now();
                fps_n = 0;
            }

            if !shooting {
                pace(&mut next, &mut late);
            }
        };
        // Fecha o canal: a thread termina o que tem e grava o memory card.
        drop(job_tx);
        for i in 0..MAX_PADS {
            s.pads.rumble(i, (0, 0), 0);
        }
        if worker.join().is_err() {
            log::error!("a thread do core caiu");
        }
        Ok(end)
    });
    stage.free();
    Ok((res?, clock.finish(s.today())))
}

/// `polystnx play`: abre a sessão e roda um jogo só.
pub fn play(cfg: Config, fullscreen: bool, g: GameArgs) -> Result<()> {
    let mut s = Session::new(cfg, fullscreen, g.shot.is_some())?;
    run_game(&mut s, &g, None)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_turns_on_by_cost_or_skips() {
        assert!(!want_pipeline(false, 10.7, 1)); // cabe; um pulo solto não conta
        assert!(want_pipeline(false, 10.7, 2)); 
        assert!(want_pipeline(false, 13.0, 0)); 
        assert!(want_pipeline(true, 10.0, 0)); // sem ligar e desligar à toa
        assert!(!want_pipeline(true, 8.0, 0));
        assert!(want_pipeline(true, 8.0, 3));
    }

    #[test]
    fn play_clock_ignores_pauses_and_saves_the_total() {
        let root = std::env::temp_dir().join(format!("polystnx-clock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let g = GameArgs {
            core: PathBuf::new(),
            game: Game::bare("/j/Zelda (USA).chd".into()),
            system_dir: PathBuf::new(),
            save_dir: root.join("saves"),
            states_dir: PathBuf::new(),
            shots_dir: PathBuf::new(),
            media: PathBuf::new(),
            cache: PathBuf::new(),
            shot: None,
            shot_seq: 0,
        };
        let today = Date { year: 2026, month: 5, day: 3 };
        let mut c = PlayClock::new(&g);
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        // 90 s jogando, 10 min numa pergunta, mais 30 s.
        for i in 0..=180 {
            c.tick(at(i * 500), || Some(today));
        }
        c.pause();
        for i in 0..=60 {
            c.tick(at(690_000 + i * 500), || Some(today));
        }
        assert_eq!(c.finish(Some(today)), 120);
        let h = History::load(&root.join("saves/history/Zelda (USA).txt")).unwrap();
        assert_eq!((h.seconds, h.plays, h.first), (120, 1, Some(today)));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Com o core e um disco de verdade:
    /// `POLYSTNX_CORE=… POLYSTNX_BIOS=pasta POLYSTNX_DISCO=jogo cargo test -- --ignored`
    #[test]
    #[ignore = "precisa do core, da BIOS e de um disco"]
    fn an_old_state_keeps_the_newer_card() {
        let _ = env_logger::builder().filter_level(log::LevelFilter::Info).try_init();
        let var = |n: &str| PathBuf::from(std::env::var_os(n).expect(n));
        let root = std::env::temp_dir().join(format!("polystnx-estado-{}", std::process::id()));
        let g = GameArgs {
            core: var("POLYSTNX_CORE"),
            game: Game::bare(var("POLYSTNX_DISCO")),
            system_dir: var("POLYSTNX_BIOS"),
            save_dir: root.join("saves"),
            states_dir: root.clone(),
            shots_dir: root.clone(),
            media: root.clone(),
            cache: root.join("cache"),
            shot: None,
            shot_seq: 0,
        };
        let mut core = load_core(&g, &Config::default()).unwrap();
        let mut card = memcard::blank();
        core.load_sram(&card);
        for _ in 0..300 {
            core.run();
        }
        let state = core.save_state().unwrap();
        // O jogo salva no memory card depois do estado.
        card[8192] = b'S';
        core.load_sram(&card);
        core.run();
        assert!(load_state(&mut core, &state));
        core.run();
        assert_eq!(core.sram().unwrap()[8192], b'S');
        // E a troca de disco num `.poly` de vários.
        if core.num_images().unwrap_or(1) > 1 {
            assert!(swap_disc(&mut core, 1));
            for _ in 0..200 {
                core.run();
            }
            assert_eq!(core.image_index(), Some(1));
        }
        drop(core);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stats_text_with_and_without_temp() {
        assert_eq!(stats_text(59.94, Some(52.4), None, None), "60 fps · 52 °C");
        assert_eq!(stats_text(30.2, None, None, None), "30 fps");
        assert_eq!(
            stats_text(60.0, Some(55.0), Some(1400), Some(612 * 1024 * 1024)),
            "60 fps · 55 °C\n1400 MHz · 612 MB livres"
        );
    }
}
