//! O que abre por cima do jogo em pausa: a pergunta de sair, as opções
//! (L2 + R2 + SELECT) e as telas delas, a troca de disco e os avisos de
//! cartão tirado e de controle desconectado. Só decide e desenha; quem mexe
//! no jogo é o `player`.

use std::path::PathBuf;

use polystnx_domain::{Joypad, Slots};

use crate::paint::{pal, Align, Painter, H, W};
use crate::ui::{self, GameArt, Key};
use crate::views::{Discs, Manual, Out, Shots, States};

/// O que o jogo em pausa deve fazer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Stay,
    Resume,
    /// Fecha o jogo (confirmado).
    Exit,
    SaveState(usize),
    LoadState(usize),
    TakeShot(usize),
    SwapDisc(usize),
    /// Liga ou desliga o controle analógico neste jogo.
    Analog(bool),
}

/// O que o menu precisa saber do jogo.
pub struct About {
    pub title: String,
    pub discs: usize,
    pub disc: usize,
    pub states: Slots,
    pub shots: Slots,
    pub art: GameArt,
    /// O jogador deixou o analógico ligado neste jogo.
    pub analog_on: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum View {
    Exit(usize),
    Menu,
    States(States),
    Shots(Shots),
    Manual(Manual),
    Discs(Discs),
    /// O cartão NFC saiu do leitor: a resposta vem do leitor ou do ✕.
    CardOut,
    /// O controle da porta 1 sumiu.
    PadLost,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Resume,
    Save,
    Load,
    Shots,
    Manual,
    Disc,
    Analog,
    Exit,
}

pub struct GameMenu {
    view: View,
    /// A linha do menu de opções.
    row: usize,
    /// A tela veio do menu: ○ volta para ele, não para o jogo.
    from_menu: bool,
}

impl GameMenu {
    fn at(view: View) -> GameMenu {
        GameMenu { view, row: 0, from_menu: false }
    }

    pub fn exit() -> GameMenu {
        Self::at(View::Exit(0))
    }

    pub fn options() -> GameMenu {
        Self::at(View::Menu)
    }

    pub fn discs(a: &About) -> GameMenu {
        Self::at(View::Discs(Discs::new(a.discs, a.disc)))
    }

    pub fn card_out() -> GameMenu {
        Self::at(View::CardOut)
    }

    pub fn pad_lost() -> GameMenu {
        Self::at(View::PadLost)
    }

    pub fn is_card_out(&self) -> bool {
        self.view == View::CardOut
    }

    pub fn is_pad_lost(&self) -> bool {
        self.view == View::PadLost
    }

    /// A pasta de imagens que mudou desde a última vez (as texturas dela não
    /// valem mais).
    pub fn take_stale(&mut self) -> Option<PathBuf> {
        match &mut self.view {
            View::Shots(s) => std::mem::take(&mut s.stale).then(|| s.dir().to_path_buf()),
            _ => None,
        }
    }

    /// O screenshot pedido foi gravado.
    pub fn shot_taken(&mut self) {
        if let View::Shots(s) = &mut self.view {
            s.refresh();
        }
    }

    fn items(a: &About, analog_pad: bool) -> Vec<(Item, &'static str, String)> {
        let count = |s: &Slots| s.list().iter().flatten().count();
        let states = count(&a.states);
        let mut v = vec![
            (Item::Resume, "Continuar", String::new()),
            (Item::Save, "Salvar estado", String::new()),
            (Item::Load, "Carregar estado", if states > 0 { format!("{states} de 4") } else { "nenhum".into() }),
            (Item::Shots, "Screenshots", format!("{} de 8", count(&a.shots))),
            (Item::Manual, "Ver manual", if a.art.manual.is_some() { String::new() } else { NONE.into() }),
        ];
        if a.discs > 1 {
            v.push((Item::Disc, "Trocar disco", format!("disco {} de {}", a.disc + 1, a.discs)));
        }
        let analog = if !analog_pad { NONE } else if a.analog_on { "ligado" } else { "desligado" };
        v.push((Item::Analog, "Controle analógico", analog.into()));
        v.push((Item::Exit, "Sair do jogo", String::new()));
        v
    }

    fn exit_buttons(a: &About) -> &'static [&'static str] {
        if a.discs > 1 {
            &["Continuar", "Trocar disco", "Sair"]
        } else {
            &["Continuar", "Sair"]
        }
    }

