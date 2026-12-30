//! As telas que existem tanto na lista quanto no menu de dentro do jogo:
//! screenshots e manual; e as duas que só o jogo tem: estados e troca de
//! disco. Cada uma guarda a própria seleção; quem a abriu decide o que fazer
//! com o que ela devolve.

use std::path::{Path, PathBuf};

use polystnx_domain::{Joypad, Slots};
use sdl3::pixels::Color;

use crate::paint::{pal, Align, Async, Painter, H, W};
use crate::ui::{self, Key};

/// As setas que acabaram de ser apertadas, como passos (x, y).
fn arrows(pressed: Joypad) -> (isize, isize) {
    let on = |bit| pressed.held(bit) as isize;
    (on(Joypad::RIGHT) - on(Joypad::LEFT), on(Joypad::DOWN) - on(Joypad::UP))
}

fn turn(i: usize, d: isize, n: usize) -> usize {
    (i as isize + d).rem_euclid(n.max(1) as isize) as usize
}

/// O que a tela pede a quem a abriu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    Back,
    /// Tirar um screenshot (ou salvar o estado) neste espaço.
    Write(usize),
    /// Carregar este estado.
    Load(usize),
}

/// A segunda vez que o botão é apertado confirma.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sure {
    Erase,
    Replace,
}

/// Os 8 screenshots de um jogo. `live`: aberta com o jogo rodando, dá para
/// tirar e substituir.
#[derive(Debug, Clone, PartialEq)]
pub struct Shots {
    slots: Slots,
    title: String,
    live: bool,
    list: Vec<Option<String>>,
    sel: usize,
    open: bool,
    sure: Option<Sure>,
    /// Um espaço cuja imagem mudou: as texturas dela saem do cache.
    pub stale: bool,
}

impl Shots {
    pub fn new(slots: Slots, title: &str, live: bool) -> Shots {
        let list = slots.list();
        // No jogo, no primeiro vazio; na lista, no primeiro que existe.
        let sel = list.iter().position(|s| s.is_some() != live).unwrap_or(0);
        Shots { slots, title: title.into(), live, list, sel, open: false, sure: None, stale: false }
    }

    pub fn dir(&self) -> &Path {
        self.slots.dir()
    }

    /// Um screenshot novo foi gravado.
    pub fn refresh(&mut self) {
        self.list = self.slots.list();
        self.stale = true;
    }

    pub fn update(&mut self, pressed: Joypad) -> Option<Out> {
        let (dx, dy) = arrows(pressed);
        let full = self.list[self.sel].is_some();
        let sure = self.sure.take();
        if dx != 0 || dy != 0 {
            let n = self.list.len();
            if self.open {
                loop {
                    self.sel = turn(self.sel, if dx != 0 { dx } else { dy }, n);
                    if self.list[self.sel].is_some() {
                        break;
                    }
                }
            } else {
                self.sel = turn(self.sel, dx + 4 * dy, n);
            }
        } else if pressed.held(Joypad::CIRCLE) {
            if !self.open {
                return Some(Out::Back);
            }
            self.open = false;
        } else if pressed.held(Joypad::SQUARE) && full {
            if sure != Some(Sure::Erase) {
                self.sure = Some(Sure::Erase);
                return None;
            }
            if let Err(e) = self.slots.erase(self.sel) {
                log::warn!("screenshot {}: {e}", self.sel + 1);
            }
            self.list = self.slots.list();
            self.open = false;
            self.stale = true;
        } else if pressed.held(Joypad::TRIANGLE) && self.live && full && !self.open {
            if sure != Some(Sure::Replace) {
                self.sure = Some(Sure::Replace);
                return None;
            }
            return Some(Out::Write(self.sel));
        } else if pressed.held(Joypad::CROSS) && !self.open {
            if full {
                self.open = true;
            } else if self.live {
                return Some(Out::Write(self.sel));
            }
        } else {
            self.sure = sure.filter(|_| pressed.0 == 0);
        }
        None
    }

