//! O barulho do leitor de CD, o mesmo do PolystnX: uma gravação em laço
//! (`assets/sfx/CREDITS.md`). Na tela do disco entrando ela toca enquanto o
//! jogo carrega; no jogo, quem manda é o leitor emulado, a cada busca e a
//! cada leitura.

use std::sync::OnceLock;

use polystnx_emulation::Drive;
use sdl3::audio::{AudioFormat, AudioSpec, AudioStreamOwner};

/// A gravação é mono, de 22.050 Hz.
const RATE: u32 = 22_050;
/// Bem abaixo do som do jogo (o do PolystnX).
const LOUD: f32 = 0.20;
/// Lendo música ou vídeo sem parar, o leitor de verdade quase não se ouve.
const SOFT: f32 = 0.05;
/// Quanto o volume anda por amostra de 22.050 Hz: ~150 ms de ponta a ponta.
const FADE: f32 = 1.0 / (0.15 * RATE as f32);

/// As amostras de um WAV nosso (PCM mono de 16 bits). Outro formato: `None`.
fn samples(wav: &[u8]) -> Option<Vec<i16>> {
    if wav.get(0..4)? != b"RIFF" || wav.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut at = 12;
    loop {
        let len = u32::from_le_bytes(wav.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        if wav.get(at..at + 4)? == b"data" {
            let end = (at + 8 + len).min(wav.len());
            return Some(wav[at + 8..end].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes(*c)).collect());
        }
        at += 8 + len + (len & 1);
    }
}

fn recording() -> &'static [i16] {
    static PCM: OnceLock<Vec<i16>> = OnceLock::new();
    PCM.get_or_init(|| samples(include_bytes!("../assets/sfx/cd_seek.wav")).unwrap_or_default())
}

/// O leitor durante o jogo, somado ao som do jogo (uma saída só).
#[derive(Debug, Default)]
pub struct DriveSound {
    /// Onde a gravação está, em amostras.
    pos: f64,
    level: f32,
}

impl DriveSound {
    /// Soma o leitor em `audio` (estéreo, `rate` Hz) conforme o que ele faz.
    pub fn mix(&mut self, audio: &mut [i16], rate: u32, drive: Drive) {
        let target = match drive {
            Drive::Stopped => 0.0,
            Drive::Streaming => SOFT / LOUD,
            Drive::Reading | Drive::Seeking => 1.0,
        };
        let pcm = recording();
        if pcm.is_empty() || (target == 0.0 && self.level == 0.0) {
            return;
        }
        let step = RATE as f64 / rate.max(1) as f64;
        let fade = FADE * step as f32;
        for pair in audio.as_chunks_mut::<2>().0 {
            self.level += (target - self.level).clamp(-fade, fade);
            let add = (pcm[self.pos as usize % pcm.len()] as f32 * self.level * LOUD) as i16;
            pair[0] = pair[0].saturating_add(add);
            pair[1] = pair[1].saturating_add(add);
            self.pos = (self.pos + step) % pcm.len() as f64;
        }
    }
}

/// O leitor na tela do disco entrando, com saída própria: abre junto com a
/// tela, em silêncio, para o áudio do HDMI já estar acordado.
#[derive(Default)]
pub struct Foley {
    stream: Option<AudioStreamOwner>,
    sound: DriveSound,
    tried: bool,
}

impl Foley {
    /// Chamado a cada quadro. `cue`: `None` fora da tela do disco entrando;
    /// `Some(true)` quando o leitor já está lendo.
    pub fn update(&mut self, audio: &sdl3::AudioSubsystem, cue: Option<bool>) {
        let Some(reading) = cue else {
            *self = Foley::default();
            return;
        };
        if !self.tried {
            self.tried = true;
            let spec = AudioSpec::new(Some(RATE as i32), Some(2), Some(AudioFormat::S16LE));
            self.stream = audio
                .default_playback_device()
                .open_device_stream(Some(&spec))
                .and_then(|st| st.resume().map(|_| st))
                .map_err(|e| log::warn!("sem som do leitor: {e}"))
                .ok();
        }
        let Some(st) = &self.stream else { return };
        // ~80 ms na fila.
        while st.queued_bytes().is_ok_and(|b| b < RATE as i32 * 4 * 80 / 1000) {
            let mut buf = [0i16; 2 * RATE as usize / 60];
            self.sound.mix(&mut buf, RATE, if reading { Drive::Reading } else { Drive::Stopped });
            if st.put_data_i16(&buf).is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loudness(s: &mut DriveSound, drive: Drive) -> f64 {
        // O mesmo trecho da gravação nas três medidas.
        s.pos = 0.0;
        let mut buf = vec![0i16; 44_100 * 2];
        s.mix(&mut buf, 44_100, drive);
        let tail = &buf[44_100..];
        (tail.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / tail.len() as f64).sqrt()
    }

    #[test]
    fn the_reader_follows_the_drive() {
        assert_eq!(samples(b"RIFF"), None);
        assert!(recording().len() > RATE as usize);
        let mut s = DriveSound::default();
        assert_eq!(loudness(&mut s, Drive::Stopped), 0.0);
        let loud = loudness(&mut s, Drive::Seeking);
        let soft = loudness(&mut s, Drive::Streaming);
        assert!(loud > 3.0 * soft && soft > 0.0, "{loud} {soft}");
        assert_eq!(loudness(&mut s, Drive::Stopped), 0.0);
    }

    #[test]
    fn it_adds_to_the_game_without_wrapping() {
        let mut s = DriveSound { pos: 0.0, level: 1.0 };
        let mut buf = vec![i16::MAX; 4000];
        s.mix(&mut buf, 44_100, Drive::Reading);
        assert!(buf.iter().all(|v| *v > 20_000));
    }
}
