//! `polystnx.cfg`: um arquivo `chave = valor` na partição de boot, editável pela
//! tela de opções, pela rede (SSH) ou tirando o cartão SD.

use std::fmt;

/// Como o jogo ocupa a tela de 1280×720.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AspectMode {
    /// 960×720 centralizado, barras pretas dos lados.
    FourThree,
    /// 960×720 encostado à esquerda; na barra da direita, o console com o
    /// CD do jogo girando (padrão).
    #[default]
    FourThreeConsole,
    /// 1280×720, a tela toda.
    Stretched,
}

impl AspectMode {
    pub fn as_str(self) -> &'static str {
        match self {
            AspectMode::FourThree => "4:3",
            AspectMode::FourThreeConsole => "4:3-console",
            AspectMode::Stretched => "stretched",
        }
    }

    /// O próximo na opção "Tela do jogo": 4:3 → 4:3 + console → esticada.
    pub fn toggled(self) -> Self {
        match self {
            AspectMode::FourThree => AspectMode::FourThreeConsole,
            AspectMode::FourThreeConsole => AspectMode::Stretched,
            AspectMode::Stretched => AspectMode::FourThree,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Rede ligada: Wi-Fi, pasta de jogos (Samba) e SSH. Desligada, os três
    /// param.
    pub network: bool,
    pub aspect: AspectMode,
    /// Resolução de saída. 1080p por padrão; sem esse modo a 60 Hz na TV, fica
    /// o 720p do boot.
    pub width: u32,
    pub height: u32,
    /// Modo Zaparoo: sem lista de jogos. A tela inicial é
    /// "encoste o cartão" e o jogo só liga e desliga pelo cartão NFC.
    pub zaparoo_mode: bool,
    /// FPS e temperatura do Pi, pequeno no canto de cima durante o jogo.
    pub show_stats: bool,
    /// Curva do tubo (barril, cantos arredondados), só na imagem do jogo.
    /// Desligada, a imagem fica reta.
    pub curve: bool,
    /// Scanlines bem suaves por cima da imagem do jogo.
    pub scanlines: bool,
    /// O borrado da cor do cabo AV (vídeo composto), só na imagem do jogo.
    pub composite: bool,
    /// O barulho do leitor de CD durante o jogo.
    pub drive_sound: bool,
    /// A abertura da BIOS antes do jogo.
    pub bios_intro: bool,
    /// O arquivo da BIOS em `bios/`. Vazio = a primeira que houver.
    pub bios: Option<String>,
    /// O manifesto de atualização (JSON, ver `update.rs`). Vazio = sem
    /// atualização pela rede.
    pub update_url: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            network: true,
            aspect: AspectMode::FourThreeConsole,
            width: 1920,
            height: 1080,
            zaparoo_mode: false,
            show_stats: false,
            curve: true,
            scanlines: false,
            composite: true,
            drive_sound: true,
            bios_intro: true,
            bios: None,
            update_url: None,
        }
    }
}

impl Config {
    /// L+R+START+SELECT só vale fora do modo Zaparoo: lá o jogo sai quando
    /// o cartão sai do leitor, como um disco.
    pub fn exit_combo_enabled(&self) -> bool {
        !self.zaparoo_mode
    }