    pub fn draw(&self, p: &mut Painter) {
        let warning = match self.sure {
            Some(Sure::Erase) => "Aperte □ de novo para apagar este screenshot.",
            Some(Sure::Replace) => "Aperte △ de novo para substituir pelo momento atual do jogo.",
            None => "",
        };
        let here = &self.list[self.sel];
        if let (true, Some(when)) = (self.open, here) {
            p.fill(0.0, 0.0, W, H, pal::BLACK);
            ui::shot(p, &self.slots.image(self.sel), 200.0, 0.0, ui::SHOT_BIG);
            ui::hints(p, &[(Key::Q, "apagar"), (Key::O, "voltar")], 200.0, 676.0);
            let line = format!("{when} · espaço {} de {}", self.sel + 1, self.list.len());
            let (text, c) = if warning.is_empty() { (line.as_str(), pal::GREY) } else { (warning, pal::RED) };
            p.text(text, 18.0, W - 200.0, 678.0, c, Align::Right);
            return;
        }
        p.fill(0.0, 0.0, W, H, pal::BG);
        let w = p.text("Screenshots", 30.0, 78.0, 28.0, pal::LIGHT, Align::Left);
        p.text_fit(&self.title, 20.0, 78.0 + w + 14.0, 38.0, 560.0, pal::GREY, Align::Left);
        let n = self.list.iter().flatten().count();
        p.text(&format!("{n} de {} · na rede, em screenshots/", self.list.len()), 18.0, W - 78.0, 36.0, pal::GREY, Align::Right);
        for (i, slot) in self.list.iter().enumerate() {
            let (x, y) = (68.0 + (i % 4) as f32 * 290.0, 82.0 + (i / 4) as f32 * 262.0);
            let image = self.slots.image(i);
            let (label, c) = match slot {
                Some(when) => (when.clone(), pal::LIGHT),
                None if self.live => ("Tirar aqui".into(), pal::GREEN),
                None => (format!("Espaço {}", i + 1), pal::GREY),
            };
            let empty = if self.live { "+" } else { "vazio" };
            ui::card(p, i == self.sel, x, y, slot.as_ref().map(|_| image.as_path()), empty, &label, c);
        }
        if !warning.is_empty() {
            p.text(warning, 19.0, 78.0, 614.0, pal::RED, Align::Left);
        } else if !self.live && n == 0 {
            p.text(
                "Para tirar um, aperte L2 + R2 + SELECT durante o jogo e escolha Screenshots.",
                19.0,
                78.0,
                614.0,
                pal::GREY,
                Align::Left,
            );
        }
        let mut h = Vec::new();
        if here.is_some() {
            h.push((Key::Q, "apagar"));
            if self.live {
                h.push((Key::T, "substituir"));
            }
            h.push((Key::X, "abrir"));
        } else if self.live {
            h.push((Key::X, "tirar screenshot"));
        }
        h.push((Key::O, "voltar"));
        ui::hints(p, &h, 78.0, 660.0);
    }
}

/// Os 4 estados de um jogo, para salvar ou para carregar.
#[derive(Debug, Clone, PartialEq)]
pub struct States {
    slots: Slots,
    title: String,
    save: bool,
    list: Vec<Option<String>>,
    sel: usize,
    sure: Option<Sure>,
}

impl States {
    pub fn new(slots: Slots, title: &str, save: bool) -> States {
        let list = slots.list();
        let sel = list.iter().position(|s| s.is_some() != save).unwrap_or(0);
        States { slots, title: title.into(), save, list, sel, sure: None }
    }

