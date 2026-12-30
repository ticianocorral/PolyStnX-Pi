//! Desenho das telas do sistema numa tela lógica de 1280×720 que depois
//! vai reta para a tela, sem efeito. As telas montam uma lista de comandos
//! (`Painter`): textos e imagens viram texturas antes, porque dentro do
//! alvo de renderização o canvas não cria textura nova. Depois `render`
//! executa a lista no alvo.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, Result};
use sdl3::pixels::{Color, FColor, PixelFormat as SdlFormat};
use sdl3::rect::Rect;
use sdl3::render::{BlendMode, FPoint, FRect, ScaleMode, Texture, Vertex, WindowCanvas};
use polystnx_domain::fit_without_upscale;

/// A tela lógica do sistema.
pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;

/// Uma imagem embutida no binário: o nome (chave do cache) e o PNG.
pub type Art = (&'static str, &'static [u8]);

/// Os desenhos embutidos. Os de `ui/` saem do mock aprovado
/// (`scripts/arte/gerar.sh`), já no tamanho em que aparecem.
pub mod icons {
    use super::Art;
    macro_rules! ui {
        ($($name:ident = $file:literal;)*) => {
            $(pub const $name: Art = ($file, include_bytes!(concat!("../assets/ui/", $file, ".png")));)*
        };
    }
    ui! {
        P = "p";
        TAG = "console_tag";
        PI = "pi";
        CONSOLE_560_ON = "console_560_on";
        CONSOLE_560_OFF = "console_560_off";
        CONSOLE_430 = "console_430";
        CONSOLE_426 = "console_426";
        CONSOLE_284 = "console_284";
        SEAT = "cd_seat";
        LID = "lid_glass";
        CROSS = "face_x";
        CIRCLE = "face_o";
        TRIANGLE = "face_t";
        SQUARE = "face_q";
        PAD_ANALOG = "pad_a";
        PAD_DIGITAL = "pad_d";
        PAD_EMPTY = "pad_0";
        CHECK = "check";
        CHECK_SMALL = "check_p";
        WIFI_0 = "wifi_0";
        WIFI_1 = "wifi_1";
        WIFI_2 = "wifi_2";
        WIFI_3 = "wifi_3";
    }
    /// De onde vêm a nota (IGDB) e os tempos (HowLongToBeat).
    pub const IGDB: Art = ("igdb", include_bytes!("../assets/icons/igdb-icon.png"));
    pub const HLTB: Art = ("hltb", include_bytes!("../assets/icons/hltb-icon.png"));
}

/// Quanto o desenho gasta na thread da tela com o que não é comando:
/// subir textura, abrir imagem sem thread e rasterizar texto. Lido pelo
/// `polystnx shot scroll` (medida da rolagem da lista).
pub mod stats {
    use std::sync::atomic::{AtomicU64, Ordering};
    pub static UPLOAD_US: AtomicU64 = AtomicU64::new(0);
    pub static UPLOADS: AtomicU64 = AtomicU64::new(0);
    pub static SYNC_LOAD_US: AtomicU64 = AtomicU64::new(0);
    pub static SYNC_LOADS: AtomicU64 = AtomicU64::new(0);
    pub static TEXT_US: AtomicU64 = AtomicU64::new(0);
    pub static TEXTS: AtomicU64 = AtomicU64::new(0);

    pub fn add(us: &AtomicU64, n: &AtomicU64, since: std::time::Instant) {
        us.fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
        n.fetch_add(1, Ordering::Relaxed);
    }

    /// (uploads, ms) (abertas na hora, ms) (textos, ms) desde a última vez.
    pub fn take() -> [(u64, f32); 3] {
        let t = |us: &AtomicU64, n: &AtomicU64| (n.swap(0, Ordering::Relaxed), us.swap(0, Ordering::Relaxed) as f32 / 1000.0);
        [t(&UPLOAD_US, &UPLOADS), t(&SYNC_LOAD_US, &SYNC_LOADS), t(&TEXT_US, &TEXTS)]
    }
}

/// A fonte do PolyStnX Pi (Varela Round, OFL), embutida no binário.
const FONT: &[u8] = include_bytes!("../assets/fonts/VarelaRound-Regular.ttf");

/// A paleta: grafite-azulado, com as cores dos botões do controle.
pub mod pal {
    use sdl3::pixels::Color;

    const fn rgb(x: u32) -> Color {
        Color::RGB((x >> 16) as u8, (x >> 8) as u8, x as u8)
    }

    /// O fundo das telas.
    pub const BG: Color = rgb(0x2E323C);
    pub const INK: Color = rgb(0x1E2027);
    pub const LIGHT: Color = rgb(0xE8E9EE);
    pub const GREY: Color = rgb(0xADB0BA);
    pub const DARK: Color = rgb(0x646875);
    /// Cinza-claro do console: pastilhas, bordas.
    pub const SOFT: Color = rgb(0xC3C5CC);
    /// Fundo da linha selecionada.
    pub const SEL: Color = rgb(0x3C404C);
    pub const SLOT: Color = rgb(0x08090C);
    pub const WHITE: Color = rgb(0xFFFFFF);
    pub const BLACK: Color = rgb(0);
    /// O verde do △: destaque claro ("ligado", "pronto").
    pub const GREEN: Color = rgb(0x6FD3A8);
    /// O azul da seleção.
    pub const BLUE: Color = rgb(0x4F6FD0);
    /// O azul claro do ✕.
    pub const CROSS: Color = rgb(0x7C9BE8);
    /// O vermelho do ○: avisos.
    pub const RED: Color = rgb(0xF0707A);
    /// O plástico do console (cabeçalho), a borda e a tinta sobre ele.
    pub const PLASTIC: Color = rgb(0xC2C0B6);
    pub const PLASTIC_EDGE: Color = rgb(0x7D7B72);
    pub const PLASTIC_INK: Color = rgb(0x242424);
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq)]
enum Cmd {
    Fill(FRect, Color),
    Tex { key: String, dst: FRect, tint: Color, angle: f64 },
    Clip(Option<Rect>),
    /// Polígono convexo cheio (leque a partir do primeiro ponto).
    Poly(Vec<FPoint>, Color),
}

