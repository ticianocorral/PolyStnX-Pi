//! Os elementos que as telas do sistema e as de dentro do jogo dividem: a
//! marca, os botões do controle, o console com o CD, as grades de imagens.
//! Medidas de 1280×720, as do mock aprovado (`docs/mock/telas.html`).

use std::path::{Path, PathBuf};

use polystnx_domain::{art_path, manual::find_manual, Art as Kind, InfosData};
use sdl3::pixels::Color;

use crate::paint::{icons, pal, Align, Art, Async, Painter, H, W};

/// A capa na lista, a contracapa, o CD em cada tela e a logo do painel.
pub const COVER: (f32, f32) = (440.0, 395.0);
pub const BACK: (f32, f32) = (574.0, 395.0);
pub const DISC_LIST: f32 = 362.0;
pub const DISC_HISTORY: f32 = 440.0;
pub const DISC_SWAP: f32 = 220.0;
/// A caixa do jogo, de onde o CD sai.
pub const BOX: (f32, f32) = (400.0, 360.0);
/// O console das telas do disco entrando e saindo, e o do painel do jogo.
pub const GO_W: f32 = 560.0;
pub const PANEL_W: f32 = 284.0;
pub const LOGO: (f32, f32) = (190.0, 80.0);
/// A miniatura de um estado ou de um screenshot, e o screenshot aberto.
pub const SHOT: (f32, f32) = (256.0, 192.0);
pub const SHOT_BIG: (f32, f32) = (880.0, 660.0);

/// O lado do CD num console de `w` de largura.
pub fn disc_of(w: f32) -> f32 {
    170.0 * w / 320.0
}

/// A arte de um jogo, procurada uma vez.
#[derive(Debug, Clone, Default)]
pub struct GameArt {
    pub cover: Option<PathBuf>,
    pub back: Option<PathBuf>,
    pub disc: Option<PathBuf>,
    pub logo: Option<PathBuf>,
    pub manual: Option<Vec<PathBuf>>,
}

impl GameArt {
    pub fn of(media: &Path, game: &Path) -> GameArt {
        GameArt {
            cover: art_path(media, game, Kind::Cover),
            back: art_path(media, game, Kind::Back),
            disc: art_path(media, game, Kind::Disc),
            logo: art_path(media, game, Kind::Logo),
            manual: find_manual(media, game),
        }
    }
}

type Thumb = (PathBuf, (u32, u32));

/// As miniaturas que as telas pedem para `games`, nos tamanhos em que
/// pedem: primeiro a capa e o CD da lista de todos (é o que rola), depois o
/// resto. `scale`: a escala do painel do jogo (1,5 em 1080p).
pub fn art_jobs(media: &Path, games: &[PathBuf], scale: f32) -> Vec<Thumb> {
    let size = |(w, h): (f32, f32)| (w as u32, h as u32);
    let square = |d: f32| (d as u32, d as u32);
    let mut out = Vec::new();
    let mut rest = Vec::new();
    for game in games {
        let art = GameArt::of(media, game);
        if let Some(c) = &art.cover {
            out.push((c.clone(), size(COVER)));
            rest.push((c.clone(), size(BOX)));
        }
        if let Some(d) = &art.disc {
            // O maior sai primeiro; os outros são feitos dele (`thumbs::BIG`).
            out.push((d.clone(), square(DISC_HISTORY)));
            out.push((d.clone(), square(DISC_LIST)));
            rest.push((d.clone(), square(disc_of(GO_W))));
            rest.push((d.clone(), square(disc_of(PANEL_W) * scale)));
        }
        if let Some(l) = &art.logo {
            rest.push((l.clone(), size((LOGO.0 * scale, LOGO.1 * scale))));
        }
        if let Some(b) = &art.back {
            rest.push((b.clone(), size(BACK)));
        }
    }
    out.append(&mut rest);
    out
}