    pub fn update(&mut self, pressed: Joypad) -> Option<Out> {
        let (dx, dy) = arrows(pressed);
        let full = self.list[self.sel].is_some();
        let sure = self.sure.take();
        if dx + dy != 0 {
            self.sel = turn(self.sel, dx + dy, self.list.len());
        } else if pressed.held(Joypad::CIRCLE) {
            return Some(Out::Back);
        } else if pressed.held(Joypad::SQUARE) && full {
            if sure != Some(Sure::Erase) {
                self.sure = Some(Sure::Erase);
                return None;
            }
            if let Err(e) = self.slots.erase(self.sel) {
                log::warn!("estado {}: {e}", self.sel + 1);
            }
            self.list = self.slots.list();
        } else if pressed.held(Joypad::CROSS) {
            if !self.save {
                return full.then_some(Out::Load(self.sel));
            }
            if full && sure != Some(Sure::Replace) {
                self.sure = Some(Sure::Replace);
                return None;
            }
            return Some(Out::Write(self.sel));
        } else {
            self.sure = sure.filter(|_| pressed.0 == 0);
        }
        None
    }

    pub fn draw(&self, p: &mut Painter) {
        p.fill(0.0, 0.0, W, H, pal::BG);
        let title = if self.save { "Salvar estado" } else { "Carregar estado" };
        p.text(title, 34.0, W / 2.0, 80.0, pal::LIGHT, Align::Center);
        p.text_fit(&format!("{} · o jogo está em pausa", self.title), 20.0, W / 2.0, 130.0, 1100.0, pal::GREY, Align::Center);
        for (i, slot) in self.list.iter().enumerate() {
            let image = self.slots.image(i);
            let empty = format!("Espaço {}", i + 1);
            let (label, c) = slot.as_deref().map_or((empty.as_str(), pal::GREY), |w| (w, pal::LIGHT));
            let x = 68.0 + i as f32 * 290.0;
            ui::card(p, i == self.sel, x, 206.0, slot.as_ref().map(|_| image.as_path()), "vazio", label, c);
        }
        let full = self.list[self.sel].is_some();
        let msg = match (self.sure, self.save, full) {
            (Some(Sure::Erase), ..) => "Aperte □ de novo para apagar este estado.",
            (Some(Sure::Replace), ..) => "Este espaço já tem um estado. Aperte ✕ de novo para substituir pelo atual.",
            (None, true, _) => "O memory card continua funcionando igual. O estado é uma cópia do momento exato.",
            (None, false, true) => "O jogo volta para este momento. O que veio depois se perde, se você não salvou.",
            (None, false, false) => "Este espaço está vazio.",
        };
        p.text(msg, 20.0, W / 2.0, 500.0, if self.sure.is_some() { pal::RED } else { pal::GREY }, Align::Center);
        let mut h = Vec::new();
        if full {
            h.push((Key::Q, "apagar"));
        }
        if self.save || full {
            h.push((Key::X, if !self.save { "carregar" } else if full { "substituir" } else { "salvar aqui" }));
        }
        h.push((Key::O, "voltar"));
        ui::hints(p, &h, 78.0, 620.0);
        let dir = self.slots.dir().file_name().and_then(|n| n.to_str()).unwrap_or("");
        p.text_fit(&format!("states/{dir}"), 18.0, W - 78.0, 624.0, 560.0, pal::GREY, Align::Right);
    }
}

/// O manual: duas páginas por vez, ou uma ampliada que rola.
#[derive(Debug, Clone, PartialEq)]
pub struct Manual {
    pages: Vec<PathBuf>,
    /// As páginas já são folhas abertas (deitadas): uma por vez.
    wide: bool,
    /// A página da direita da folha aberta, ou a única (a partir de 0).
    page: usize,
    zoom: bool,
    roll: f32,
}

const ZOOM: (f32, f32) = (crate::pdf::PAGE_W as f32, 4000.0);
const VIEW_H: f32 = 640.0;

impl Manual {
    /// `None`: o manual não abre.
    pub fn open(manual: &[PathBuf]) -> Option<Manual> {
        let pages = crate::pdf::pages(manual, &crate::thumbs::manual_dir());
        let probe = pages.get(1).or(pages.first())?;
        let wide = crate::thumbs::dimensions(probe).is_some_and(|(w, h)| w as f32 > h as f32 * 1.3);
        Some(Manual { pages, wide, page: 0, zoom: false, roll: 0.0 })
    }