/// Quanto de textura (bytes RGBA) o cache das telas guarda. Passou disso,
/// `begin_frame` destrói as que não são usadas há mais tempo. No Pi a
/// textura mora na CMA (256 MB, dividida com o vídeo do jogo e o KMS):
/// sem teto, cada título da lista e cada capa vista ficavam lá para sempre
/// e o processo caía depois de algumas horas de uso.
pub const CACHE_BUDGET: usize = 48 * 1024 * 1024;

/// Quantas imagens são decodificadas ao mesmo tempo em segundo plano.
/// Rolar a lista rápido pedia uma thread por capa: dezenas de PNGs abertos
/// juntos, com picos de RAM e os 4 núcleos ocupados.
const MAX_DECODES: usize = 2;
static DECODES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Uma textura pronta: tamanho e o último quadro em que foi usada.
struct Entry {
    tex: Texture,
    w: u32,
    h: u32,
    used: u64,
}

/// Os comandos do último quadro desenhado (ver `Painter::render_changed`).
#[derive(Default)]
pub struct Scene(Vec<Cmd>);

/// Texturas prontas (textos, imagens, o disco base), por chave.
pub struct Assets {
    font: fontdue::Font,
    map: HashMap<String, Entry>,
    /// O quadro atual (`begin_frame`), para saber o que foi usado por último.
    tick: u64,
    /// Bytes de textura no `map`.
    bytes: usize,
    /// Imagens que falharam: não tentar de novo a cada quadro.
    missing: std::collections::HashSet<String>,
    /// Imagens sendo abertas numa thread (as páginas do manual): decodificar
    /// um JPEG grande no Pi 3 leva centenas de ms, e na thread do desenho
    /// isso trava a tela.
    pending: HashMap<String, std::sync::mpsc::Receiver<Option<image::RgbaImage>>>,
}

/// Como está uma imagem aberta em segundo plano.
pub enum Async {
    Ready(String, u32, u32),
    Loading,
    Missing,
}

impl Assets {
    pub fn new() -> Result<Self> {
        let font = fontdue::Font::from_bytes(FONT, fontdue::FontSettings::default())
            .map_err(|e| anyhow!("fonte: {e}"))?;
        Ok(Assets { font, map: HashMap::new(), tick: 0, bytes: 0, missing: Default::default(), pending: HashMap::new() })
    }

    /// A textura `key` já existe? Marca como usada agora e devolve o tamanho.
    fn hit(&mut self, key: &str) -> Option<(u32, u32)> {
        let tick = self.tick;
        self.map.get_mut(key).map(|e| {
            e.used = tick;
            (e.w, e.h)
        })
    }

    fn insert(&mut self, key: String, tex: Texture, w: u32, h: u32) {
        self.bytes += w as usize * h as usize * 4;
        let old = self.map.insert(key, Entry { tex, w, h, used: self.tick });
        if let Some(old) = old {
            self.bytes = self.bytes.saturating_sub(old.w as usize * old.h as usize * 4);
            free_texture(old.tex);
        }
    }

    /// Tira e destrói (com `unsafe_textures`, só soltar não libera a GPU).
    fn remove(&mut self, key: &str) {
        if let Some(e) = self.map.remove(key) {
            self.bytes = self.bytes.saturating_sub(e.w as usize * e.h as usize * 4);
            free_texture(e.tex);
        }
    }

    /// Começo de um quadro: se o cache passou de `budget` bytes, destrói as
    /// texturas usadas há mais tempo (nunca as do quadro anterior, que a
    /// tela ainda pede) até caber.
    pub fn begin_frame(&mut self, budget: usize) {
        self.tick += 1;
        if self.bytes <= budget {
            return;
        }
        let last = self.tick - 1;
        let mut old: Vec<(u64, String)> =
            self.map.iter().filter(|(_, e)| e.used < last).map(|(k, e)| (e.used, k.clone())).collect();
        old.sort_unstable_by_key(|(u, _)| *u);
        let before = self.bytes;
        for (_, k) in old {
            if self.bytes <= budget * 3 / 4 {
                break;
            }
            self.remove(&k);
        }
        if self.bytes != before {
            log::info!("cache de texturas: {} -> {} KB ({} itens)", before / 1024, self.bytes / 1024, self.map.len());
        }
    }

    fn upload(canvas: &mut WindowCanvas, rgba: &[u8], w: u32, h: u32) -> Option<Texture> {
        let t0 = std::time::Instant::now();
        let t = Self::upload_raw(canvas, rgba, w, h);
        stats::add(&stats::UPLOAD_US, &stats::UPLOADS, t0);
        t
    }

    fn upload_raw(canvas: &mut WindowCanvas, rgba: &[u8], w: u32, h: u32) -> Option<Texture> {
        let mut t = canvas.create_texture_static(SdlFormat::RGBA32, w.max(1), h.max(1)).ok()?;
        t.update(None, rgba, w as usize * 4).ok()?;
        t.set_blend_mode(BlendMode::Blend);
        t.set_scale_mode(ScaleMode::Linear);
        Some(t)
    }

