//! O SDL aberto uma vez para o sistema inteiro: janela (ou o KMS no Pi),
//! renderer, eventos, controles e áudio. Menu e jogo usam a mesma sessão.

use anyhow::{anyhow, Result};
use sdl3::event::Event;
use sdl3::keyboard::Keycode;
use sdl3::render::WindowCanvas;
use sdl3::{AudioSubsystem, EventPump, GamepadSubsystem, Sdl};
use polystnx_domain::{Config, Joypad};

use crate::pad::{Pads, Port, MAX_PADS};

pub struct Session {
    _sdl: Sdl,
    pub canvas: WindowCanvas,
    pub events: EventPump,
    pub pad_sys: GamepadSubsystem,
    pub audio_sys: AudioSubsystem,
    pub pads: Pads,
    pub cfg: Config,
    prev: [Joypad; MAX_PADS],
    script: Option<crate::script::Script>,
    /// O fuso do sistema em segundos (lido uma vez, antes do SDL abrir).
    pub utc_offset: i64,
}

/// O fuso local (`date +%z`, "-0300" → -10800). Só na abertura: criar
/// processo com o jogo rodando já travou o core do PSX no Mac.
fn utc_offset() -> i64 {
    let out = std::process::Command::new("date").arg("+%z").output();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    parse_utc_offset(&text).unwrap_or(0)
}

pub fn parse_utc_offset(z: &str) -> Option<i64> {
    let (sign, rest) = match z.as_bytes().first()? {
        b'+' => (1, &z[1..]),
        b'-' => (-1, &z[1..]),
        _ => return None,
    };
    if rest.len() != 4 {
        return None;
    }
    let h: i64 = rest[..2].parse().ok()?;
    let m: i64 = rest[2..].parse().ok()?;
    Some(sign * (h * 3600 + m * 60))
}

impl Session {
    /// A hora local, "14:32", pelo relógio do sistema e o fuso da abertura.
    pub fn clock(&self) -> String {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let day = (now + self.utc_offset).rem_euclid(86_400);
        format!("{:02}:{:02}", day / 3600, day / 60 % 60)
    }
}

/// "29 dez · 22:41".
fn stamp_at(local_secs: i64) -> String {
    let d = polystnx_domain::history::Date::from_local_secs(local_secs);
    let short = d.short();
    let day = short.rsplit_once(' ').map_or(short.as_str(), |(d, _)| d);
    let t = local_secs.rem_euclid(86_400);
    format!("{day} · {:02}:{:02}", t / 3600, t / 60 % 60)
}

/// O modo de tela cheia de `w`×`h` mais perto de 60 Hz, se a TV está em
/// outro tamanho. `None`: já está nele, ou a TV não tem esse modo.
fn mode_to_switch(video: &sdl3::VideoSubsystem, w: u32, h: u32) -> Option<sdl3::video::DisplayMode> {
    let display = video.get_primary_display().ok()?;
    let now = display.get_mode().ok()?;
    let is = |mw: i32, mh: i32| (mw, mh) == (w as i32, h as i32);
    if is(now.w, now.h) {
        return None;
    }
    let off = |hz: f32| (hz - 60.0).abs();
    let best = display
        .get_fullscreen_modes()
        .unwrap_or_default()
        .into_iter()
        // Menos de 59 Hz (1080p24, 1080p30, 50 Hz) não serve para jogo.
        .filter(|m| is(m.w, m.h) && off(m.refresh_rate) < 1.0)
        .min_by(|a, b| off(a.refresh_rate).total_cmp(&off(b.refresh_rate)));
    if best.is_none() {
        log::warn!("a TV não tem {w}x{h} a 60 Hz: fica em {}x{}", now.w, now.h);
    }
    best
}

impl Session {
    /// O relógio é de confiança (ver `today`)?
    pub fn clock_set(&self) -> bool {
        self.today().is_some()
    }

