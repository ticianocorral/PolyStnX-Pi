//! Controles plug and play: todo gamepad que o SDL vê vira uma porta, na
//! ordem em que conectou, e o tipo é reconhecido sozinho: com direcionais
//! analógicos vira um DualShock, sem eles o controle original. O teclado é
//! reserva na porta 1.

use sdl3::gamepad::{Axis, Button as PadBtn, Gamepad};
use sdl3::joystick::JoystickId;
use sdl3::keyboard::{KeyboardState, Scancode};
use sdl3::GamepadSubsystem;
use polystnx_domain::Joypad;
use polystnx_emulation::{Button, PadKind};

pub const MAX_PADS: usize = 2;
const STICK_DEADZONE: i16 = 16_000;
const TRIGGER_ON: i16 = 12_000;

/// Os botões do SDL pela posição física: o de baixo é o ✕.
const PAD_MAP: [(PadBtn, u16); 14] = [
    (PadBtn::South, Joypad::CROSS),
    (PadBtn::East, Joypad::CIRCLE),
    (PadBtn::West, Joypad::SQUARE),
    (PadBtn::North, Joypad::TRIANGLE),
    (PadBtn::Back, Joypad::SELECT),
    (PadBtn::Start, Joypad::START),
    (PadBtn::LeftShoulder, Joypad::L),
    (PadBtn::RightShoulder, Joypad::R),
    (PadBtn::LeftStick, Joypad::L3),
    (PadBtn::RightStick, Joypad::R3),
    (PadBtn::DPadUp, Joypad::UP),
    (PadBtn::DPadDown, Joypad::DOWN),
    (PadBtn::DPadLeft, Joypad::LEFT),
    (PadBtn::DPadRight, Joypad::RIGHT),
];

const KEY_MAP: [(Scancode, u16); 14] = [
    (Scancode::Z, Joypad::CROSS),
    (Scancode::X, Joypad::CIRCLE),
    (Scancode::A, Joypad::SQUARE),
    (Scancode::S, Joypad::TRIANGLE),
    (Scancode::RShift, Joypad::SELECT),
    (Scancode::Return, Joypad::START),
    (Scancode::Q, Joypad::L),
    (Scancode::W, Joypad::R),
    (Scancode::_1, Joypad::L2),
    (Scancode::_2, Joypad::R2),
    (Scancode::Up, Joypad::UP),
    (Scancode::Down, Joypad::DOWN),
    (Scancode::Left, Joypad::LEFT),
    (Scancode::Right, Joypad::RIGHT),
];

/// Ordem dos bits do `Joypad` para os botões do core.
pub const BUTTON_BITS: [(u16, Button); 16] = [
    (Joypad::B, Button::B),
    (Joypad::Y, Button::Y),
    (Joypad::SELECT, Button::Select),
    (Joypad::START, Button::Start),
    (Joypad::UP, Button::Up),
    (Joypad::DOWN, Button::Down),
    (Joypad::LEFT, Button::Left),
    (Joypad::RIGHT, Button::Right),
    (Joypad::A, Button::A),
    (Joypad::X, Button::X),
    (Joypad::L, Button::L),
    (Joypad::R, Button::R),
    (Joypad::L2, Button::L2),
    (Joypad::R2, Button::R2),
    (Joypad::L3, Button::L3),
    (Joypad::R3, Button::R3),
];

/// Uma porta agora: os botões e os dois analógicos.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Port {
    pub buttons: Joypad,
    pub left: (i16, i16),
    pub right: (i16, i16),
}

impl Port {
    /// Os botões com o analógico esquerdo valendo como direcional: nas
    /// telas do sistema e nos jogos com o analógico desligado.
    pub fn with_stick(self) -> Joypad {
        let (x, y) = self.left;
        let mut bits = self.buttons.0;
        for (on, bit) in [
            (x < -STICK_DEADZONE, Joypad::LEFT),
            (x > STICK_DEADZONE, Joypad::RIGHT),
            (y < -STICK_DEADZONE, Joypad::UP),
            (y > STICK_DEADZONE, Joypad::DOWN),
        ] {
            if on {
                bits |= bit;
            }
        }
        Joypad(bits)
    }
}

struct Open {
    id: JoystickId,
    pad: Gamepad,
    analog: bool,
}

