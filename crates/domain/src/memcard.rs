//! Leitura e gestão de memory cards PSX (`.mcr`, 128 KB), vindo do PolystnX. O formato: 16 blocos de 8 KB, cada
//! bloco 64 quadros de 128 bytes. O bloco 0 é o cabeçalho ("MC" + strings
//! da Sony) e os seus quadros 1..15 são o DIRETÓRIO: 128 bytes por slot —
//! estado (livre/apagado/em uso), código de produto e título. O bloco de
//! cada save repete o título no seu quadro 0 e traz a paleta (16 cores
//! RGB555) + os ícones 16×16 4bpp nos quadros 1..3.

use std::path::{Path, PathBuf};

/// Tamanho canônico do card: 16 blocos × 8 KB.
pub const CARD_SIZE: usize = 131_072;
const BLOCK: usize = 8_192;
const FRAME: usize = 128;

/// Um save dentro do card (um "bloco" do diretório).
#[derive(Debug, Clone, PartialEq)]
pub struct CardSave {
    /// Título do save (campo SJIS do card — na prática quase sempre ASCII;
    /// bytes inválidos caem no código de produto).
    pub title: String,
    /// Código de produto ("SCUS-94163") ou identificador do save.
    pub product: String,
    /// Os quadros do ícone (de 1 a 3), 16×16 em RGBA. Vazio se o save não
    /// tem ícone.
    pub icons: Vec<Vec<u8>>,
    /// Os blocos que o save ocupa (1..=15), na ordem da cadeia.
    pub blocks: Vec<u8>,
}

/// O retrato de um card.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CardInfo {
    /// Quantos dos 15 slots de save estão em uso.
    pub used: u8,
    /// Os saves, na ordem do diretório.
    pub saves: Vec<CardSave>,
}

/// Quantos slots de save estão em uso num card (ou num SRAM cru de 128 KB)
/// — a MESMA regra do [`inspect`]: (00 00) fresco, A0 formatado-livre,
/// (51 51) apagado, (FF FF) fim de cadeia; QUALQUER outro magic, inclusive
/// o (51 00) do Tekken 3, é slot EM USO. O runner usa isso para o sync do
/// card (o contador antigo tratava 51 00 como livre e "perdia" saves).
pub fn used_slots(bytes: &[u8]) -> u8 {
    if bytes.len() < CARD_SIZE {
        return 0;
    }
    (1..=15usize)
        .filter(|slot| {
            let (b0, b1) = (bytes[slot * FRAME], bytes[slot * FRAME + 1]);
            !((b0 == 0 && b1 == 0)
                || b0 == 0xA0
                || (b0 == 0x51 && b1 == 0x51)
                || (b0 == 0xFF && b1 == 0xFF))
        })
        .count() as u8
}

/// Lê e interpreta um card. `None` se o arquivo não é um card válido
/// (tamanho errado ou sem o "MC" mágico do bloco 0).
pub fn inspect(path: &Path) -> Option<CardInfo> {
    parse(&std::fs::read(path).ok()?)
}