    /// Largura de um texto em pixels.
    pub fn measure(&self, s: &str, px: f32) -> f32 {
        let mut x = 0.0;
        let mut prev = None;
        for c in s.chars() {
            if let Some(p) = prev {
                x += self.font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            x += self.font.metrics(c, px).advance_width;
            prev = Some(c);
        }
        x
    }

    /// A fonte tem todas as letras de `s`?
    pub fn can_draw(&self, s: &str) -> bool {
        s.chars().all(|c| c == ' ' || self.font.lookup_glyph_index(c) != 0)
    }

    /// Altura da linha de um texto.
    pub fn line_height(&self, px: f32) -> f32 {
        self.font.horizontal_line_metrics(px).map_or(px, |m| m.ascent - m.descent)
    }

    /// Texto branco (tingido na hora de desenhar) como textura.
    fn text(&mut self, canvas: &mut WindowCanvas, s: &str, px: f32) -> Option<(String, u32, u32)> {
        let key = format!("t:{px}:{s}");
        if let Some((w, h)) = self.hit(&key) {
            return Some((key, w, h));
        }
        let t0 = std::time::Instant::now();
        let lm = self.font.horizontal_line_metrics(px)?;
        let w = self.measure(s, px).ceil() as u32 + 4;
        let h = (lm.ascent - lm.descent).ceil() as u32 + 2;
        let mut rgba = vec![0u8; (w * h * 4) as usize];
        let mut x = 1.0f32;
        let mut prev = None;
        for c in s.chars() {
            if let Some(p) = prev {
                x += self.font.horizontal_kern(p, c, px).unwrap_or(0.0);
            }
            let (m, bmp) = self.font.rasterize(c, px);
            let gx = (x + m.xmin as f32).round() as i32;
            let gy = (lm.ascent - m.height as f32 - m.ymin as f32).round() as i32 + 1;
            for row in 0..m.height {
                for col in 0..m.width {
                    let (px_x, px_y) = (gx + col as i32, gy + row as i32);
                    if px_x < 0 || px_y < 0 || px_x >= w as i32 || px_y >= h as i32 {
                        continue;
                    }
                    let a = bmp[row * m.width + col];
                    let o = ((px_y as u32 * w + px_x as u32) * 4) as usize;
                    rgba[o] = 255;
                    rgba[o + 1] = 255;
                    rgba[o + 2] = 255;
                    rgba[o + 3] = rgba[o + 3].max(a);
                }
            }
            x += m.advance_width;
            prev = Some(c);
        }
        stats::add(&stats::TEXT_US, &stats::TEXTS, t0);
        let t = Self::upload(canvas, &rgba, w, h)?;
        self.insert(key.clone(), t, w, h);
        Some((key, w, h))
    }

    /// Solta as texturas (e as aberturas em andamento) de imagens da pasta
    /// `dir`, menos as de `keep` (as páginas do manual: só a aberta e as
    /// vizinhas ficam na memória).
    pub fn evict_images(&mut self, dir: &Path, keep: &[&Path]) {
        let dir = dir.display().to_string();
        let keep: Vec<String> = keep.iter().map(|k| k.display().to_string()).collect();
        let stay = |k: &str| {
            let path = k.strip_prefix("i:").and_then(|r| r.split_once(':')).map(|(_, p)| p);
            match path {
                Some(p) => !p.starts_with(&dir) || keep.iter().any(|x| x == p),
                None => true,
            }
        };
        // Com `unsafe_textures` soltar a textura não libera a memória da
        // GPU (no Pi, a CMA de 256 MB acaba e o processo cai): destrói.
        let gone: Vec<String> = self.map.keys().filter(|k| !stay(k)).cloned().collect();
        for k in gone {
            self.remove(&k);
        }
        self.pending.retain(|k, _| stay(k));
    }

    /// Solta as texturas (e as aberturas em andamento) das imagens abertas
    /// no tamanho `max` (as capas da lista), menos as de `keep`. As capas
    /// de um `.poly` moram dentro do jogo, não numa pasta só, então a lista
    /// as separa pelo tamanho.
    pub fn evict_sized(&mut self, max: (u32, u32), keep: &[&Path]) {
        let prefix = format!("i:{}x{}:", max.0, max.1);
        let keep: Vec<String> = keep.iter().map(|k| k.display().to_string()).collect();
        let stay = |k: &str| k.strip_prefix(&prefix).is_none_or(|p| keep.iter().any(|x| x == p));
        let gone: Vec<String> = self.map.keys().filter(|k| !stay(k)).cloned().collect();
        for k in gone {
            self.remove(&k);
        }
        self.pending.retain(|k, _| stay(k));
    }

    /// Destroi todas as texturas (ao fim de um jogo, para as `Assets` que
    /// só valem por ele). Chamar com o canvas vivo.
    pub fn free(&mut self) {
        for (_, e) in self.map.drain() {
            free_texture(e.tex);
        }
        self.bytes = 0;
        self.pending.clear();
    }

    fn image_key(path: &Path, max: (u32, u32)) -> String {
        format!("i:{}x{}:{}", max.0, max.1, path.display())
    }

    /// Abre `path` (também de dentro de um `.poly`) reduzido para caber em
    /// `max`, pelo cache de miniaturas (ver `thumbs`).
    fn load_scaled(path: &Path, max: (u32, u32)) -> Option<image::RgbaImage> {
        crate::thumbs::load(path, max)
    }

    /// Alguma imagem ainda abrindo em segundo plano?
    pub fn loading(&self) -> bool {
        !self.pending.is_empty()
    }

    /// Começa a abrir `path` numa thread, se ainda não está aberta nem em andamento.
    pub fn prefetch(&mut self, path: &Path, max: (u32, u32)) {
        let key = Self::image_key(path, max);
        if self.map.contains_key(&key) || self.missing.contains(&key) || self.pending.contains_key(&key) {
            return;
        }
        use std::sync::atomic::Ordering;
        // Sem vaga: quem pediu pede de novo no próximo quadro.
        if DECODES.fetch_add(1, Ordering::AcqRel) >= MAX_DECODES {
            DECODES.fetch_sub(1, Ordering::AcqRel);
            return;
        }
        /// Devolve a vaga mesmo se a decodificação entrar em pânico.
        struct Slot;
        impl Drop for Slot {
            fn drop(&mut self) {
                DECODES.fetch_sub(1, Ordering::AcqRel);
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let path = path.to_path_buf();
        let spawned = std::thread::Builder::new().name("imagem".into()).spawn(move || {
            let _slot = Slot;
            let _ = tx.send(Self::load_scaled(&path, max));
        });
        match spawned {
            Ok(_) => {
                self.pending.insert(key, rx);
            }
            Err(e) => {
                DECODES.fetch_sub(1, Ordering::AcqRel);
                log::warn!("thread da imagem: {e}");
            }
        }
    }

    /// Como `image`, mas sem travar: abre na thread e devolve `Loading` até
    /// ficar pronta.
    pub fn image_async(&mut self, canvas: &mut WindowCanvas, path: &Path, max: (u32, u32)) -> Async {
        let key = Self::image_key(path, max);
        if let Some((w, h)) = self.hit(&key) {
            return Async::Ready(key, w, h);
        }
        if self.missing.contains(&key) {
            return Async::Missing;
        }
        self.prefetch(path, max);
        let got = match self.pending.get(&key).map(|rx| rx.try_recv()) {
            // Esperando uma vaga para decodificar.
            None => return Async::Loading,
            Some(Ok(v)) => v,
            Some(Err(std::sync::mpsc::TryRecvError::Empty)) => return Async::Loading,
            Some(Err(std::sync::mpsc::TryRecvError::Disconnected)) => None,
        };
        self.pending.remove(&key);
        let Some(rgba) = got else {
            self.missing.insert(key);
            return Async::Missing;
        };
        let (w, h) = rgba.dimensions();
        match Self::upload(canvas, rgba.as_raw(), w, h) {
            Some(t) => {
                self.insert(key.clone(), t, w, h);
                Async::Ready(key, w, h)
            }
            None => {
                self.missing.insert(key);
                Async::Missing
            }
        }
    }

    /// Uma imagem embutida no binário (os ícones), reduzida para caber em
    /// `max` com Lanczos.
    fn image_bytes(&mut self, canvas: &mut WindowCanvas, name: &str, bytes: &[u8], max: (u32, u32)) -> Option<(String, u32, u32)> {
        let key = format!("b:{}x{}:{name}", max.0, max.1);
        if let Some((w, h)) = self.hit(&key) {
            return Some((key, w, h));
        }
        let img = image::load_from_memory(bytes).ok()?;
        let (w, h) = fit_without_upscale((img.width(), img.height()), max);
        let rgba = if (w, h) == (img.width(), img.height()) { img.to_rgba8() } else { resize_rgba(img.to_rgba8(), w, h) };
        let t = Self::upload(canvas, rgba.as_raw(), w, h)?;
        self.insert(key.clone(), t, w, h);
        Some((key, w, h))
    }

    fn image(&mut self, canvas: &mut WindowCanvas, path: &Path, max: (u32, u32)) -> Option<(String, u32, u32)> {
        let key = Self::image_key(path, max);
        if let Some((w, h)) = self.hit(&key) {
            return Some((key, w, h));
        }
        if self.missing.contains(&key) {
            return None;
        }
        let t0 = std::time::Instant::now();
        let loaded = Self::load_scaled(path, max);
        stats::add(&stats::SYNC_LOAD_US, &stats::SYNC_LOADS, t0);
        let Some(rgba) = loaded else {
            self.missing.insert(key);
            return None;
        };
        let (w, h) = rgba.dimensions();
        let t = Self::upload(canvas, rgba.as_raw(), w, h)?;
        self.insert(key.clone(), t, w, h);
        Some((key, w, h))
    }

    /// A logo de um jogo, como `image`, com contorno claro se ela é escura
    /// demais para o fundo (ver `crate::logo`). O `bool` diz se tem contorno
    /// (a textura então é `logo::PAD` maior em cada lado).
    fn game_logo(&mut self, canvas: &mut WindowCanvas, path: &Path, max: (u32, u32)) -> Option<(String, u32, u32, bool)> {
        let plain = Self::image_key(path, max);
        let outlined = format!("l:{plain}");
        if let Some((w, h)) = self.hit(&outlined) {
            return Some((outlined, w, h, true));
        }
        if let Some((w, h)) = self.hit(&plain) {
            return Some((plain, w, h, false));
        }
        if self.missing.contains(&plain) {
            return None;
        }
        let Some(rgba) = Self::load_scaled(path, max) else {
            self.missing.insert(plain);
            return None;
        };
        let (key, rgba, has) = match crate::logo::outline_dark(&rgba) {
            Some(o) => (outlined, o, true),
            None => (plain, rgba, false),
        };
        let (w, h) = rgba.dimensions();
        let t = Self::upload(canvas, rgba.as_raw(), w, h)?;
        self.insert(key.clone(), t, w, h);
        Some((key, w, h, has))
    }

    /// A caixa do selo "Zerado": borda na cor `line`, fundo `fill` e 2 px de
    /// folga transparente em volta, para a borda sair lisa quando gira.
    fn stamp_box(&mut self, canvas: &mut WindowCanvas, (w, h): (u32, u32), line: Color, fill: Color) -> Option<String> {
        const PAD: u32 = 2;
        const LINE: u32 = 3;
        let key = format!("s:{w}x{h}:{line:?}:{fill:?}");
        if self.hit(&key).is_some() {
            return Some(key);
        }
        let img = image::RgbaImage::from_fn(w, h, |x, y| {
            let edge = x.min(y).min(w - 1 - x).min(h - 1 - y);
            let c = if edge < PAD + LINE { line } else { fill };
            image::Rgba([c.r, c.g, c.b, if edge < PAD { 0 } else { 255 }])
        });
        let t = Self::upload(canvas, img.as_raw(), w, h)?;
        self.insert(key.clone(), t, w, h);
        Some(key)
    }

    fn pixels(&mut self, canvas: &mut WindowCanvas, rgba: &[u8], n: u32, size: u32) -> Option<String> {
        // A chave é o próprio desenho.
        let key = format!("x:{size}:{:08x}", crc32fast::hash(rgba));
        if self.hit(&key).is_some() {
            return Some(key);
        }
        let img = image::RgbaImage::from_raw(n, n, rgba.to_vec())?;
        let big = image::imageops::resize(&img, size, size, image::imageops::FilterType::Nearest);
        let t = Self::upload(canvas, big.as_raw(), size, size)?;
        self.insert(key.clone(), t, size, size);
        Some(key)
    }

    /// Um disco branco liso (bolinhas do logo, o encaixe do CD), tingido ao
    /// desenhar.
    fn disc(&mut self, canvas: &mut WindowCanvas) -> Option<String> {
        const N: u32 = 128;
        let key = "disc".to_string();
        if self.hit(&key).is_some() {
            return Some(key);
        }
        let mut rgba = vec![0u8; (N * N * 4) as usize];
        let c = N as f32 / 2.0;
        for y in 0..N {
            for x in 0..N {
                let d = ((x as f32 + 0.5 - c).powi(2) + (y as f32 + 0.5 - c).powi(2)).sqrt();
                let a = ((c - d).clamp(0.0, 1.0) * 255.0) as u8;
                let o = ((y * N + x) * 4) as usize;
                rgba[o..o + 4].copy_from_slice(&[255, 255, 255, a]);
            }
        }
        let t = Self::upload(canvas, &rgba, N, N)?;
        self.insert(key.clone(), t, N, N);
        Some(key)
    }
}

/// Monta os comandos de uma tela.
pub struct Painter<'a> {
    canvas: &'a mut WindowCanvas,
    pub assets: &'a mut Assets,
    cmds: Vec<Cmd>,
    /// Pixels do alvo por pixel de 720p: 1.0 nas telas do sistema, 1.5 no
    /// painel do jogo com a saída em 1080p.
    out: f32,
}

impl<'a> Painter<'a> {
    pub fn new(canvas: &'a mut WindowCanvas, assets: &'a mut Assets) -> Self {
        Self::scaled(canvas, assets, 1.0)
    }

    /// Como `new`, para um alvo `out` vezes maior que 1280×720 (ver
    /// `scaled_target`). Quem desenha segue usando medidas de 720p; textos
    /// e imagens saem no tamanho real, com mais detalhe.
    pub fn scaled(canvas: &'a mut WindowCanvas, assets: &'a mut Assets, out: f32) -> Self {
        Painter { canvas, assets, cmds: Vec::new(), out }
    }

    /// Pixels do alvo por pixel de 720p.
    pub fn out_scale(&self) -> f32 {
        self.out
    }

    /// `w`×`h` de 720p em pixels do alvo: o tamanho pedido de uma imagem.
    fn out_box(&self, w: f32, h: f32) -> (u32, u32) {
        ((w * self.out) as u32, (h * self.out) as u32)
    }

    fn mx(&self, x: f32) -> f32 {
        self.out * x
    }

    fn my(&self, y: f32) -> f32 {
        self.out * y
    }

    fn mk(&self) -> f32 {
        self.out
    }

    pub fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Color) {
        let k = self.mk();
        self.cmds.push(Cmd::Fill(FRect::new(self.mx(x), self.my(y), w * k, h * k), c));
    }

    /// Retângulo com borda (`b` px) na cor `border`.
    #[allow(clippy::too_many_arguments)]
    pub fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, b: f32, border: Color, inside: Color) {
        self.fill(x, y, w, h, border);
        self.fill(x + b, y + b, w - 2.0 * b, h - 2.0 * b, inside);
    }