#[derive(Default)]
pub struct Pads {
    /// Uma vaga por porta: quem sai deixa a sua vazia, e o outro jogador não
    /// muda de porta no meio do jogo.
    ports: [Option<Open>; MAX_PADS],
}

impl Pads {
    /// Reabre quando um controle entra ou sai, mantendo os que já estavam
    /// abertos (abrir de novo custa dezenas de ms).
    pub fn sync(&mut self, sys: &GamepadSubsystem) {
        let Ok(ids) = sys.gamepads() else {
            return;
        };
        for p in &mut self.ports {
            if p.as_ref().is_some_and(|o| !ids.contains(&o.id)) {
                *p = None;
            }
        }
        for id in ids {
            if self.ports.iter().flatten().any(|o| o.id == id) {
                continue;
            }
            let Some(port) = self.ports.iter().position(Option::is_none) else {
                break;
            };
            if let Ok(pad) = sys.open(id) {
                let analog = pad.has_axis(Axis::LeftX) && pad.has_axis(Axis::RightX);
                let kind = if analog { "com analógico" } else { "sem analógico" };
                log::info!("controle {}: {} ({kind})", port + 1, pad.name().unwrap_or_default());
                self.ports[port] = Some(Open { id, pad, analog });
            }
        }
    }

    /// O que está em cada porta: `Some(true)` tem analógico.
    pub fn kinds(&self) -> [Option<bool>; MAX_PADS] {
        std::array::from_fn(|i| self.ports[i].as_ref().map(|o| o.analog))
    }

    /// O controle que o jogo enxerga em cada porta. A 1 nunca fica vazia: o
    /// teclado também joga.
    pub fn for_game(&self, analog_on: bool) -> [PadKind; MAX_PADS] {
        std::array::from_fn(|i| match &self.ports[i] {
            Some(o) if o.analog && analog_on => PadKind::DualShock,
            Some(_) => PadKind::Digital,
            None if i == 0 => PadKind::Digital,
            None => PadKind::None,
        })
    }

    /// O estado de cada porta. A 1 soma o teclado.
    pub fn read(&self, kb: &KeyboardState) -> [Port; MAX_PADS] {
        let mut out = [Port::default(); MAX_PADS];
        for (port, o) in out.iter_mut().zip(&self.ports) {
            if let Some(o) = o {
                *port = read_pad(o);
            }
        }
        for (sc, bit) in KEY_MAP {
            if kb.is_scancode_pressed(sc) {
                out[0].buttons.0 |= bit;
            }
        }
        out
    }

    /// Os motores do controle de `port`, por um instante (quem chama repete
    /// enquanto o jogo quiser).
    pub fn rumble(&mut self, port: usize, (strong, weak): (u16, u16), ms: u32) {
        if let Some(o) = self.ports.get_mut(port).and_then(Option::as_mut) {
            // Um controle sem motor recusa; não há o que fazer.
            let _ = o.pad.set_rumble(strong, weak, ms);
        }
    }
}

fn read_pad(o: &Open) -> Port {
    let pad = &o.pad;
    let mut bits = 0;
    for (btn, bit) in PAD_MAP {
        if pad.button(btn) {
            bits |= bit;
        }
    }
    for (axis, bit) in [(Axis::TriggerLeft, Joypad::L2), (Axis::TriggerRight, Joypad::R2)] {
        if pad.axis(axis) > TRIGGER_ON {
            bits |= bit;
        }
    }
    let stick = |x, y| (pad.axis(x), pad.axis(y));
    Port { buttons: Joypad(bits), left: stick(Axis::LeftX, Axis::LeftY), right: stick(Axis::RightX, Axis::RightY) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stick_walks_only_past_the_dead_zone() {
        let p = Port { buttons: Joypad(Joypad::CROSS), left: (20_000, -9_000), right: (0, 0) };
        assert_eq!(p.with_stick().0, Joypad::CROSS | Joypad::RIGHT);
        assert_eq!(p.buttons.0, Joypad::CROSS);
    }

    #[test]
    fn every_playstation_button_reaches_the_core() {
        let all = BUTTON_BITS.iter().fold(0, |a, (bit, _)| a | bit);
        assert_eq!(all, u16::MAX);
    }
}