    /// `analog_pad`: há um controle com analógico ligado.
    pub fn update(&mut self, a: &About, analog_pad: bool, pressed: Joypad, held: Joypad, dt: f32) -> Act {
        let on = |bit| pressed.held(bit);
        let step = on(Joypad::DOWN) as isize + on(Joypad::RIGHT) as isize - on(Joypad::UP) as isize - on(Joypad::LEFT) as isize;
        let turn = |i: usize, n: usize| (i as isize + step).rem_euclid(n as isize) as usize;
        // ○ numa tela: volta para o menu, ou para o jogo se veio do atalho.
        let mut back = false;
        let act = match &mut self.view {
            View::CardOut | View::PadLost => Act::Stay,
            View::Exit(sel) => {
                let buttons = Self::exit_buttons(a);
                *sel = turn(*sel, buttons.len());
                if on(Joypad::CIRCLE) {
                    Act::Resume
                } else if on(Joypad::CROSS) {
                    match buttons[*sel] {
                        "Sair" => Act::Exit,
                        "Trocar disco" => {
                            *self = Self::discs(a);
                            Act::Stay
                        }
                        _ => Act::Resume,
                    }
                } else {
                    Act::Stay
                }
            }
            View::Menu => {
                let items = Self::items(a, analog_pad);
                self.row = turn(self.row.min(items.len() - 1), items.len());
                if on(Joypad::CIRCLE) {
                    return Act::Resume;
                }
                if !on(Joypad::CROSS) {
                    return Act::Stay;
                }
                let view = match items[self.row].0 {
                    Item::Resume => return Act::Resume,
                    Item::Exit => return Act::Exit,
                    Item::Analog => return if analog_pad { Act::Analog(!a.analog_on) } else { Act::Stay },
                    Item::Save => Some(View::States(States::new(a.states.clone(), &a.title, true))),
                    Item::Load => Some(View::States(States::new(a.states.clone(), &a.title, false))),
                    Item::Shots => Some(View::Shots(Shots::new(a.shots.clone(), &a.title, true))),
                    Item::Manual => a.art.manual.as_deref().and_then(Manual::open).map(View::Manual),
                    Item::Disc => Some(View::Discs(Discs::new(a.discs, a.disc))),
                };
                if let Some(view) = view {
                    self.view = view;
                    self.from_menu = true;
                }
                Act::Stay
            }
            View::States(s) => match s.update(pressed) {
                Some(Out::Back) => {
                    back = true;
                    Act::Stay
                }
                Some(Out::Write(i)) => Act::SaveState(i),
                Some(Out::Load(i)) => Act::LoadState(i),
                None => Act::Stay,
            },
            View::Shots(s) => match s.update(pressed) {
                Some(Out::Back) => {
                    back = true;
                    Act::Stay
                }
                Some(Out::Write(i)) => Act::TakeShot(i),
                _ => Act::Stay,
            },
            View::Manual(m) => {
                back = m.update(pressed, held, dt);
                Act::Stay
            }
            View::Discs(d) => match d.update(pressed) {
                Some(Ok(i)) => Act::SwapDisc(i),
                Some(Err(())) => {
                    back = true;
                    Act::Stay
                }
                None => Act::Stay,
            },
        };
        if back {
            if !self.from_menu {
                return Act::Resume;
            }
            self.view = View::Menu;
        }
        act
    }