    pub fn clip(&mut self, r: Option<(f32, f32, f32, f32)>) {
        let k = self.mk();
        let r = r.map(|(x, y, w, h)| Rect::new(self.mx(x) as i32, self.my(y) as i32, (w * k) as u32, (h * k) as u32));
        self.cmds.push(Cmd::Clip(r));
    }

    /// Texto com o topo em `y`. Devolve a largura.
    pub fn text(&mut self, s: &str, px: f32, x: f32, y: f32, c: Color, align: Align) -> f32 {
        let k = self.mk();
        let (x, y) = (self.mx(x), self.my(y));
        let Some((key, w, h)) = self.assets.text(self.canvas, s, px * k) else {
            return 0.0;
        };
        let x = match align {
            Align::Left => x,
            Align::Center => x - w as f32 / 2.0,
            Align::Right => x - w as f32,
        };
        // Ampliado, o texto cai em meio pixel e borraria.
        let (x, y) = if self.out == 1.0 { (x, y) } else { (x.round(), y.round()) };
        self.cmds.push(Cmd::Tex { key, dst: FRect::new(x, y, w as f32, h as f32), tint: c, angle: 0.0 });
        w as f32 / self.out
    }

    /// Texto que muda toda hora (a partida, o FPS), encostado à direita:
    /// letra por letra, para o cache guardar só os algarismos.
    pub fn ticker(&mut self, s: &str, px: f32, right: f32, y: f32, c: Color) {
        let mut x = right - 4.0 - s.chars().map(|ch| self.assets.measure(ch.encode_utf8(&mut [0; 4]), px)).sum::<f32>();
        for ch in s.chars() {
            let mut buf = [0; 4];
            let one = ch.encode_utf8(&mut buf);
            if ch != ' ' {
                self.text(one, px, x, y, c, Align::Left);
            }
            x += self.assets.measure(one, px);
        }
    }

