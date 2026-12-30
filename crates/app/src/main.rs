//! O binário `polystnx`.
//!
//! ```text
//! polystnx [opções]                       liga o sistema (boot → lista → jogo)
//!   --dados DIR    a pasta do jogador: roms, saves, states, screenshots,
//!                  assets e bios (padrão ~/dados)
//!   --sistema DIR  cores, cache e polystnx.cfg (padrão ~/polystnx)
//!   --roms --saves --states --shots --media --bios --cores --cache --cfg
//!                  cada uma em outro lugar
//!   --fullscreen
//!   --from-splash  o boot começa já com a marca (continua o splash do Pi)
//! polystnx shot TELA tela.bmp [--at S] [--jogo NOME] [opções]
//!                                         captura uma tela sem janela
//! polystnx play JOGO [--core C] [opções]  roda um jogo só
//!   --shot tela.bmp [--frames N] [--seq K]  sem janela: salva a tela (ou K
//!                                         quadros seguidos) e sai
//! polystnx list [opções]                  lista os jogos
//! polystnx splash <imagem> [--wait-drm]   tela de boot direto no /dev/fb0 (Pi)
//! polystnx zaparoo-launchers [ROMS] [CTL] o launcher custom do Zaparoo Core (.toml)
//! polystnx ctl launch <SISTEMA> <jogo>    entrega um jogo ao app (launcher do Zaparoo);
//!                                         o mesmo que chamar o binário como `polystnx-ctl`
//! ```

mod facts;
mod game_menu;
mod logo;
mod menu;
mod menu_draw;
mod netctl;
mod pad;
mod paint;
mod pdf;
mod player;
mod power;
mod script;
mod session;
mod sfx;
mod shot;
mod splash;
mod sysinfo;
mod system;
mod thumbs;
mod ui;
mod updater;
mod video;
mod views;
mod watchdog;
mod zap;

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Result};
use polystnx_domain::{Config, Game};

fn main() -> Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Chamado como `polystnx-ctl` (link simbólico): o launcher do Zaparoo.
    let argv0 = std::env::args().next().unwrap_or_default();
    if Path::new(&argv0).file_name().and_then(|n| n.to_str()) == Some("polystnx-ctl") {
        return zap::ctl_main(&args);
    }
    match args.first().map(String::as_str) {
        Some("ctl") => zap::ctl_main(&args[1..]),
        Some("zaparoo-launchers") => {
            let roms = args.get(1).map(PathBuf::from).unwrap_or_else(|| home().join("dados/roms"));
            let ctl = args.get(2).map(String::as_str).unwrap_or("/usr/local/bin/polystnx-ctl");
            print!("{}", polystnx_domain::zaparoo::launchers_toml(&roms, Path::new(ctl)));
            Ok(())
        }
        Some("splash") => match args.get(1) {
            Some(p) => splash::run(Path::new(p), args.iter().any(|a| a == "--wait-drm")),
            None => bail!("uso: polystnx splash <imagem> [--wait-drm]"),
        },
        Some("play") => play(Args::parse(&args[1..])?),
        Some("list") => list(Args::parse(&args[1..])?),
        Some("shot") => shot(Args::parse(&args[1..])?),
        _ => {
            let a = Args::parse(&args)?;
            thumbs::set_dir(a.paths.cache.join("art"));
            system::run(a.cfg, a.fullscreen, a.from_splash, a.paths, None)
        }
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

/// As opções da linha de comando, com os padrões do Pi.
struct Args {
    paths: system::Paths,
    cfg: Config,
    core: Option<PathBuf>,
    fullscreen: bool,
    from_splash: bool,
    at: f32,
    game: Option<String>,
    shot: Option<PathBuf>,
    frames: u32,
    seq: u32,
    rest: Vec<String>,
}

impl Args {
    fn parse(args: &[String]) -> Result<Args> {
        let (mut flags, mut rest) = (std::collections::HashMap::new(), Vec::new());
        let known = [
            "dados", "sistema", "roms", "saves", "states", "shots", "media", "bios", "cores", "cache", "cfg", "core", "at",
            "jogo", "shot", "frames", "seq",
        ];
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.strip_prefix("--") {
                None => rest.push(a.clone()),
                Some(f @ ("fullscreen" | "from-splash")) => {
                    flags.insert(f, String::new());
                }
                Some(f) if known.contains(&f) => {
                    flags.insert(f, it.next().cloned().ok_or_else(|| anyhow!("{a} precisa de um valor"))?);
                }
                Some(_) => bail!("opção desconhecida: {a}"),
            }
        }
        let at = |flag: &str, default: PathBuf| flags.get(flag).map(PathBuf::from).unwrap_or(default);
        let dados = at("dados", home().join("dados"));
        let sys = at("sistema", home().join("polystnx"));
        let paths = system::Paths {
            roms: at("roms", dados.join("roms")),
            saves: at("saves", dados.join("saves")),
            states: at("states", dados.join("states")),
            shots: at("shots", dados.join("screenshots")),
            media: at("media", dados.join("assets")),
            bios: at("bios", dados.join("bios")),
            cores: at("cores", sys.join("cores")),
            cache: at("cache", sys.join("cache")),
            cfg: at("cfg", sys.join("polystnx.cfg")),
        };
        let cfg = std::fs::read_to_string(&paths.cfg).map(|t| Config::parse(&t)).unwrap_or_default();
        let num = |flag: &str, default: u32| flags.get(flag).map_or(Ok(default), |v| v.parse());
        Ok(Args {
            cfg,
            core: flags.get("core").map(PathBuf::from),
            fullscreen: flags.contains_key("fullscreen"),
            from_splash: flags.contains_key("from-splash"),
            at: flags.get("at").map_or(Ok(1.0), |v| v.parse())?,
            game: flags.get("jogo").cloned(),
            shot: flags.get("shot").map(PathBuf::from),
            frames: num("frames", 240)?,
            seq: num("seq", 0)?,
            paths,
            rest,
        })
    }
}

fn shot(a: Args) -> Result<()> {
    let [screen, out] = a.rest.as_slice() else {
        bail!("uso: polystnx shot TELA tela.bmp");
    };
    if screen == "scroll" {
        thumbs::set_dir(a.paths.cache.join("art"));
    }
    let shot = system::UiShot { screen: screen.clone(), out: PathBuf::from(out), at: a.at, game: a.game };
    system::run(a.cfg, a.fullscreen, a.from_splash, a.paths, Some(shot))
}

fn play(a: Args) -> Result<()> {
    let [game] = a.rest.as_slice() else {
        bail!("uso: polystnx play JOGO");
    };
    let path = PathBuf::from(game);
    // Pela pasta dele o jogo ganha as informações e a contagem de discos.
    let lib = path.parent().map(|d| polystnx_domain::scan(d, None)).unwrap_or_default();
    let game = lib.games.into_iter().find(|g| g.path == path).unwrap_or_else(|| Game::bare(path));
    let mut g = a.paths.game_args(game);
    g.core = a.core.unwrap_or(g.core);
    g.shot = a.shot.map(|p| (p, a.frames));
    g.shot_seq = a.seq;
    player::play(a.cfg, a.fullscreen, g)
}

fn list(a: Args) -> Result<()> {
    let (lib, bios) = a.paths.read_games();
    for b in bios {
        println!("BIOS {} ({})", b.file, b.label());
    }
    for g in &lib.games {
        let discs = if g.discs > 1 { format!(" · {} discos", g.discs) } else { String::new() };
        println!("{}{discs}", g.title);
    }
    println!("{}", ui::games_count(lib.games.len()));
    Ok(())
}