/// O mesmo, dos bytes (o card dentro do core).
pub fn parse(bytes: &[u8]) -> Option<CardInfo> {
    if bytes.len() != CARD_SIZE || &bytes[0..2] != b"MC" {
        return None;
    }
    let mut saves = Vec::new();
    let mut chained = [false; 16];
    for slot in 1..=15usize {
        // O quadro `slot` do bloco 0 é a entrada de diretório do slot.
        let dir = &bytes[slot * FRAME..(slot + 1) * FRAME];
        let (b0, b1) = (dir[0], dir[1]);
        // Livre: (00 00) card fresco, (A0 00) formatado-vazio (o padrão da
        // BIOS do Rearmed ao formatar), (51 51) apagado-fresco, (FF FF)
        // fim-de-cadeia. QUALQUER outro magic = em uso — o Tekken 3, por
        // exemplo, grava os saves com (51 00) e a BIOS lê normalmente (o
        // filtro antigo tratava 0x51 como apagado universal e os saves do
        // Tekken desapareciam do seletor).
        if (b0 == 0 && b1 == 0)
            || b0 == 0xA0
            || (b0 == 0x51 && b1 == 0x51)
            || (b0 == 0xFF && b1 == 0xFF)
            // Apagado pelo gerenciador da BIOS.
            || ((0xA1..=0xA3).contains(&b0) && b1 == 0)
            // Continuação de um save que já entrou na lista.
            || chained[slot]
        {
            continue;
        }
        let blocks = chain(bytes, slot);
        for &b in &blocks {
            chained[b as usize] = true;
        }
        let save = &bytes[slot * BLOCK..(slot + 1) * BLOCK];
        let head = &save[0..FRAME];
        // Um slot em uso tem conteúdo no quadro 0 do seu bloco (título,
        // produto, paleta) — guarda contra entradas órfãs.
        if head.iter().skip(8).all(|&b| b == 0) {
            continue;
        }
        // O save de verdade abre com "SC": o título vem logo depois (até 32
        // letras Shift-JIS) e o código do jogo está no nome do arquivo, no
        // diretório ("BASLUS-00402...").
        let real = &head[0..2] == b"SC";
        let real_title = if real {
            shift_jis_title(&head[0x04..0x44])
        } else {
            String::new()
        };
        let real_code = if real {
            readable(trim_ascii(&dir[0x0A..0x1E]))
                .chars()
                .skip(2)
                .take(10)
                .collect()
        } else {
            String::new()
        };
        // Título/produto em ASCII (jogos ocidentais) OU Shift-JIS (jogos
        // japoneses gravam SJIS mesmo em discos US — o Tekken 3 grava até o
        // CÓDIGO de produto em full-width: "ＥＫＫＥＮ　...").
        let code = readable(trim_ascii(&head[0x08..0x14]));
        let sjis_code = shift_jis_title(&head[0x08..0x14]);
        let code = if !code.is_empty() {
            code
        } else if !sjis_code.is_empty() {
            sjis_code
        } else {
            trim_ascii(&head[0x14..0x1C])
        };
        let ident = trim_ascii(&head[0x14..0x1C]);
        let ascii = readable(trim_ascii(&head[0x1C..0x38]));
        let sjis = shift_jis_title(&head[0x1C..0x38]);
        let title = if !ascii.is_empty() {
            ascii
        } else if !sjis.is_empty() {
            sjis
        } else {
            code.clone()
        };
        let product = if code.is_empty() { ident } else { code };
        saves.push(CardSave {
            title: if real_title.is_empty() {
                title
            } else {
                real_title
            },
            product: if real_code.is_empty() {
                product
            } else {
                real_code
            },
            icons: decode_icons(head, save),
            blocks,
        });
    }
    Some(CardInfo {
        used: saves.iter().map(|s| s.blocks.len() as u8).sum(),
        saves,
    })
}

/// Os blocos do save que começa em `first`, seguindo os ponteiros do
/// diretório. Só entram continuações de verdade (0x52 no meio, 0x53 no fim),
/// então um ponteiro sem sentido encerra a cadeia.
fn chain(card: &[u8], first: usize) -> Vec<u8> {
    let mut blocks = vec![first as u8];
    let mut at = first;
    while blocks.len() < 15 {
        let dir = &card[at * FRAME..(at + 1) * FRAME];
        let next = u16::from_le_bytes([dir[0x08], dir[0x09]]) as usize + 1;
        if next > 15 || blocks.contains(&(next as u8)) {
            break;
        }
        if !matches!(card[next * FRAME], 0x52 | 0x53) {
            break;
        }
        blocks.push(next as u8);
        at = next;
    }
    blocks
}

/// "bloco 1", "blocos 1 a 3", "blocos 2, 5 e 9".
pub fn blocks_label(blocks: &[u8]) -> String {
    match blocks {
        [] => String::new(),
        [b] => format!("bloco {b}"),
        [a, .., z] if blocks.windows(2).all(|w| w[1] == w[0] + 1) && blocks.len() > 2 => {
            format!("blocos {a} a {z}")
        }
        [head @ .., z] => {
            let head: Vec<String> = head.iter().map(u8::to_string).collect();
            format!("blocos {} e {z}", head.join(", "))
        }
    }
}