    /// Como `text`, com o meio da linha em `cy`.
    pub fn mid(&mut self, s: &str, px: f32, x: f32, cy: f32, c: Color, align: Align) -> f32 {
        let y = (cy - self.assets.line_height(px) / 2.0).round();
        self.text(s, px, x, y, c, align)
    }

    /// Texto girado em volta de (cx, cy), a `dist` pixels do centro (o nome
    /// num CD sem arte).
    #[allow(clippy::too_many_arguments)]
    pub fn text_around(&mut self, s: &str, px: f32, cx: f32, cy: f32, dist: f32, angle: f64, c: Color) {
        let k = self.out;
        let Some((key, w, h)) = self.assets.text(self.canvas, s, px * k) else {
            return;
        };
        let (sin, cos) = (angle.to_radians() as f32).sin_cos();
        let (x, y) = ((cx - dist * sin) * k, (cy + dist * cos) * k);
        let (w, h) = (w as f32, h as f32);
        self.cmds.push(Cmd::Tex { key, dst: FRect::new(x - w / 2.0, y - h / 2.0, w, h), tint: c, angle });
    }

    /// Como `text`, cortado com reticências para caber em `max_w`.
    #[allow(clippy::too_many_arguments)]
    pub fn text_fit(&mut self, s: &str, px: f32, x: f32, y: f32, max_w: f32, c: Color, align: Align) -> f32 {
        if self.assets.measure(s, px) <= max_w {
            return self.text(s, px, x, y, c, align);
        }
        let mut t = s.to_string();
        while !t.is_empty() && self.assets.measure(&t, px) + self.assets.measure("…", px) > max_w {
            t.pop();
        }
        self.text(&format!("{}…", t.trim_end()), px, x, y, c, align)
    }