    /// As páginas na tela (o índice da esquerda e o da direita).
    fn spread(&self) -> (Option<usize>, Option<usize>) {
        if self.wide || self.zoom {
            return (Some(self.page), None);
        }
        // 1 sozinha à direita, depois 2-3, 4-5…
        let left = self.page.div_ceil(2) * 2;
        (left.checked_sub(1), Some(left).filter(|i| *i < self.pages.len()))
    }

    /// `true`: voltar.
    pub fn update(&mut self, pressed: Joypad, held: Joypad, dt: f32) -> bool {
        if pressed.held(Joypad::CIRCLE) {
            return true;
        }
        if pressed.held(Joypad::CROSS) {
            // Amplia a da esquerda da folha (a primeira a ler).
            if !self.zoom {
                self.page = self.spread().0.unwrap_or(0);
            }
            self.zoom = !self.zoom;
            self.roll = 0.0;
        }
        let fwd = pressed.held(Joypad::RIGHT) || pressed.held(Joypad::R);
        let back = pressed.held(Joypad::LEFT) || pressed.held(Joypad::L);
        let last = self.pages.len() - 1;
        if fwd || back {
            let step = if self.zoom || self.wide { 1 } else { 2 };
            if fwd {
                // A última folha pode ser só a página da esquerda.
                let next = if step == 2 { self.page.div_ceil(2) * 2 + 1 } else { self.page + 1 };
                if next <= last {
                    self.page = next;
                    self.roll = 0.0;
                }
            } else {
                self.page = self.page.saturating_sub(step);
                self.roll = 0.0;
            }
        }
        if self.zoom {
            // Segurar rola sem parar.
            let dir = held.held(Joypad::DOWN) as i32 - held.held(Joypad::UP) as i32;
            self.roll = (self.roll + dir as f32 * 700.0 * dt.min(0.1)).max(0.0);
        }
        false
    }

    pub fn draw(&mut self, p: &mut Painter) {
        p.fill(0.0, 0.0, W, H, pal::BLACK);
        let n = self.pages.len();
        let wait = |p: &mut Painter, x: f32| p.mid("abrindo…", 20.0, x, VIEW_H / 2.0, pal::DARK, Align::Center);
        let where_ = if self.zoom {
            let page = self.pages[self.page].clone();
            match p.probe_image(&page, ZOOM.0, ZOOM.1) {
                Async::Ready(_, _, h) => {
                    self.roll = self.roll.min((h as f32 - VIEW_H).max(0.0));
                    p.clip(Some((0.0, 0.0, W, VIEW_H)));
                    let size = p.image_at(&page, ZOOM, W / 2.0 - ZOOM.0 / 2.0, -self.roll, pal::WHITE);
                    // Mais estreita que o zoom: no meio.
                    debug_assert!(size.is_some());
                    p.clip(None);
                }
                Async::Loading => {
                    wait(p, W / 2.0);
                }
                Async::Missing => {
                    p.mid("esta página não abre", 20.0, W / 2.0, VIEW_H / 2.0, pal::DARK, Align::Center);
                }
            }
            (self.page + 1).to_string()
        } else {
            let (l, r) = self.spread();
            let side = if self.wide { 1140.0 } else { 570.0 };
            for (i, right) in [(l, false), (r, true)] {
                let Some(i) = i else { continue };
                let path = self.pages[i].clone();
                let max = (side, 600.0);
                match p.probe_image(&path, max.0, max.1) {
                    Async::Ready(_, w, h) => {
                        // As duas encostadas no meio, como o livreto aberto.
                        let x = if self.wide { (W - w as f32) / 2.0 } else if right { W / 2.0 } else { W / 2.0 - w as f32 };
                        p.image_at(&path, max, x, (VIEW_H - h as f32) / 2.0, pal::WHITE);
                    }
                    Async::Loading => {
                        wait(p, if self.wide { W / 2.0 } else if right { 925.0 } else { 355.0 });
                    }
                    Async::Missing => {}
                }
            }
            // As próximas já vão abrindo.
            for i in [r.or(l).map_or(0, |i| i + 1), r.or(l).map_or(0, |i| i + 2)] {
                if let Some(path) = self.pages.get(i).cloned() {
                    p.prefetch_image(&path, side, 600.0);
                }
            }
            match (l, r) {
                (Some(a), Some(b)) => format!("{}-{}", a + 1, b + 1),
                (Some(a), None) | (None, Some(a)) => (a + 1).to_string(),
                _ => String::new(),
            }
        };
        p.fill(0.0, VIEW_H, W, H - VIEW_H, pal::BG);
        ui::hints(p, &[(Key::X, if self.zoom { "reduzir" } else { "aumentar" }), (Key::O, "voltar")], 70.0, 666.0);
        let scroll = if self.zoom { "cima e baixo rolam · " } else { "" };
        p.text(&format!("{scroll}esquerda e direita viram · página {where_} de {n}"), 18.0, W - 70.0, 668.0, pal::GREY, Align::Right);
    }
}

