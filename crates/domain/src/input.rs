//! Estado do controle no formato do libretro e os atalhos dentro do jogo.

/// Botões do joypad como bits, na numeração do libretro
/// (`RETRO_DEVICE_ID_JOYPAD_*`), para casar direto com os cores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Joypad(pub u16);

impl Joypad {
    pub const B: u16 = 1 << 0;
    pub const Y: u16 = 1 << 1;
    pub const SELECT: u16 = 1 << 2;
    pub const START: u16 = 1 << 3;
    pub const UP: u16 = 1 << 4;
    pub const DOWN: u16 = 1 << 5;
    pub const LEFT: u16 = 1 << 6;
    pub const RIGHT: u16 = 1 << 7;
    pub const A: u16 = 1 << 8;
    pub const X: u16 = 1 << 9;
    pub const L: u16 = 1 << 10;
    pub const R: u16 = 1 << 11;
    pub const L2: u16 = 1 << 12;
    pub const R2: u16 = 1 << 13;
    pub const L3: u16 = 1 << 14;
    pub const R3: u16 = 1 << 15;

    // Os símbolos do PlayStation, no lugar em que o libretro os põe.
    pub const CROSS: u16 = Joypad::B;
    pub const CIRCLE: u16 = Joypad::A;
    pub const SQUARE: u16 = Joypad::Y;
    pub const TRIANGLE: u16 = Joypad::X;

    pub fn held(self, mask: u16) -> bool {
        self.0 & mask == mask
    }
}

/// L + R + START + SELECT juntos: fecha o jogo e volta para a lista.
pub const EXIT_COMBO: u16 = Joypad::L | Joypad::R | Joypad::START | Joypad::SELECT;

/// L2 + R2 + SELECT: o menu de opções dentro do jogo.
pub const MENU_COMBO: u16 = Joypad::L2 | Joypad::R2 | Joypad::SELECT;
/// L + SELECT segurados: trocar o disco.
pub const DISC_COMBO: u16 = Joypad::L | Joypad::SELECT;

/// Verdadeiro quando os quatro botões do atalho estão apertados. Outros
/// botões apertados junto não atrapalham.
pub fn is_exit_combo(pad: Joypad) -> bool {
    pad.held(EXIT_COMBO)
}

/// R + SELECT segurados: reinicia o jogo (o botão RESET do console).
pub const RESET_COMBO: u16 = Joypad::R | Joypad::SELECT;
/// Quanto tempo segurar o `RESET_COMBO` e o `DISC_COMBO`.
pub const HOLD_S: f32 = 3.0;

/// Conta quanto tempo um atalho fica segurado e avisa uma vez ao chegar em
/// `HOLD_S`; só vale de novo depois de soltar. Com outro botão de ombro ou
/// START junto não conta: aí é outro atalho.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hold {
    combo: u16,
    since: Option<f32>,
    fired: bool,
}

impl Hold {
    pub fn new(combo: u16) -> Hold {
        Hold { combo, since: None, fired: false }
    }

    /// `now` em segundos. Verdadeiro no quadro em que o atalho vale.
    pub fn update(&mut self, pad: Joypad, now: f32) -> bool {
        let others = (Joypad::L | Joypad::R | Joypad::L2 | Joypad::R2 | Joypad::START) & !self.combo;
        if !pad.held(self.combo) || pad.0 & others != 0 {
            *self = Hold::new(self.combo);
            return false;
        }
        let since = *self.since.get_or_insert(now);
        if !self.fired && now - since >= HOLD_S {
            self.fired = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reset_needs_three_seconds_and_a_release() {
        let mut r = Hold::new(RESET_COMBO);
        let pad = Joypad(RESET_COMBO);
        assert!(!r.update(pad, 0.0));
        assert!(!r.update(pad, 2.9));
        assert!(r.update(pad, 3.0));
        // Uma vez só enquanto segura.
        assert!(!r.update(pad, 5.0));
        // Soltou e segurou de novo: conta do zero.
        assert!(!r.update(Joypad(0), 5.1));
        assert!(!r.update(pad, 5.2));
        assert!(r.update(pad, 8.2));
    }

    #[test]
    fn reset_ignores_the_exit_combo() {
        let mut r = Hold::new(RESET_COMBO);
        let exit = Joypad(EXIT_COMBO);
        assert!(!r.update(exit, 0.0));
        assert!(!r.update(exit, 10.0));
        let mut d = Hold::new(DISC_COMBO);
        assert!(!d.update(Joypad(MENU_COMBO | Joypad::L), 0.0));
        assert!(!d.update(Joypad(MENU_COMBO | Joypad::L), 10.0));
        assert!(!d.update(Joypad(DISC_COMBO), 11.0));
        assert!(d.update(Joypad(DISC_COMBO), 14.0));
    }

    #[test]
    fn needs_all_four() {
        assert!(is_exit_combo(Joypad(EXIT_COMBO)));
        assert!(is_exit_combo(Joypad(EXIT_COMBO | Joypad::A)));
        assert!(!is_exit_combo(Joypad(Joypad::START | Joypad::SELECT)));
        assert!(!is_exit_combo(Joypad(Joypad::L | Joypad::R | Joypad::START)));
    }
}