    /// Texto em negrito: a fonte só tem um peso, então ele é desenhado duas
    /// vezes com um pixel de diferença.
    pub fn bold(&mut self, s: &str, px: f32, x: f32, y: f32, c: Color) -> f32 {
        self.text(s, px, x, y, c, Align::Left);
        self.text(s, px, x + 0.7, y, c, Align::Left) + 1.0
    }

    /// Imagem centrada no retângulo, no tamanho dela (nunca ampliada).
    /// Devolve o retângulo ocupado, ou `None` se a imagem não existe.
    pub fn image(&mut self, path: &Path, x: f32, y: f32, w: f32, h: f32, angle: f64) -> Option<(f32, f32, f32, f32)> {
        let (key, iw, ih) = self.assets.image(self.canvas, path, self.out_box(w, h))?;
        let o = self.out;
        let g = grow((iw, ih), (w, h), o);
        let (iw, ih) = (iw as f32 * g, ih as f32 * g);
        // No pixel inteiro: em meio pixel a placa interpola e a imagem borra.
        let (dx, dy) = ((x * o + (w * o - iw) / 2.0).round(), (y * o + (h * o - ih) / 2.0).round());
        self.cmds.push(Cmd::Tex { key, dst: FRect::new(dx, dy, iw, ih), tint: pal::WHITE, angle });
        Some((dx / o, dy / o, iw / o, ih / o))
    }

    /// A logo de um jogo num fundo escuro: como `image`, sem ângulo, com
    /// contorno claro se ela for escura. O retângulo devolvido é o da logo,
    /// sem o contorno.
    pub fn game_logo(&mut self, path: &Path, x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32, f32, f32)> {
        let (key, tw, th, outlined) = self.assets.game_logo(self.canvas, path, self.out_box(w, h))?;
        let o = self.out;
        let pad = if outlined { crate::logo::PAD } else { 0 };
        let g = grow((tw - 2 * pad, th - 2 * pad), (w, h), o);
        let pad = pad as f32 * g;
        let (tw, th) = (tw as f32 * g, th as f32 * g);
        let (iw, ih) = (tw - 2.0 * pad, th - 2.0 * pad);
        let (dx, dy) = ((x * o + (w * o - iw) / 2.0).round(), (y * o + (h * o - ih) / 2.0).round());
        self.cmds.push(Cmd::Tex { key, dst: FRect::new(dx - pad, dy - pad, tw, th), tint: pal::WHITE, angle: 0.0 });
        Some((dx / o, dy / o, iw / o, ih / o))
    }

    /// Desenha uma imagem aberta em segundo plano (ver `Assets::image_async`).
    pub fn image_async(&mut self, path: &Path, x: f32, y: f32, w: f32, h: f32) -> Async {
        let r = self.assets.image_async(self.canvas, path, (w as u32, h as u32));
        if let Async::Ready(key, iw, ih) = &r {
            let (dx, dy) = ((x + (w - *iw as f32) / 2.0).round(), (y + (h - *ih as f32) / 2.0).round());
            self.cmds.push(Cmd::Tex { key: key.clone(), dst: FRect::new(dx, dy, *iw as f32, *ih as f32), tint: pal::WHITE, angle: 0.0 });
        }
        r
    }

    /// Como `image_async`, mas sem desenhar: só diz como está (e o tamanho).
    pub fn probe_image(&mut self, path: &Path, w: f32, h: f32) -> Async {
        self.assets.image_async(self.canvas, path, (w as u32, h as u32))
    }

    /// `image_at` sem esperar a imagem abrir. Verdadeiro se já desenhou.
    pub fn image_async_at(&mut self, path: &Path, max: (f32, f32), x: f32, y: f32) -> bool {
        matches!(self.probe_image(path, max.0, max.1), Async::Ready(..)) && self.image_at(path, max, x, y, pal::WHITE).is_some()
    }

    /// Adianta a abertura de uma imagem (a próxima página do manual).
    pub fn prefetch_image(&mut self, path: &Path, w: f32, h: f32) {
        self.assets.prefetch(path, (w as u32, h as u32));
    }

    /// A imagem aberta para caber em `max` (a mesma de `probe_image`
    /// ou `prefetch_image` com esse `max`), desenhada no
    /// tamanho dela com o canto em (x, y), tingida por `tint`. Desenhar com
    /// `image(..., iw, ih)` depois de medir em `max` pedia outra chave, e a
    /// imagem era aberta de novo na thread da tela, a partir da arte
    /// original: ~0,7 s por capa de `.poly` no Pi 3.
    pub fn image_at(&mut self, path: &Path, max: (f32, f32), x: f32, y: f32, tint: Color) -> Option<(f32, f32)> {
        let (key, iw, ih) = self.assets.image(self.canvas, path, (max.0 as u32, max.1 as u32))?;
        self.cmds.push(Cmd::Tex { key, dst: FRect::new(x.round(), y.round(), iw as f32, ih as f32), tint, angle: 0.0 });
        Some((iw as f32, ih as f32))
    }

    /// Uma imagem embutida, com o canto em (x, y) e exatamente `w`×`h`,
    /// tingida por `tint` e girada em volta do centro.
    #[allow(clippy::too_many_arguments)]
    pub fn art(&mut self, img: Art, x: f32, y: f32, w: f32, h: f32, tint: Color, angle: f64) {
        let k = self.mk();
        let (x, y, w, h) = (self.mx(x), self.my(y), w * k, h * k);
        let size = (w.ceil() as u32, h.ceil() as u32);
        if let Some((key, _, _)) = self.assets.image_bytes(self.canvas, img.0, img.1, size) {
            self.cmds.push(Cmd::Tex { key, dst: FRect::new(x, y, w, h), tint, angle });
        }
    }