/// O memory card de `game`: um por jogo, o mesmo para todos os discos, com
/// 15 blocos, no formato `.mcr` que os outros emuladores também leem.
pub fn card_path(save_dir: &Path, game: &Path) -> PathBuf {
    save_dir.join(format!("{}.mcr", crate::stem(game)))
}

fn checksum(card: &mut [u8], frame: usize) {
    let at = frame * FRAME;
    card[at + 127] = card[at..at + 127].iter().fold(0, |a, b| a ^ b);
}

/// Deixa a entrada `slot` do diretório livre, como a BIOS formata.
fn free_slot(card: &mut [u8], slot: usize) {
    let at = slot * FRAME;
    card[at..at + FRAME].fill(0);
    card[at] = 0xA0;
    card[at + 8..at + 10].copy_from_slice(&[0xFF, 0xFF]);
    checksum(card, slot);
}

/// Um card formatado e vazio, igual ao que o PCSX-ReARMed cria.
pub fn blank() -> Vec<u8> {
    let mut card = vec![0u8; CARD_SIZE];
    card[0..2].copy_from_slice(b"MC");
    checksum(&mut card, 0);
    for slot in 1..=15 {
        free_slot(&mut card, slot);
    }
    // A lista de setores com defeito: nenhum.
    for frame in 16..36 {
        let at = frame * FRAME;
        card[at..at + 4].fill(0xFF);
        card[at + 8..at + 10].fill(0xFF);
    }
    card
}

/// Apaga o save que ocupa `blocks`: só as entradas dele no diretório e o
/// conteúdo dos blocos; os outros saves não mudam um byte.
pub fn erase(card: &mut [u8], blocks: &[u8]) {
    if card.len() < CARD_SIZE {
        return;
    }
    for &b in blocks.iter().filter(|b| (1..=15).contains(*b)) {
        free_slot(card, b as usize);
        card[b as usize * BLOCK..(b as usize + 1) * BLOCK].fill(0);
    }
}

