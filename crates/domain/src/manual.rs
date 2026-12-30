//! O manual do jogo em imagens, uma pasta por jogo em
//! `assets/manual/<nome do jogo>/` com uma imagem por página
//! (`001.jpg`, `002.jpg`...), lidas em ordem natural (`2` antes de `10`).
//! Aceita JPEG, PNG e BMP. Também vale um arquivo só (`<nome>.jpg`) como
//! manual de uma página. O nome é o da ROM sem a extensão; se não houver,
//! vale o mesmo nome sem os sufixos entre parênteses, do último para o
//! primeiro (`Game (USA) (Rev 1)` → `Game (USA)` → `Game`).
//!
//! Um jogo em `.poly` traz o manual dentro dele (`manual/001.jpg`... ou
//! `manual.jpg`), e esse vale antes da pasta `assets/`. Sem imagens,
//! vale o `manual.pdf` do PolystnX: volta como um caminho só, e o app conta
//! e desenha as páginas dele.

use std::path::{Path, PathBuf};

const EXTS: &[&str] = &["jpg", "jpeg", "png", "bmp"];
/// Um manual num arquivo só: uma imagem ou o PDF.
const SINGLE: &[&str] = &["jpg", "jpeg", "png", "bmp", "pdf"];

fn is_image(p: &Path) -> bool {
    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    // `._x.jpg` e afins: o que o macOS espalha pelos compartilhamentos.
    !name.starts_with('.')
        && p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// O nome (de arquivo ou de asset do `.poly`) é de uma página em imagem?
pub fn is_page_name(name: &str) -> bool {
    is_image(Path::new(name))
}

/// Chave de ordenação natural: blocos de dígitos comparam como número.
fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let lower = s.to_lowercase();
    let mut chars = lower.chars().peekable();
    while let Some(&c) = chars.peek() {
        let mut run = String::new();
        let digit = c.is_ascii_digit();
        while let Some(&c) = chars.peek() {
            if c.is_ascii_digit() != digit {
                break;
            }
            run.push(c);
            chars.next();
        }
        if digit {
            out.push((0, run.parse().unwrap_or(u64::MAX), run));
        } else {
            out.push((1, 0, run));
        }
    }
    out
}

/// Nomes a tentar: o stem inteiro e depois sem cada sufixo ` (...)`.
fn candidates(stem: &str) -> Vec<String> {
    let mut out = vec![stem.to_string()];
    let mut cur = stem.to_string();
    while cur.ends_with(')') {
        match cur.rfind(" (") {
            Some(i) => {
                cur.truncate(i);
                out.push(cur.clone());
            }
            None => break,
        }
    }
    out
}

/// As páginas do manual de `game`, em ordem; `None` sem manual.
pub fn find_manual(media_root: &Path, game: &Path) -> Option<Vec<PathBuf>> {
    let mut inside = crate::media::poly_pages(game);
    if !inside.is_empty() {
        inside.sort_by_key(|p| natural_key(p.file_name().and_then(|n| n.to_str()).unwrap_or("")));
        return Some(inside);
    }
    if let Some(one) = crate::media::poly_asset(game, "manual", SINGLE) {
        return Some(vec![one]);
    }
    let stem = game.file_stem()?.to_str()?;
    let dir = media_root.join("manual");
    for cand in candidates(stem) {
        let folder = dir.join(&cand);
        if folder.is_dir() {
            let mut pages: Vec<PathBuf> = std::fs::read_dir(&folder)
                .ok()?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file() && is_image(p))
                .collect();
            if !pages.is_empty() {
                pages.sort_by_key(|p| natural_key(p.file_name().and_then(|n| n.to_str()).unwrap_or("")));
                return Some(pages);
            }
        }
        for ext in SINGLE {
            let single = dir.join(format!("{cand}.{ext}"));
            if single.is_file() {
                return Some(vec![single]);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("polystnx-manual-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn pages_in_natural_order_skipping_junk() {
        let root = tmp("order");
        let dir = root.join("manual/Aladdin (USA)");
        fs::create_dir_all(&dir).unwrap();
        for n in ["10.jpg", "2.jpg", "1.PNG", "._1.jpg", "notas.txt", ".DS_Store"] {
            fs::write(dir.join(n), b"").unwrap();
        }
        let pages = find_manual(&root, Path::new("/roms/Aladdin (USA).chd")).unwrap();
        let names: Vec<_> = pages.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["1.PNG", "2.jpg", "10.jpg"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn falls_back_to_name_without_suffixes_and_single_file() {
        let root = tmp("fallback");
        fs::create_dir_all(root.join("manual/Game (USA)")).unwrap();
        fs::write(root.join("manual/Game (USA)/001.jpg"), b"").unwrap();
        fs::write(root.join("manual/Solo.png"), b"").unwrap();
        let g = find_manual(&root, Path::new("Game (USA) (Rev 1).chd")).unwrap();
        assert_eq!(g.len(), 1);
        let s = find_manual(&root, Path::new("Solo (Japan).chd")).unwrap();
        assert!(s[0].ends_with("Solo.png"));
        assert!(find_manual(&root, Path::new("Nada.chd")).is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_poly_brings_its_own_manual() {
        let root = tmp("poly");
        fs::create_dir_all(root.join("manual/Game (USA)")).unwrap();
        fs::write(root.join("manual/Game (USA)/001.jpg"), b"").unwrap();
        let game = root.join("Game (USA).poly");
        let mut b = crate::poly::test_builder(&root, 1);
        for n in ["manual/10.jpg", "manual/2.jpg", "manual/leia.txt"] {
            b.asset(n, b"p".to_vec()).unwrap();
        }
        b.write(&game).unwrap();
        let pages = find_manual(&root, &game).unwrap();
        assert_eq!(pages, [game.join("manual/2.jpg"), game.join("manual/10.jpg")]);
        let _ = fs::remove_dir_all(&root);
    }
}