    /// Um desenho de pixels (RGBA de `n`×`n`: os ícones do memory card),
    /// ampliado sem borrar para caber em `size`×`size`.
    pub fn pixels(&mut self, rgba: &[u8], n: u32, x: f32, y: f32, size: f32) {
        if let Some(key) = self.assets.pixels(self.canvas, rgba, n, size as u32) {
            self.cmds.push(Cmd::Tex { key, dst: FRect::new(x, y, size, size), tint: pal::WHITE, angle: 0.0 });
        }
    }

    /// A imagem aberta para caber em `w`×`h`, centrada em (cx, cy) e girada
    /// (o CD no console). Fica em meio pixel se precisar: assim o centro do
    /// giro não treme.
    pub fn spin(&mut self, path: &Path, cx: f32, cy: f32, w: f32, h: f32, angle: f64) -> bool {
        let Some((key, iw, ih)) = self.assets.image(self.canvas, path, self.out_box(w, h)) else {
            return false;
        };
        let g = grow((iw, ih), (w, h), self.out);
        let (iw, ih) = (iw as f32 * g, ih as f32 * g);
        let dst = FRect::new(cx * self.out - iw / 2.0, cy * self.out - ih / 2.0, iw, ih);
        self.cmds.push(Cmd::Tex { key, dst, tint: pal::WHITE, angle });
        true
    }

    /// O selo "Zerado", inclinado, centrado em (cx, cy), com a data embaixo
    /// (se houver). `scale` 1.0 é o tamanho normal; ele nasce maior quando
    /// é carimbado.
    pub fn stamp(&mut self, cx: f32, cy: f32, scale: f32, date: Option<&str>) {
        const ANGLE: f64 = -5.0;
        let size = ((176.0 * scale) as u32, (64.0 * scale) as u32);
        let Some(key) = self.assets.stamp_box(self.canvas, size, pal::GREEN, pal::BG) else {
            return;
        };
        let (w, h) = (size.0 as f32, size.1 as f32);
        self.cmds.push(Cmd::Tex { key, dst: FRect::new(cx - w / 2.0, cy - h / 2.0, w, h), tint: pal::WHITE, angle: ANGLE });
        let lines = match date {
            Some(d) => vec![("ZERADO", 21.0, -11.0), (d, 15.0, 13.0)],
            None => vec![("ZERADO", 25.0, 0.0)],
        };
        let (sin, cos) = (ANGLE.to_radians() as f32).sin_cos();
        for (text, px, dy) in lines {
            let Some((key, tw, th)) = self.assets.text(self.canvas, text, px * scale) else {
                continue;
            };
            let (tw, th, dy) = (tw as f32, th as f32, dy * scale);
            let (x, y) = (cx - dy * sin, cy + dy * cos);
            let dst = FRect::new(x - tw / 2.0, y - th / 2.0, tw, th);
            self.cmds.push(Cmd::Tex { key, dst, tint: pal::GREEN, angle: ANGLE });
        }
    }

    /// Polígono convexo cheio.
    pub fn poly(&mut self, pts: &[(f32, f32)], c: Color) {
        if pts.len() >= 3 {
            self.cmds.push(Cmd::Poly(pts.iter().map(|&(x, y)| FPoint::new(self.mx(x), self.my(y))).collect(), c));
        }
    }

    /// Traço reto de (x1, y1) a (x2, y2), com espessura `t`.
    #[allow(clippy::too_many_arguments)]
    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, t: f32, c: Color) {
        let (dx, dy) = (x2 - x1, y2 - y1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (nx, ny) = (-dy / len * t / 2.0, dx / len * t / 2.0);
        self.poly(&[(x1 + nx, y1 + ny), (x2 + nx, y2 + ny), (x2 - nx, y2 - ny), (x1 - nx, y1 - ny)], c);
    }

    /// Círculo cheio de raio `r` centrado em (cx, cy).
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, c: Color) {
        let (cx, cy, r) = (self.mx(cx), self.my(cy), r * self.mk());
        if let Some(key) = self.assets.disc(self.canvas) {
            self.cmds.push(Cmd::Tex { key, dst: FRect::new(cx - r, cy - r, 2.0 * r, 2.0 * r), tint: c, angle: 0.0 });
        }
    }

    /// Como `render`, mas só se o quadro mudou desde `last`: devolve se
    /// desenhou. Parado numa tela (lista, opções), o menu não refaz o alvo
    /// nem troca a imagem na TV 60 vezes por segundo, e a GPU e o driver
    /// (que no Pi gasta CPU a cada desenho) descansam. As chaves das
    /// texturas dizem o conteúdo (texto, caminho e tamanho), então
    /// comandos iguais desenham a mesma imagem.
    pub fn render_changed(self, target: &mut Texture, last: &mut Option<Scene>) -> Result<bool> {
        if last.as_ref().is_some_and(|l| l.0 == self.cmds) {
            return Ok(false);
        }
        let cmds = self.cmds.clone();
        self.render(target)?;
        *last = Some(Scene(cmds));
        Ok(true)
    }

    /// Executa os comandos no alvo `target` (1280×720).
    pub fn render(self, target: &mut Texture) -> Result<()> {
        self.render_on(target, Color::RGB(0, 0, 0))
    }

    /// Como `render`, mas o alvo começa transparente: para desenhar por
    /// cima do jogo (o alvo precisa de `BlendMode::Blend` na cópia).
    pub fn render_overlay(self, target: &mut Texture) -> Result<()> {
        self.render_on(target, Color::RGBA(0, 0, 0, 0))
    }

    /// Como `render_overlay`, só se algo mudou (ver `render_changed`).
    pub fn render_overlay_changed(self, target: &mut Texture, last: &mut Option<Scene>) -> Result<bool> {
        if last.as_ref().is_some_and(|l| l.0 == self.cmds) {
            return Ok(false);
        }
        let cmds = self.cmds.clone();
        self.render_overlay(target)?;
        *last = Some(Scene(cmds));
        Ok(true)
    }

    /// Executa os comandos direto na tela, por cima do que já está nela (o
    /// que muda no painel do jogo: o CD e o tempo da partida).
    pub fn draw_now(self) {
        let Painter { canvas, assets, cmds, .. } = self;
        canvas.set_blend_mode(BlendMode::Blend);
        exec(canvas, assets, &cmds);
    }

    fn render_on(self, target: &mut Texture, clear: Color) -> Result<()> {
        let Painter { canvas, assets, cmds, .. } = self;
        canvas
            .with_texture_canvas(target, |c| {
                c.set_blend_mode(BlendMode::None);
                c.set_draw_color(clear);
                c.clear();
                c.set_blend_mode(BlendMode::Blend);
                exec(c, assets, &cmds);
            })
            .map_err(|e| anyhow!("alvo da tela: {e}"))
    }
}