    pub fn draw(&mut self, p: &mut Painter, a: &About, analog_pad: bool) {
        match &mut self.view {
            View::Exit(sel) => {
                ui::ask(p, "Sair do jogo?", "O que está no memory card fica guardado.", Self::exit_buttons(a), *sel);
            }
            View::CardOut => {
                ui::ask(p, "Deseja fechar o jogo?", "Para continuar, encoste o cartão de novo.", &["Fechar"], 0);
            }
            View::PadLost => {
                ui::ask(p, "Controle desconectado", "O jogo está em pausa. Ligue o controle para continuar.", &[], 0);
            }
            View::Menu => {
                let items = Self::items(a, analog_pad);
                crate::views::shade(p);
                let h = items.len() as f32 * 52.0 + 78.0;
                let (x, y, w) = (220.0, H / 2.0 - h / 2.0, 520.0);
                p.fill(x, y, w, h, pal::INK);
                p.fill(x, y, w, 4.0, pal::BLUE);
                p.text("Opções", 26.0, x + 28.0, y + 18.0, pal::WHITE, Align::Left);
                for (i, (_, name, value)) in items.iter().enumerate() {
                    let top = y + 62.0 + i as f32 * 52.0;
                    if i == self.row {
                        p.fill(x, top, w, 48.0, pal::SEL);
                        p.fill(x, top, 4.0, 48.0, pal::BLUE);
                    }
                    let off = value == NONE;
                    p.mid(name, 23.0, x + 28.0, top + 24.0, if off { pal::DARK } else { pal::LIGHT }, Align::Left);
                    p.mid(value, 18.0, x + w - 24.0, top + 24.0, if off { pal::DARK } else { pal::GREY }, Align::Right);
                }
                ui::hints(p, &[(Key::X, "escolher"), (Key::O, "continuar")], x, H / 2.0 + h / 2.0 + 12.0);
            }
            View::States(s) => s.draw(p),
            View::Shots(s) => s.draw(p),
            View::Manual(m) => m.draw(p),
            View::Discs(d) => d.draw(p, &a.title, a.art.disc.as_deref()),
        }
    }
}

const NONE: &str = "não tem";

/// Um aviso curto embaixo do jogo. `cx`: o meio da imagem do jogo.
pub fn draw_toast(p: &mut Painter, text: &str, cx: f32) {
    let w = p.assets.measure(text, 20.0) + 52.0;
    let x = (cx - w / 2.0).clamp(0.0, W - w);
    p.fill(x, 630.0, w, 44.0, pal::INK);
    p.fill(x, 630.0, 4.0, 44.0, pal::GREEN);
    p.mid(text, 20.0, x + w / 2.0 + 2.0, 652.0, pal::LIGHT, Align::Center);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn about(discs: usize) -> About {
        let nowhere = Path::new("/nada");
        let game = Path::new("/r/J.chd");
        About {
            title: "J".into(),
            discs,
            disc: 0,
            states: Slots::states(nowhere, game),
            shots: Slots::shots(nowhere, game),
            art: GameArt::default(),
            analog_on: true,
        }
    }

    fn press(m: &mut GameMenu, a: &About, bits: &[u16]) -> Act {
        bits.iter().map(|b| m.update(a, true, Joypad(*b), Joypad(0), 0.0)).last().unwrap()
    }

    #[test]
    fn exit_starts_on_continue_and_offers_the_disc() {
        let one = about(1);
        assert_eq!(press(&mut GameMenu::exit(), &one, &[Joypad::CROSS]), Act::Resume);
        assert_eq!(press(&mut GameMenu::exit(), &one, &[Joypad::RIGHT, Joypad::CROSS]), Act::Exit);
        let two = about(2);
        let mut m = GameMenu::exit();
        assert_eq!(press(&mut m, &two, &[Joypad::RIGHT, Joypad::CROSS]), Act::Stay);
        assert_eq!(press(&mut m, &two, &[Joypad::CROSS]), Act::SwapDisc(1));
    }

    #[test]
    fn screens_from_the_menu_go_back_to_it() {
        let a = about(1);
        let mut m = GameMenu::options();
        press(&mut m, &a, &[Joypad::DOWN, Joypad::CROSS]);
        assert!(matches!(m.view, View::States(_)));
        assert_eq!(press(&mut m, &a, &[Joypad::CIRCLE]), Act::Stay);
        assert_eq!(m.view, View::Menu);
        assert_eq!(press(&mut m, &a, &[Joypad::CIRCLE]), Act::Resume);
        // A troca de disco pelo atalho volta direto para o jogo.
        assert_eq!(press(&mut GameMenu::discs(&about(2)), &about(2), &[Joypad::CIRCLE]), Act::Resume);
    }

    #[test]
    fn what_the_game_lacks_does_nothing() {
        let a = about(1);
        let mut m = GameMenu::options();
        // Ver manual, sem manual.
        assert_eq!(press(&mut m, &a, &[Joypad::DOWN, Joypad::DOWN, Joypad::DOWN, Joypad::DOWN, Joypad::CROSS]), Act::Stay);
        assert_eq!(m.view, View::Menu);
        assert_eq!(press(&mut m, &a, &[Joypad::DOWN, Joypad::CROSS]), Act::Analog(false));
        assert_eq!(m.update(&a, false, Joypad(Joypad::CROSS), Joypad(0), 0.0), Act::Stay);
    }
}