pub fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Quebra `text` em linhas de até `max_w` px (no máximo `max`; a última
/// leva reticências se sobrar).
pub fn wrap(p: &Painter, text: &str, px: f32, max_w: f32, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let try_line = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if p.assets.measure(&try_line, px) <= max_w || cur.is_empty() {
            cur = try_line;
        } else {
            lines.push(std::mem::replace(&mut cur, word.to_string()));
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max {
        lines.truncate(max);
        if let Some(last) = lines.last_mut() {
            while !last.is_empty() && p.assets.measure(&format!("{last}…"), px) > max_w {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

/// Como `wrap`, com as linhas de tamanho parecido (o título no painel).
pub fn wrap_balanced(p: &Painter, text: &str, px: f32, max_w: f32, max: usize) -> Vec<String> {
    let base = wrap(p, text, px, max_w, max);
    let mut w = p.assets.measure(text, px) / base.len().max(1) as f32;
    while base.len() > 1 && w < max_w {
        let l = wrap(p, text, px, w, max + 1);
        if l.len() <= base.len() && !l.iter().any(|s| s.ends_with('…')) {
            return l;
        }
        w += 8.0;
    }
    base
}

// --- a marca ---------------------------------------------------------------

/// O P, o nome e "Pi", com `h` de altura; `x` é o canto esquerdo (ou o meio,
/// com `centered`). `ink`: escura, sobre o plástico.
pub fn brand(p: &mut Painter, x: f32, y: f32, h: f32, ink: bool, centered: bool) {
    let (pw, gap, th) = (h * 330.0 / 386.0, h * 0.16, h * 0.62);
    let tw = th * 272.0 / 79.0;
    let x = if centered { x - (pw + tw + 2.0 * gap + h * 0.48) / 2.0 } else { x };
    p.art(icons::P, x, y, pw, h, pal::WHITE, 0.0);
    tag(p, x + pw + gap, y + h / 2.0, th, h * 0.6, gap, h * 0.05, ink);
}

/// O nome e "Pi" ao lado, com o meio em `cy`. `lift`: quanto o "Pi" sobe.
#[allow(clippy::too_many_arguments)]
fn tag(p: &mut Painter, x: f32, cy: f32, h: f32, font: f32, gap: f32, lift: f32, ink: bool) {
    let (name, pi) = if ink { (Color::RGB(36, 36, 36), pal::PLASTIC_INK) } else { (pal::WHITE, pal::WHITE) };
    let w = h * 272.0 / 79.0;
    p.art(icons::TAG, x, cy - h / 2.0, w, h, name, 0.0);
    // O PNG do "Pi" tem 220×170 para uma letra de 128, com 10 de margem.
    let k = font / 128.0;
    p.art(icons::PI, x + w + gap - 10.0 * k, cy - lift - 85.0 * k, 220.0 * k, 170.0 * k, pi, 0.0);
}

/// A marca grande do boot: o P em cima, o nome embaixo.
pub fn brand_tall(p: &mut Painter) {
    let h = 190.0;
    let pw = h * 330.0 / 386.0;
    p.art(icons::P, W / 2.0 - pw / 2.0, 110.0, pw, h, pal::WHITE, 0.0);
    let (th, font, gap) = (66.0, 64.0, 16.0);
    let total = th * 272.0 / 79.0 + gap + 0.75 * font;
    tag(p, W / 2.0 - total / 2.0, 318.0 + th / 2.0, th, font, gap, 5.0, false);
}

// --- os botões -------------------------------------------------------------

/// Um botão do controle numa dica.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key {
    X,
    O,
    T,
    Q,
    /// SELECT, START, L2, R2: escrito numa pastilha.
    Named(&'static str),
}

fn key_width(p: &Painter, k: Key) -> f32 {
    match k {
        Key::Named(n) => p.assets.measure(n, 13.0) + 32.0,
        _ => 28.0,
    }
}

fn key(p: &mut Painter, k: Key, x: f32, y: f32) {
    let art = match k {
        Key::X => icons::CROSS,
        Key::O => icons::CIRCLE,
        Key::T => icons::TRIANGLE,
        Key::Q => icons::SQUARE,
        Key::Named(n) => {
            let w = key_width(p, k);
            pill_shape(p, x, y + 3.0, w, 22.0, pal::SOFT);
            p.mid(n, 13.0, x + w / 2.0, y + 14.0, pal::INK, Align::Center);
            return;
        }
    };
    p.art(art, x, y, 28.0, 28.0, pal::WHITE, 0.0);
}

/// Uma dica: o botão e o que ele faz. Devolve a largura.
pub fn hint(p: &mut Painter, k: Key, text: &str, x: f32, y: f32) -> f32 {
    let w = key_width(p, k) + 10.0;
    key(p, k, x, y);
    w + p.mid(text, 20.0, x + w, y + 14.0, pal::GREY, Align::Left)
}

/// A dica com o texto à esquerda do botão (o □, no lado esquerdo do
/// losango); `right` é onde o botão termina.
pub fn hint_left(p: &mut Painter, k: Key, text: &str, right: f32, y: f32) {
    key(p, k, right - 28.0, y);
    p.mid(text, 20.0, right - 38.0, y + 14.0, pal::GREY, Align::Right);
}

pub fn hints(p: &mut Painter, items: &[(Key, &str)], x: f32, y: f32) {
    let mut x = x;
    for (k, text) in items {
        x += hint(p, *k, text, x, y) + 32.0;
    }
}

pub fn hints_centered(p: &mut Painter, items: &[(Key, &str)], y: f32) {
    let w: f32 = items.iter().map(|(k, t)| key_width(p, *k) + 10.0 + p.assets.measure(t, 20.0) + 32.0).sum();
    hints(p, items, (W - w + 32.0) / 2.0, y);
}

// --- formas ----------------------------------------------------------------

fn pill_shape(p: &mut Painter, x: f32, y: f32, w: f32, h: f32, c: Color) {
    let r = h / 2.0;
    p.fill(x + r, y, w - h, h, c);
    p.circle(x + r, y + r, r, c);
    p.circle(x + w - r, y + r, r, c);
}

fn pill(p: &mut Painter, x: f32, y: f32, w: f32, text: &str, on: bool) {
    pill_shape(p, x, y, w, 54.0, if on { pal::BLUE } else { pal::SEL });
    p.mid(text, if w < 200.0 { 20.0 } else { 22.0 }, x + w / 2.0, y + 27.0, pal::WHITE, Align::Center);
}

/// O valor de uma opção: verde quando ligada. Devolve a largura.
pub fn chip(p: &mut Painter, text: &str, px: f32, right: f32, cy: f32, on: bool) -> f32 {
    let w = p.assets.measure(text, px) + 24.0;
    let h = p.assets.line_height(px).round() + 6.0;
    p.fill(right - w, (cy - h / 2.0).round(), w, h, if on { pal::GREEN } else { pal::DARK });
    p.mid(text, px, right - w / 2.0, cy, if on { pal::INK } else { pal::WHITE }, Align::Center);
    w
}

/// O filete azul à esquerda do nome do jogo.
pub fn rule(p: &mut Painter, x: f32, y: f32, h: f32) {
    p.fill(x, y, 4.0, h, pal::BLUE);
}

/// A caixa de pergunta no meio da tela, com o fundo escurecido.
pub fn ask(p: &mut Painter, title: &str, sub: &str, buttons: &[&str], sel: usize) {
    p.fill(0.0, 0.0, W, H, Color::RGBA(0, 0, 0, 148));
    let (x, y, w, h) = (360.0, 235.0, 560.0, 250.0);
    p.fill(x, y, w, h, pal::INK);
    p.fill(x, y, w, 4.0, pal::BLUE);
    p.text(title, 34.0, W / 2.0, y + 32.0, pal::WHITE, Align::Center);
    p.text_fit(sub, 20.0, W / 2.0, y + 86.0, w - 40.0, pal::GREY, Align::Center);
    let bw = if buttons.len() > 2 { 164.0 } else { 220.0 };
    let total = buttons.len() as f32 * (bw + 12.0) - 12.0;
    for (i, b) in buttons.iter().enumerate() {
        pill(p, W / 2.0 - total / 2.0 + i as f32 * (bw + 12.0), y + 144.0, bw, b, i == sel);
    }
}

// --- o console e o CD ------------------------------------------------------

/// O CD de um jogo com o centro em (cx, cy) e `d` de diâmetro.
pub fn cd(p: &mut Painter, art: Option<&Path>, title: &str, cx: f32, cy: f32, d: f32, angle: f64) {
    if let Some(a) = art {
        if p.spin(a, cx, cy, d, d, angle) {
            return;
        }
    }
    let r = d / 2.0;
    p.circle(cx, cy, r, Color::RGB(0x5B, 0x5F, 0x6B));
    p.circle(cx, cy, r * 0.24, Color::RGB(0x8B, 0x8E, 0x98));
    p.circle(cx, cy, r * 0.10, pal::INK);
    let px = (d * 0.052).max(7.0).round();
    if let Some(line) = wrap(p, title, px, d * 0.62, 1).first() {
        p.text_around(line, px, cx, cy, r * 0.62, angle, pal::WHITE);
    }
}

/// O console visto de cima com `w` de largura (um dos tamanhos de `body`).
/// `disc`: a arte e o nome do CD, e quanto ele girou.
pub fn console(p: &mut Painter, body: Art, x: f32, y: f32, w: f32, disc: Option<(Option<&Path>, &str, f64)>) {
    let u = w / 320.0;
    p.art(body, x, y, w, (206.0 * u).ceil(), pal::WHITE, 0.0);
    seat(p, x, y, w, disc.map_or(0.0, |d| d.2));
    if let Some((art, title, angle)) = disc {
        cd(p, art, title, x + 160.0 * u, y + 100.0 * u, disc_of(w), angle);
        lid(p, x, y, w);
    }
}

/// O pino onde o CD encaixa: gira junto.
pub fn seat(p: &mut Painter, x: f32, y: f32, w: f32, angle: f64) {
    let u = w / 320.0;
    p.art(icons::SEAT, x + 119.5 * u, y + 59.5 * u, 81.0 * u, 81.0 * u, pal::WHITE, angle);
}

/// O reflexo da tampa por cima do CD.
pub fn lid(p: &mut Painter, x: f32, y: f32, w: f32) {
    let u = w / 320.0;
    p.art(icons::LID, x + 70.0 * u, y + 10.0 * u, 180.0 * u, 180.0 * u, pal::WHITE, 0.0);
}

/// A capa dentro de `w`×`h`, ou uma caixa com o nome do jogo. Devolve onde
/// ela ficou: (x, y, w, h).
pub fn cover(p: &mut Painter, art: Option<&Path>, title: &str, x: f32, y: f32, (w, h): (f32, f32)) -> (f32, f32, f32, f32) {
    if let Some(r) = art.and_then(|a| p.image(a, x, y, w, h, 0.0)) {
        return r;
    }
    no_cover(p, title, x, y, (w, h));
    (x, y, w, h)
}

pub fn no_cover(p: &mut Painter, title: &str, x: f32, y: f32, (w, h): (f32, f32)) {
    p.fill(x, y, w, h, pal::INK);
    let px = if w < 300.0 { 20.0 } else { 28.0 };
    let lines = wrap(p, title, px, w - 2.0 * px, 4);
    let step = px * 1.25;
    let top = y + h / 2.0 - (lines.len() as f32 - 1.0) * step / 2.0;
    for (i, l) in lines.iter().enumerate() {
        p.mid(l, px, x + w / 2.0, top + i as f32 * step, pal::LIGHT, Align::Center);
    }
}

/// O caminho do CD entre a caixa e o console: 0 na caixa, 1 no console.
fn travel(t: f32) -> f32 {
    // cubic-bezier(.45, 0, .2, 1), resolvida por bisseção.
    let t = t.clamp(0.0, 1.0);
    let b = |u: f32, a: f32, c: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * a + 3.0 * (1.0 - u) * u * u * c + u * u * u;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..20 {
        let m = (lo + hi) / 2.0;
        if b(m, 0.45, 0.2) < t {
            lo = m;
        } else {
            hi = m;
        }
    }
    b(lo, 0.0, 1.0)
}

/// Quando o CD chega ao console e começa a girar.
pub const DISC_IN_S: f32 = 1.7;
/// Quando ele já voltou para a caixa.
pub const DISC_OUT_S: f32 = 2.6;

/// O CD saindo da caixa para o console (`back`: voltando), `t` segundos
/// depois de a tela abrir. `status`: embaixo do console.
pub fn draw_travel(p: &mut Painter, art: &GameArt, title: &str, sub: &str, status: &str, back: bool, t: f32) {
    let u = GO_W / 320.0;
    let (x, y) = (640.0, 130.0);
    let (cx, cy) = (x + 160.0 * u, y + 100.0 * u);
    let k = if back { 1.0 - travel((t - 0.5) / 1.1) } else { travel((t - 0.4) / 1.1) };
    let angle = if back { 0.0 } else { (t - DISC_IN_S).max(0.0) as f64 * 360.0 / 0.8 };
    console(p, if back { icons::CONSOLE_560_OFF } else { icons::CONSOLE_560_ON }, x, y, GO_W, None);
    seat(p, x, y, GO_W, angle);
    cd(p, art.disc.as_deref(), title, cx - 640.0 * (1.0 - k), cy, disc_of(GO_W), angle);
    cover(p, art.cover.as_deref(), title, 80.0, cy - BOX.1 / 2.0, BOX);
    rule(p, 80.0, 548.0, 66.0);
    p.text_fit(title, 28.0, 100.0, 548.0, 520.0, pal::WHITE, Align::Left);
    p.text_fit(sub, 19.0, 100.0, 588.0, 520.0, pal::GREY, Align::Left);
    p.text(status, 20.0, cx, 552.0, pal::GREEN, Align::Center);
}

// --- textos do jogo --------------------------------------------------------

/// "1998 · Namco", ou vazio.
pub fn year_and_publisher(i: Option<&InfosData>) -> String {
    i.map_or(String::new(), |i| [i.year.as_deref(), i.publisher.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" · "))
}

/// Minutos do HowLongToBeat: "2 h 05 min".
pub fn minutes(m: u64) -> String {
    polystnx_domain::history::duration(m * 60)
}

pub fn games_count(n: usize) -> String {
    if n == 1 {
        "1 jogo".into()
    } else {
        format!("{n} jogos")
    }
}

// --- a grade de imagens ----------------------------------------------------

/// Um cartão das grades de estados e de screenshots.
#[allow(clippy::too_many_arguments)]
pub fn card(p: &mut Painter, on: bool, x: f32, y: f32, image: Option<&Path>, empty: &str, label: &str, c: Color) {
    if on {
        p.fill(x, y, 276.0, 248.0, pal::SEL);
        p.fill(x, y + 244.0, 276.0, 4.0, pal::BLUE);
    }
    let (ix, iy) = (x + 10.0, y + 10.0);
    match image {
        Some(i) => shot(p, i, ix, iy, SHOT),
        None => {
            p.fill(ix, iy, SHOT.0, SHOT.1, pal::INK);
            p.mid(empty, 20.0, ix + SHOT.0 / 2.0, iy + SHOT.1 / 2.0, pal::GREY, Align::Center);
        }
    }
    p.text(label, 18.0, x + 138.0, y + 211.0, c, Align::Center);
}

/// Um screenshot numa caixa: aberto sem travar a tela.
pub fn shot(p: &mut Painter, image: &Path, x: f32, y: f32, (w, h): (f32, f32)) {
    p.fill(x, y, w, h, pal::SLOT);
    if let Async::Missing = p.image_async(image, x, y, w, h) {
        p.mid("sem imagem", 16.0, x + w / 2.0, y + h / 2.0, pal::DARK, Align::Center);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_disc_leaves_slowly_and_lands_on_the_console() {
        assert_eq!(travel(0.0), 0.0);
        assert!(travel(1.0) > 0.999);
        assert!(travel(0.15) < 0.08 && travel(0.7) > 0.8);
    }

    #[test]
    fn jobs_put_what_scrolls_first() {
        let root = std::env::temp_dir().join(format!("polystnx-jobs-{}", std::process::id()));
        for d in ["cover", "disc", "backcover"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
            for g in ["A", "B"] {
                std::fs::write(root.join(d).join(format!("{g}.png")), b"").unwrap();
            }
        }
        let jobs = art_jobs(&root, &["/r/A.chd".into(), "/r/B.chd".into()], 1.0);
        assert_eq!(jobs[0], (root.join("cover/A.png"), (440, 395)));
        assert_eq!(jobs[1].1, (440, 440));
        assert_eq!(jobs[5], (root.join("disc/B.png"), (362, 362)));
        assert_eq!(jobs.len(), 14);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