fn exec(c: &mut WindowCanvas, assets: &mut Assets, cmds: &[Cmd]) {
    for cmd in cmds {
        match cmd {
            Cmd::Fill(r, col) => {
                c.set_draw_color(*col);
                let _ = c.fill_rect(*r);
            }
            Cmd::Tex { key, dst, tint, angle } => {
                if let Some(e) = assets.map.get_mut(key) {
                    let t = &mut e.tex;
                    t.set_color_mod(tint.r, tint.g, tint.b);
                    t.set_alpha_mod(tint.a);
                    let r = if *angle == 0.0 {
                        c.copy(&*t, None, *dst)
                    } else {
                        c.copy_ex(&*t, None, *dst, *angle, None, false, false)
                    };
                    if let Err(e) = r {
                        log::warn!("desenho: {e}");
                    }
                }
            }
            Cmd::Clip(r) => c.set_clip_rect(*r),
            Cmd::Poly(pts, k) => {
                let col = FColor::RGBA(k.r as f32 / 255.0, k.g as f32 / 255.0, k.b as f32 / 255.0, k.a as f32 / 255.0);
                let z = FPoint::new(0.0, 0.0);
                let verts: Vec<Vertex> = pts.iter().map(|p| Vertex { position: *p, color: col, tex_coord: z }).collect();
                let idx: Vec<i32> = (1..pts.len() as i32 - 1).flat_map(|i| [0, i, i + 1]).collect();
                let _ = c.render_geometry(&verts, None::<&Texture>, &idx[..]);
            }
        }
    }
    c.set_clip_rect(None);
}

/// Reduz uma imagem com transparência sem sujar a borda: o pixel
/// transparente costuma ser preto, e reduzir direto mistura esse preto na
/// borda (fica escura e serrilhada). Reduz com a cor pré-multiplicada pelo
/// alfa e desfaz depois.
pub fn resize_rgba(mut img: image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    let opaque = img.pixels().all(|p| p[3] == 255);
    if !opaque {
        for p in img.pixels_mut() {
            let a = p[3] as u32;
            for c in 0..3 {
                p[c] = ((p[c] as u32 * a + 127) / 255) as u8;
            }
        }
    }
    let mut out = image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3);
    if !opaque {
        for p in out.pixels_mut() {
            let a = p[3] as u32;
            if a == 0 {
                p.0 = [0, 0, 0, 0];
                continue;
            }
            for c in 0..3 {
                p[c] = ((p[c] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    out
}

/// Destroi uma textura (ver `Assets::evict_images`): com `unsafe_textures`,
/// só soltar não libera a GPU.
pub fn free_texture(t: Texture) {
    // SAFETY: o canvas da sessão está vivo e a textura é só de quem chama.
    unsafe { t.destroy() };
}

/// Quanto ampliar uma imagem que já veio em pixels do alvo. A arte pequena
/// não enche a caixa ampliada:
/// ela cresce para ocupar na tela o mesmo que em 720p. As outras ficam 1:1.
fn grow(img: (u32, u32), boxed: (f32, f32), out: f32) -> f32 {
    let full = ((boxed.0 * out) as u32, (boxed.1 * out) as u32);
    if out == 1.0 || img.0 == 0 || img.0 >= full.0 || img.1 >= full.1 {
        return 1.0;
    }
    let (w, _) = fit_without_upscale(img, (boxed.0 as u32, boxed.1 as u32));
    w as f32 * out / img.0 as f32
}

/// O alvo de 1280×720 onde as telas são desenhadas.
pub fn ui_target(canvas: &mut WindowCanvas) -> Result<Texture> {
    scaled_target(canvas, 1.0)
}

/// Um alvo `out` vezes maior que 1280×720 (ver `Painter::scaled`).
pub fn scaled_target(canvas: &mut WindowCanvas, out: f32) -> Result<Texture> {
    let mut t = canvas
        .create_texture_target(SdlFormat::RGBA32, (W * out) as u32, (H * out) as u32)
        .map_err(|e| anyhow!("alvo da tela: {e}"))?;
    t.set_scale_mode(ScaleMode::Linear);
    Ok(t)
}

#[cfg(test)]
mod resize_tests {
    use super::{grow, resize_rgba};

    #[test]
    fn small_art_keeps_its_720p_size_on_a_bigger_target() {
        let cart = (265.6, 170.0);
        // Em 720p nada muda; a foto grande já veio no tamanho da caixa.
        assert_eq!(grow((100, 64), cart, 1.0), 1.0);
        assert_eq!(grow((398, 254), cart, 1.5), 1.0);
        // Menor que a caixa de 720p: cresce 1,5×.
        assert_eq!(grow((100, 64), cart, 1.5), 1.5);
        // Uma de 384×246 enchia a caixa em 720p: segue enchendo.
        let w = 384.0 * grow((384, 246), cart, 1.5);
        assert!((w - 265.6 * 1.5).abs() < 2.0, "{w}");
    }

    #[test]
    fn transparent_black_does_not_darken_the_edge() {
        // Metade vermelha opaca, metade preta transparente: reduzida, a
        // borda continua vermelha (só o alfa cai).
        let img = image::RgbaImage::from_fn(8, 2, |x, _| if x < 4 { image::Rgba([255, 0, 0, 255]) } else { image::Rgba([0, 0, 0, 0]) });
        let out = resize_rgba(img, 4, 1);
        for p in out.pixels().filter(|p| p[3] > 0) {
            assert!(p[0] >= 250, "borda escureceu: {p:?}");
        }
    }
}