/// Trocar o disco com o jogo em pausa.
#[derive(Debug, Clone, PartialEq)]
pub struct Discs {
    pub count: usize,
    /// O que está no console.
    pub current: usize,
    sel: usize,
}

impl Discs {
    pub fn new(count: usize, current: usize) -> Discs {
        // O mais provável é querer o próximo.
        Discs { count, current, sel: turn(current, 1, count) }
    }

    /// O disco escolhido, ou `Err` para voltar sem trocar.
    pub fn update(&mut self, pressed: Joypad) -> Option<Result<usize, ()>> {
        let (dx, dy) = arrows(pressed);
        self.sel = turn(self.sel, dx + dy, self.count);
        if pressed.held(Joypad::CROSS) {
            return Some(if self.sel == self.current { Err(()) } else { Ok(self.sel) });
        }
        pressed.held(Joypad::CIRCLE).then_some(Err(()))
    }

    pub fn draw(&self, p: &mut Painter, title: &str, disc: Option<&Path>) {
        p.fill(0.0, 0.0, W, H, pal::BG);
        p.text("Trocar o disco", 34.0, W / 2.0, 86.0, pal::LIGHT, Align::Center);
        p.text_fit(&format!("{title} · o jogo está em pausa"), 20.0, W / 2.0, 136.0, 1100.0, pal::GREY, Align::Center);
        // Cabem 4; com mais, a fileira anda com a seleção.
        let shown = self.count.min(4);
        let first = self.sel.saturating_sub(shown - 1);
        let x0 = W / 2.0 - (shown as f32 * 310.0 - 30.0) / 2.0;
        for k in 0..shown {
            let i = first + k;
            let x = x0 + k as f32 * 310.0;
            if i == self.sel {
                p.fill(x, 206.0, 280.0, 330.0, pal::SEL);
                p.fill(x, 532.0, 280.0, 4.0, pal::BLUE);
            }
            ui::cd(p, disc, title, x + 140.0, 340.0, ui::DISC_SWAP, 0.0);
            p.text(&format!("Disco {}", i + 1), 22.0, x + 140.0, 468.0, pal::LIGHT, Align::Center);
            if i == self.current {
                p.text("no console", 16.0, x + 140.0, 498.0, pal::GREEN, Align::Center);
            }
        }
        ui::hints_centered(p, &[(Key::X, "colocar este"), (Key::O, "continuar")], 620.0);
    }
}