    /// Lê o texto do `polystnx.cfg`. Linha desconhecida ou valor inválido é
    /// ignorado com um aviso no log, mantendo o padrão: o sistema sempre liga.
    pub fn parse(text: &str) -> Config {
        let mut cfg = Config::default();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                log::warn!("[polystnx.cfg:{}] sem '=': {raw:?}", n + 1);
                continue;
            };
            let value = value.trim().trim_matches('"');
            let on_off = |field: &mut bool| match value {
                "on" | "true" | "1" => *field = true,
                "off" | "false" | "0" => *field = false,
                _ => log::warn!("[polystnx.cfg:{}] {} = {value:?}: use on|off", n + 1, key.trim()),
            };
            match key.trim() {
                "network" => on_off(&mut cfg.network),
                "zaparoo_mode" => on_off(&mut cfg.zaparoo_mode),
                "show_stats" => on_off(&mut cfg.show_stats),
                "crt_curve" => on_off(&mut cfg.curve),
                "scanlines" => on_off(&mut cfg.scanlines),
                "av_cable" => on_off(&mut cfg.composite),
                "drive_sound" => on_off(&mut cfg.drive_sound),
                "bios_intro" => on_off(&mut cfg.bios_intro),
                // Só o nome de um arquivo de `bios/`, nunca um caminho.
                "bios" => cfg.bios = (!value.is_empty() && !value.contains('/')).then(|| value.to_string()),
                "update_url" => cfg.update_url = (!value.is_empty()).then(|| value.to_string()),
                "aspect" => match value {
                    "4:3" => cfg.aspect = AspectMode::FourThree,
                    "4:3-console" => cfg.aspect = AspectMode::FourThreeConsole,
                    "stretched" => cfg.aspect = AspectMode::Stretched,
                    _ => log::warn!("[polystnx.cfg:{}] aspect = {value:?}: use 4:3|4:3-console|stretched", n + 1),
                },
                "resolution" => match value.split_once('x').and_then(|(w, h)| {
                    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
                }) {
                    Some((w, h)) if w > 0 && h > 0 => {
                        cfg.width = w;
                        cfg.height = h;
                    }
                    _ => log::warn!("[polystnx.cfg:{}] resolution = {value:?}: use 1920x1080|1280x720", n + 1),
                },
                other => log::warn!("[polystnx.cfg:{}] chave desconhecida {other:?}", n + 1),
            }
        }
        cfg
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "# PolyStnX Pi — editável pela tela de opções, por SSH ou tirando o SD.")?;
        writeln!(f, "aspect = {}", self.aspect.as_str())?;
        writeln!(f, "resolution = {}x{}", self.width, self.height)?;
        for (key, on) in [
            ("network", self.network),
            ("zaparoo_mode", self.zaparoo_mode),
            ("show_stats", self.show_stats),
            ("crt_curve", self.curve),
            ("scanlines", self.scanlines),
            ("av_cable", self.composite),
            ("drive_sound", self.drive_sound),
            ("bios_intro", self.bios_intro),
        ] {
            writeln!(f, "{key} = {}", if on { "on" } else { "off" })?;
        }
        if let Some(b) = &self.bios {
            writeln!(f, "bios = {b}")?;
        }
        match &self.update_url {
            Some(u) => writeln!(f, "update_url = {u}"),
            None => writeln!(f, "# update_url = http://.../manifest.json   (atualização pela rede)"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_the_approved_mock() {
        let c = Config::default();
        assert!(c.network && c.drive_sound && c.bios_intro && c.exit_combo_enabled());
        assert_eq!(c.aspect, AspectMode::FourThreeConsole);
        assert_eq!((c.width, c.height), (1920, 1080));
        assert!(c.curve && c.composite && !c.scanlines && !c.zaparoo_mode);
    }

    #[test]
    fn zaparoo_mode_disables_exit_combo() {
        let c = Config::parse("zaparoo_mode = on\n");
        assert!(c.zaparoo_mode);
        assert!(!c.exit_combo_enabled());
    }

    #[test]
    fn roundtrip() {
        let c = Config {
            network: false,
            aspect: AspectMode::Stretched,
            width: 1280,
            height: 720,
            zaparoo_mode: true,
            show_stats: true,
            curve: true,
            scanlines: true,
            composite: true,
            drive_sound: false,
            bios_intro: false,
            bios: Some("SCPH1001.BIN".into()),
            update_url: Some("http://mac.local:8000/manifest.json".into()),
        };
        assert_eq!(Config::parse(&c.to_string()), c);
    }

    #[test]
    fn bad_values_keep_defaults() {
        let c = Config::parse("network = talvez\naspect=16:9\nfoo=bar\nlixo\nbios = ../x\n");
        assert_eq!(c, Config::default());
    }
}