/// O core pode gravar `now` por cima de `dest`? Não, se o arquivo existe e
/// não é um card legível (gravar destruiria o que houver nele).
pub fn can_write(dest: &Path) -> bool {
    match std::fs::read(dest) {
        Ok(b) => b.len() == CARD_SIZE && &b[0..2] == b"MC",
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

fn trim_ascii(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let trimmed: &[u8] = bytes[..end].strip_suffix(b" ").unwrap_or(&bytes[..end]);
    String::from_utf8_lossy(trimmed).into_owned()
}

/// Título gravado em Shift-JIS (jogos japoneses/europeus com saves JP),
/// decodificado para a UI. Vazio se os bytes não formarem SJIS razoável
/// (títulos ASCII caem no `readable` antes de chegarem aqui).
fn shift_jis_title(bytes: &[u8]) -> String {
    let trimmed: &[u8] = {
        let end = bytes
            .iter()
            .rposition(|b| *b != 0 && *b != 0x20 && *b != 0x81 && *b != 0x40)
            .map_or(0, |p| p + 1);
        &bytes[..end]
    };
    // Full-width → ASCII já na decodificação: jogos JP gravam títulos e
    // códigos na meia-largura japonesa (ＴＨＥ　ＢＡＴＴＬＥ, o Tekken 3
    // até o código de produto) — o fonte da UI não tem glifo pra esses
    // caracteres e cada um aparecia como "?" no modal de saves.
    let decoded = normalize_fullwidth(encoding_rs::SHIFT_JIS.decode(trimmed).0.into_owned());
    let cleaned = decoded.trim().to_string();
    // SJIS decodifica quase qualquer coisa: aceita só se ficou razoável
    // (sem os losangos de substituição em excesso).
    let bad = cleaned.matches('\u{FFFD}').count();
    if !cleaned.is_empty() && bad * 4 <= cleaned.chars().count() {
        cleaned
    } else {
        String::new()
    }
}

/// Forma full-width (Ｆｕｌｌｗｉｄｔｈ) → ASCII: o bloco U+FF01..U+FF5E
/// é o espelho fixo do ASCII (Ａ→A, １→1) e o U+3000 é o espaço largo.
fn normalize_fullwidth(s: String) -> String {
    s.chars()
        .map(|c| match c {
            '\u{3000}' => ' ',
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        })
        .collect()
}

/// SJIS cai mal em UTF-8: só aceita título ASCII imprimível; o resto vira
/// vazio e o chamador usa o código de produto no lugar.
fn readable(s: String) -> String {
    let ok = !s.is_empty() && s.chars().all(|c| c.is_ascii_graphic() || c == ' ');
    if ok {
        s
    } else {
        String::new()
    }
}

/// Os quadros do ícone: o byte 2 do cabeçalho diz quantos (0x11 a 0x13).
/// Um quadro só: ícone parado.
fn decode_icons(head: &[u8], save: &[u8]) -> Vec<Vec<u8>> {
    let frames = match head[2] {
        n @ 0x11..=0x13 => (n & 0xF) as usize,
        _ => 1,
    };
    (0..frames).map_while(|n| decode_icon(head, save, n)).collect()
}

/// Decodifica um quadro do ícone do save: paleta RGB555 de 16 cores no quadro
/// 0 (0x60..0x80; o vermelho nos bits baixos) e o bitmap 4bpp 16×16 no
/// quadro 1, com o pixel da esquerda no meio byte baixo. A cor 0 é
/// transparente, como no hardware.
fn decode_icon(head: &[u8], save: &[u8], n: usize) -> Option<Vec<u8>> {
    let mut palette = [0u16; 16];
    for (i, c) in palette.iter_mut().enumerate() {
        let at = 0x60 + i * 2;
        if at + 1 >= head.len() {
            return None;
        }
        *c = u16::from_le_bytes([head[at], head[at + 1]]);
    }
    if palette.iter().all(|&c| c == 0) {
        return None; // save sem ícone
    }
    let bitmap = &save[FRAME * (n + 1)..FRAME * (n + 2)];
    let mut rgba = vec![0u8; 16 * 16 * 4];
    for px in 0..256usize {
        let v = palette[((bitmap[px / 2] >> if px % 2 == 0 { 0 } else { 4 }) & 0xF) as usize];
        let (r, g, b) = (
            (v & 0x1F) as u32,
            ((v >> 5) & 0x1F) as u32,
            ((v >> 10) & 0x1F) as u32,
        );
        let a = if v == 0 { 0 } else { 255 };
        let at = px * 4;
        rgba[at] = (r * 255 / 31) as u8;
        rgba[at + 1] = (g * 255 / 31) as u8;
        rgba[at + 2] = (b * 255 / 31) as u8;
        rgba[at + 3] = a;
    }
    Some(rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um card sintético com um save (título, produto, paleta e ícone) —
    /// a base da validação do `inspect`.
    fn card_with_one_save() -> Vec<u8> {
        let mut card = vec![0u8; CARD_SIZE];
        card[0..2].copy_from_slice(b"MC");
        // diretório do slot 1: 54 51 = em uso
        card[FRAME] = 0x54;
        card[FRAME + 1] = 0x51;
        let block_at = BLOCK;
        card[block_at + 0x08..block_at + 0x08 + 10].copy_from_slice(b"SLUS-00879");
        card[block_at + 0x1C..block_at + 0x1C + 17].copy_from_slice(b"FINAL FANTASY VII");
        // paleta: 16 cinzas (a 0 com o bit STP = preto opaco)
        for i in 0..16u16 {
            let v = if i == 0 {
                0x8000
            } else {
                (i << 10) | (i << 5) | i
            };
            card[block_at + 0x60 + (i as usize) * 2] = (v & 0xFF) as u8;
            card[block_at + 0x61 + (i as usize) * 2] = (v >> 8) as u8;
        }
        // ícone: índice crescente 1..16
        for (px, b) in card[block_at + FRAME..block_at + FRAME + 128]
            .iter_mut()
            .enumerate()
        {
            *b = ((px % 8) as u8) << 4 | ((px + 4) % 8) as u8;
        }
        card
    }

    #[test]
    fn inspect_extracts_title_product_and_icon() {
        let dir = std::env::temp_dir().join(format!("mc-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Teste.mcr");
        std::fs::write(&path, card_with_one_save()).unwrap();

        let info = inspect(&path).expect("card válido");
        assert_eq!(info.used, 1);
        let save = &info.saves[0];
        assert_eq!(save.title, "FINAL FANTASY VII");
        assert_eq!(save.product, "SLUS-00879");
        let icon = save.icons.first().expect("ícone decodificado");
        assert_eq!(icon.len(), 16 * 16 * 4);
        // opaco em todo lugar (nenhuma cor 0 na paleta)
        assert!(icon.chunks(4).all(|c| c[3] == 255));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn inspect_rejects_garbage() {
        let dir = std::env::temp_dir().join(format!("mc-test2-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lixo.mcr");
        std::fs::write(&path, b"a").unwrap();
        assert!(inspect(&path).is_none());
        // 128 KB sem o "MC" mágico: rejeitado também
        let path = dir.join("sem-mc.mcr");
        std::fs::write(&path, vec![0u8; CARD_SIZE]).unwrap();
        assert!(inspect(&path).is_none());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn blank_formatted_card_counts_as_empty() {
        // O par que a trava de sincronização do runner distingue: card
        // FORMATADO em branco (a BIOS do Rearmed formata com A0 00 em todos
        // os slots — "sem card" pro jogo, mas é um card válido) tem
        // `used == 0`; qualquer save real (o Tekken grava 51 00) conta como
        // em uso. Escrever o primeiro por cima do segundo era o apagão.
        let dir = std::env::temp_dir().join(format!("mc-test4-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let mut blank = vec![0u8; CARD_SIZE];
        blank[0..2].copy_from_slice(b"MC");
        for slot in 1..=15usize {
            blank[slot * FRAME] = 0xA0;
        }
        let path = dir.join("vazio.mcr");
        std::fs::write(&path, &blank).unwrap();
        assert_eq!(inspect(&path).expect("válido").used, 0);

        // Tekken 3: entrada de diretório (51 00) — em uso, NÃO é apagado.
        let mut tekken = blank.clone();
        tekken[FRAME] = 0x51;
        tekken[FRAME + 1] = 0x00;
        let block_at = BLOCK;
        tekken[block_at + 0x08..block_at + 0x08 + 10].copy_from_slice(b"SLUS-01344");
        let path = dir.join("tekken.mcr");
        std::fs::write(&path, &tekken).unwrap();
        assert_eq!(inspect(&path).expect("válido").used, 1);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn tekken_fullwidth_sjis_reads_as_ascii() {
        // O Tekken 3 grava título e código na meia-largura japonesa
        // (ＴＨＥ　ＢＡＴＴＬＥ) — decodificados, os caracteres não têm
        // glifo no fonte da UI e apareciam como "????????????" no modal.
        // A normalização full-width → ASCII é o que o usuário lê.
        let dir = std::env::temp_dir().join(format!("mc-test5-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();

        let mut card = vec![0u8; CARD_SIZE];
        card[0..2].copy_from_slice(b"MC");
        // slot 1 EM USO (51 00 — a regra do used_slots/inspect) e corpo
        // preenchido como um save real.
        card[FRAME] = 0x51;
        card[FRAME + 1] = 0x00;
        let (title_sjis, _enc, _had) =
            encoding_rs::SHIFT_JIS.encode("ＴＨＥ　ＢＡＴＴＬＥ　ＢＥＧ");
        let (code_sjis, _, _) = encoding_rs::SHIFT_JIS.encode("ＥＫＫＥＮ");
        let block_at = BLOCK;
        card[block_at + 0x08..block_at + 0x08 + code_sjis.len()].copy_from_slice(&code_sjis);
        card[block_at + 0x1C..block_at + 0x1C + title_sjis.len()].copy_from_slice(&title_sjis);
        let path = dir.join("tekken.mcr");
        std::fs::write(&path, &card).unwrap();

        let info = inspect(&path).expect("válido");
        assert_eq!(info.used, 1);
        assert_eq!(info.saves[0].title, "THE BATTLE BEG");
        assert_eq!(info.saves[0].product, "EKKEN");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_real_save_spans_its_chain_and_keeps_its_colors() {
        let dir = std::env::temp_dir().join(format!("mc-test-chain-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut card = vec![0u8; CARD_SIZE];
        card[0..2].copy_from_slice(b"MC");
        for slot in 1..=15usize {
            card[slot * FRAME] = 0xA0;
        }
        // Um save de 3 blocos: 1 -> 2 -> 5 (ponteiros contam a partir de 0).
        for (slot, state, next) in [(1usize, 0x51u8, 1u16), (2, 0x52, 4), (5, 0x53, 0xFFFF)] {
            card[slot * FRAME] = state;
            card[slot * FRAME + 8..slot * FRAME + 10].copy_from_slice(&next.to_le_bytes());
            card[slot * BLOCK..(slot + 1) * BLOCK].fill(0x11);
        }
        card[FRAME + 0x0A..FRAME + 0x0A + 19].copy_from_slice(b"BASLUS-00402TEKKEN3");
        // Um save apagado não conta.
        card[7 * FRAME] = 0xA1;
        card[7 * BLOCK..8 * BLOCK].fill(0x22);
        let (title, _, _) = encoding_rs::SHIFT_JIS.encode("ＴＥＫＫＥＮ　３");
        card[BLOCK..BLOCK + FRAME].fill(0);
        card[BLOCK..BLOCK + 2].copy_from_slice(b"SC");
        card[BLOCK + 4..BLOCK + 4 + title.len()].copy_from_slice(&title);
        // Cor 1 = vermelho puro; o pixel da esquerda usa a cor 1, o vizinho a 0.
        card[BLOCK + 0x62..BLOCK + 0x64].copy_from_slice(&0x001Fu16.to_le_bytes());
        card[BLOCK + FRAME] = 0x01;
        let path = dir.join("t3.mcr");
        std::fs::write(&path, &card).unwrap();

        let info = inspect(&path).expect("válido");
        assert_eq!((info.used, info.saves.len()), (3, 1));
        let save = &info.saves[0];
        assert_eq!(save.title, "TEKKEN 3");
        assert_eq!(save.product, "SLUS-00402");
        assert_eq!(save.blocks, [1, 2, 5]);
        let icon = &save.icons[0];
        assert_eq!(&icon[0..4], &[255, 0, 0, 255]);
        assert_eq!(icon[7], 0);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn blocks_read_like_a_sentence() {
        assert_eq!(blocks_label(&[4]), "bloco 4");
        assert_eq!(blocks_label(&[1, 2]), "blocos 1 e 2");
        assert_eq!(blocks_label(&[1, 2, 3]), "blocos 1 a 3");
        assert_eq!(blocks_label(&[1, 2, 5]), "blocos 1, 2 e 5");
    }

    #[test]
    fn erasing_one_save_leaves_the_others_alone() {
        let mut card = blank();
        assert_eq!(parse(&card).unwrap().used, 0);
        for slot in [1usize, 2, 3] {
            card[slot * FRAME] = 0x51;
            card[slot * FRAME + 8..slot * FRAME + 10].fill(0xFF);
            card[slot * BLOCK..(slot + 1) * BLOCK].fill(slot as u8);
            card[slot * BLOCK..slot * BLOCK + 2].copy_from_slice(b"SC");
        }
        let before = card.clone();
        erase(&mut card, &[2]);
        assert_eq!(used_slots(&card), 2);
        for keep in [1usize, 3] {
            assert_eq!(card[keep * FRAME..(keep + 1) * FRAME], before[keep * FRAME..(keep + 1) * FRAME]);
            assert_eq!(card[keep * BLOCK..(keep + 1) * BLOCK], before[keep * BLOCK..(keep + 1) * BLOCK]);
        }
        erase(&mut card, &[1, 3]);
        assert_eq!(card, blank(), "tudo apagado = card novo");
    }

    #[test]
    fn foreign_files_are_never_overwritten() {
        let dir = std::env::temp_dir().join(format!("mc-foreign-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(can_write(&dir.join("novo.mcr")));
        std::fs::write(dir.join("dex.mcr"), vec![1u8; CARD_SIZE + 3904]).unwrap();
        assert!(!can_write(&dir.join("dex.mcr")));
        std::fs::write(dir.join("ok.mcr"), blank()).unwrap();
        assert!(can_write(&dir.join("ok.mcr")));
        assert_eq!(card_path(&dir, Path::new("/r/Tekken 3 (USA).poly")), dir.join("Tekken 3 (USA).mcr"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