/// O fundo escurecido das caixas por cima do jogo.
pub fn shade(p: &mut Painter) {
    p.fill(0.0, 0.0, W, H, Color::RGBA(0, 0, 0, 153));
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Joypad = Joypad(0);
    fn b(bit: u16) -> Joypad {
        Joypad(bit)
    }

    fn root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("polystnx-views-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn shots_need_a_second_press_to_replace_or_erase() {
        let dir = root("shots");
        let slots = Slots::shots(&dir, Path::new("/r/J.chd"));
        slots.write(0, "hoje", b"x", None).unwrap();
        let mut v = Shots::new(slots.clone(), "J", true);
        assert_eq!(v.sel, 1, "abre no primeiro vazio");
        assert_eq!(v.update(b(Joypad::CROSS)), Some(Out::Write(1)));
        v.update(b(Joypad::LEFT));
        assert_eq!(v.update(b(Joypad::TRIANGLE)), None);
        assert_eq!(v.update(NONE), None);
        assert_eq!(v.update(b(Joypad::TRIANGLE)), Some(Out::Write(0)));
        // Andar cancela a pergunta.
        v.update(b(Joypad::SQUARE));
        v.update(b(Joypad::RIGHT));
        v.update(b(Joypad::LEFT));
        v.update(b(Joypad::SQUARE));
        assert!(slots.list()[0].is_some());
        v.update(b(Joypad::SQUARE));
        assert!(slots.list()[0].is_none());

        // Da lista: só ver.
        let mut v = Shots::new(slots, "J", false);
        assert_eq!(v.update(b(Joypad::CROSS)), None);
        assert_eq!(v.update(b(Joypad::TRIANGLE)), None);
        assert_eq!(v.update(b(Joypad::CIRCLE)), Some(Out::Back));
    }

    #[test]
    fn states_load_only_what_exists_and_confirm_overwrites() {
        let dir = root("states");
        let slots = Slots::states(&dir, Path::new("/r/J.chd"));
        let mut load = States::new(slots.clone(), "J", false);
        assert_eq!(load.update(b(Joypad::CROSS)), None);
        slots.write(2, "hoje", b"x", Some(b"s")).unwrap();
        let mut load = States::new(slots.clone(), "J", false);
        assert_eq!(load.update(b(Joypad::CROSS)), Some(Out::Load(2)));
        let mut save = States::new(slots.clone(), "J", true);
        assert_eq!(save.update(b(Joypad::CROSS)), Some(Out::Write(0)));
        save.update(b(Joypad::RIGHT));
        save.update(b(Joypad::RIGHT));
        assert_eq!(save.update(b(Joypad::CROSS)), None);
        assert_eq!(save.update(b(Joypad::CROSS)), Some(Out::Write(2)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn manual_opens_like_a_booklet() {
        let pages: Vec<PathBuf> = (1..=6).map(|n| format!("/m/{n}.jpg").into()).collect();
        let mut m = Manual { pages, wide: false, page: 0, zoom: false, roll: 0.0 };
        let mut seen = vec![m.spread()];
        for _ in 0..4 {
            m.update(b(Joypad::RIGHT), NONE, 0.0);
            seen.push(m.spread());
        }
        let end = (Some(5), None);
        assert_eq!(seen, [(None, Some(0)), (Some(1), Some(2)), (Some(3), Some(4)), end, end]);
        m.update(b(Joypad::LEFT), NONE, 0.0);
        assert_eq!(m.spread(), (Some(3), Some(4)));
        // Aumentar mostra a da esquerda; reduzir volta para a mesma folha.
        m.update(b(Joypad::CROSS), NONE, 0.0);
        assert_eq!(m.spread(), (Some(3), None));
        m.update(b(Joypad::CROSS), NONE, 0.0);
        assert_eq!(m.spread(), (Some(3), Some(4)));
        assert!(m.update(b(Joypad::CIRCLE), NONE, 0.0));
    }

    #[test]
    fn disc_swap_starts_on_the_next_and_ignores_the_same() {
        let mut d = Discs::new(3, 2);
        assert_eq!(d.update(b(Joypad::CROSS)), Some(Ok(0)));
        assert_eq!(d.update(b(Joypad::LEFT)), None);
        assert_eq!(d.update(b(Joypad::CROSS)), Some(Err(())));
    }
}
