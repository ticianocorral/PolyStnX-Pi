//! Um roteiro de botões, para testar o sistema inteiro sem ninguém no
//! controle: `POLYSTNX_ROTEIRO=arquivo polystnx …`. Uma ordem por linha, com
//! o instante em segundos desde que o app abriu:
//!
//! ```text
//! 6.0  CROSS             aperta (0,15 s)
//! 9.5  R+SELECT 3.2      segura por 3,2 s
//! 12   foto lista.bmp    salva a tela
//! 20   fim               fecha o app
//! ```

use std::path::PathBuf;
use std::time::Instant;

use polystnx_domain::Joypad;

enum Step {
    Press(u16, f32),
    Shot(PathBuf),
    Quit,
}

pub struct Script {
    start: Instant,
    steps: Vec<(f32, Step)>,
}

fn button(name: &str) -> Option<u16> {
    Some(match name {
        "CROSS" => Joypad::CROSS,
        "CIRCLE" => Joypad::CIRCLE,
        "SQUARE" => Joypad::SQUARE,
        "TRIANGLE" => Joypad::TRIANGLE,
        "UP" => Joypad::UP,
        "DOWN" => Joypad::DOWN,
        "LEFT" => Joypad::LEFT,
        "RIGHT" => Joypad::RIGHT,
        "START" => Joypad::START,
        "SELECT" => Joypad::SELECT,
        "L1" => Joypad::L,
        "R1" => Joypad::R,
        "L2" => Joypad::L2,
        "R2" => Joypad::R2,
        _ => return None,
    })
}

fn parse(line: &str) -> Option<(f32, Step)> {
    let mut w = line.split_whitespace();
    let at = w.next()?.parse().ok()?;
    let step = match w.next()? {
        "fim" => Step::Quit,
        "foto" => Step::Shot(w.next()?.into()),
        keys => {
            let bits = keys.split('+').map(button).try_fold(0, |all, b| Some(all | b?))?;
            Step::Press(bits, w.next().map_or(Some(0.15), |s| s.parse().ok())?)
        }
    };
    Some((at, step))
}

impl Script {
    pub fn from_env() -> Option<Script> {
        let path = std::env::var_os("POLYSTNX_ROTEIRO")?;
        let text = std::fs::read_to_string(&path).map_err(|e| log::warn!("roteiro: {e}")).ok()?;
        let steps = text.lines().filter(|l| !l.trim().is_empty()).filter_map(|l| {
            parse(l).or_else(|| {
                log::warn!("roteiro: não entendi \"{l}\"");
                None
            })
        });
        Some(Script { start: Instant::now(), steps: steps.collect() })
    }

    fn now(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }

    pub fn held(&self) -> u16 {
        let now = self.now();
        let on = self.steps.iter().filter_map(|(at, s)| match s {
            Step::Press(bits, d) if (*at..at + d).contains(&now) => Some(*bits),
            _ => None,
        });
        on.fold(0, |all, b| all | b)
    }

    pub fn quit(&self) -> bool {
        let now = self.now();
        self.steps.iter().any(|(at, s)| matches!(s, Step::Quit) && now >= *at)
    }

    pub fn shot_due(&self) -> bool {
        let now = self.now();
        self.steps.iter().any(|(at, s)| matches!(s, Step::Shot(_)) && now >= *at)
    }

    /// A foto que está na hora de tirar (uma vez só).
    pub fn shot(&mut self) -> Option<PathBuf> {
        let now = self.now();
        let i = self.steps.iter().position(|(at, s)| matches!(s, Step::Shot(_)) && now >= *at)?;
        match self.steps.remove(i).1 {
            Step::Shot(p) => Some(p),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_orders() {
        assert!(matches!(parse("9.5 R1+SELECT 3.2"), Some((_, Step::Press(b, d))) if b == Joypad::R | Joypad::SELECT && d == 3.2));
        assert!(matches!(parse("12 foto a.bmp"), Some((_, Step::Shot(_)))));
        assert!(parse("12 PULAR").is_none());
    }
}