    /// Agora, para a etiqueta de um estado ou screenshot: "29 dez · 22:41".
    /// Vazio sem relógio de confiança.
    pub fn stamp(&self) -> String {
        if !self.clock_set() {
            return String::new();
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        stamp_at(now + self.utc_offset)
    }

    /// O dia de hoje, ou `None` se o relógio ainda não é de confiança: o Pi
    /// não tem relógio próprio e, até a rede acertar a hora, ele retoma a
    /// da última vez que esteve ligado.
    pub fn today(&self) -> Option<polystnx_domain::history::Date> {
        if cfg!(target_os = "linux") && !std::path::Path::new("/run/systemd/timesync/synchronized").exists() {
            return None;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
        Some(polystnx_domain::history::Date::from_local_secs(now + self.utc_offset))
    }
}

/// O que aconteceu desde o último quadro.
#[derive(Default)]
pub struct Poll {
    pub quit: bool,
}

impl Session {
    pub fn new(cfg: Config, fullscreen: bool, headless: bool) -> Result<Self> {
        let utc_offset = utc_offset();
        let sdl = sdl3::init().map_err(|e| anyhow!("SDL: {e}"))?;
        // Renderer de hardware na ordem provada dos apps. No Pi o build do
        // SDL3 só tem kmsdrm + GLES2. Vsync fora: o ritmo é o relógio do core.
        sdl3::hint::set("SDL_RENDER_DRIVER", "opengl,opengles2,gpu,software");
        sdl3::hint::set("SDL_RENDER_VSYNC", "0");
        let video = sdl.video().map_err(|e| anyhow!("vídeo: {e}"))?;
        let audio_sys = sdl.audio().map_err(|e| anyhow!("áudio: {e}"))?;
        let pad_sys = sdl.gamepad().map_err(|e| anyhow!("gamepad: {e}"))?;
        let events = sdl.event_pump().map_err(|e| anyhow!("eventos: {e}"))?;

        let mut builder = video.window("PolyStnX Pi", cfg.width, cfg.height);
        builder.position_centered();
        // A TV já está no modo do boot (720p, que toda TV tem). O
        // padrão é 1080p: troca aqui; sem esse modo na TV, fica o do boot.
        let mode = if fullscreen { mode_to_switch(&video, cfg.width, cfg.height) } else { None };
        if fullscreen && mode.is_none() {
            builder.fullscreen();
        }
        if headless {
            builder.hidden();
        }
        let mut window = builder.build().map_err(|e| anyhow!("janela: {e}"))?;
        if let Some(m) = mode {
            log::info!("modo da TV: {}x{} a {:.2} Hz", m.w, m.h, m.refresh_rate);
            if let Err(e) = window.set_display_mode(m) {
                log::warn!("modo de {}x{}: {e}", cfg.width, cfg.height);
            }
            window.set_fullscreen(true).map_err(|e| anyhow!("tela cheia: {e}"))?;
            window.sync();
        }
        let canvas = window.into_canvas();
        let (ow, oh) = canvas.output_size().unwrap_or((0, 0));
        log::info!("vídeo: {} | renderer: {} | saída: {ow}x{oh}", video.current_video_driver(), canvas.renderer_name);
        if canvas.renderer_name == "software" {
            // Sem GPU: sem bilinear e lento. No Pi, falta o
            // driver da mesa (libgl1-mesa-dri, vc4/v3d).
            log::warn!("renderer por software: confira o driver da GPU (libgl1-mesa-dri)");
        }
        sdl.mouse().show_cursor(false);

        let mut pads = Pads::default();
        pads.sync(&pad_sys);
        Ok(Session {
            _sdl: sdl,
            canvas,
            events,
            pad_sys,
            audio_sys,
            pads,
            cfg,
            prev: [Joypad::default(); MAX_PADS],
            script: crate::script::Script::from_env(),
            utc_offset,
        })
    }

    /// Esvazia a fila de eventos (controles entrando e saindo, fechar).
    pub fn poll(&mut self) -> Poll {
        // Todo laço (menu, carregando, jogo) passa por aqui: é o "estou vivo" do watchdog.
        crate::watchdog::ping();
        let mut out = Poll { quit: self.script.as_ref().is_some_and(|s| s.quit()) };
        for ev in self.events.poll_iter() {
            match ev {
                Event::Quit { .. } => out.quit = true,
                Event::KeyDown { keycode: Some(Keycode::Escape), .. } => out.quit = true,
                Event::GamepadAdded { .. } | Event::GamepadRemoved { .. } => self.pads.sync(&self.pad_sys),
                _ => {}
            }
        }
        out
    }

    /// O estado de todas as portas agora.
    pub fn input(&self) -> [Port; MAX_PADS] {
        let mut ports = self.pads.read(&self.events.keyboard_state());
        if let Some(s) = &self.script {
            ports[0].buttons.0 |= s.held();
        }
        ports
    }

    /// Botões que acabaram de ser apertados, de qualquer controle (as telas
    /// aceitam todos), e os que estão segurados.
    pub fn menu_input(&mut self) -> (Joypad, Joypad) {
        let now = self.input().map(Port::with_stick);
        let mut pressed = 0u16;
        let mut held = 0u16;
        for (n, p) in now.iter().zip(self.prev.iter()) {
            pressed |= n.0 & !p.0;
            held |= n.0;
        }
        self.prev = now;
        (Joypad(pressed), Joypad(held))
    }

    /// Esquece o que estava apertado (ao voltar do jogo, o ✕ que ligou o
    /// jogo não pode contar como um novo no menu).
    pub fn reset_menu_input(&mut self) {
        self.prev = self.input().map(Port::with_stick);
    }

    /// O roteiro quer uma foto: a tela parada precisa ser desenhada de novo.
    pub fn shot_due(&self) -> bool {
        self.script.as_ref().is_some_and(|s| s.shot_due())
    }

    /// Mostra o quadro (e, com roteiro, tira a foto dele).
    pub fn present(&mut self) {
        if let Some(path) = self.script.as_mut().and_then(|s| s.shot()) {
            if let Err(e) = crate::shot::save(&self.canvas, &path) {
                log::warn!("{e:#}");
            }
        }
        self.canvas.present();
    }

    pub fn output_size(&self) -> (u32, u32) {
        self.canvas.output_size().unwrap_or((self.cfg.width, self.cfg.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_are_short() {
        assert_eq!(stamp_at(1_798_329_600 + 22 * 3600 + 41 * 60), "27 dez · 22:41");
    }

    #[test]
    fn parses_utc_offsets() {
        assert_eq!(parse_utc_offset("-0300"), Some(-10800));
        assert_eq!(parse_utc_offset("+0530"), Some(19800));
        assert_eq!(parse_utc_offset("0000"), None);
        assert_eq!(parse_utc_offset(""), None);
    }
}
