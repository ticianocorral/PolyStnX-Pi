//! A arte de cada jogo (capa, contracapa, CD e logo): de dentro do `.poly`,
//! se ele tiver, ou de `assets/<tipo>/<nome do jogo>.png|jpg`.
//!
//! Um caminho **virtual** (`Tekken 3 (USA).poly/cover.png`) aponta para um
//! asset do contêiner. Assim o resto do sistema segue passando `PathBuf`, e
//! só quem lê bytes pergunta aqui.

use std::path::{Path, PathBuf};

use crate::{is_poly, Poly};

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Art {
    Cover,
    Back,
    Disc,
    Logo,
}

impl Art {
    pub const ALL: [Art; 4] = [Art::Cover, Art::Back, Art::Disc, Art::Logo];

    /// O nome dentro do `.poly` e a pasta em `assets/` (os do PolystnX).
    pub fn name(self) -> &'static str {
        match self {
            Art::Cover => "cover",
            Art::Back => "backcover",
            Art::Disc => "disc",
            Art::Logo => "logo",
        }
    }
}

/// `(arquivo .poly, asset)` quando `path` aponta para dentro de um `.poly`.
pub fn split(path: &Path) -> Option<(PathBuf, String)> {
    let file = path.ancestors().skip(1).find(|p| is_poly(p) && p.is_file())?;
    let parts: Vec<&str> = path.strip_prefix(file).ok()?.iter().map(|c| c.to_str()).collect::<Option<_>>()?;
    Some((file.to_path_buf(), parts.join("/")))
}

/// `fs::read` que também lê de dentro de um `.poly`.
pub fn read_path(path: &Path) -> std::io::Result<Vec<u8>> {
    let Some((file, name)) = split(path) else {
        return std::fs::read(path);
    };
    let p = Poly::open(&file).map_err(std::io::Error::other)?;
    let e = p.asset(&name).ok_or(std::io::ErrorKind::NotFound)?;
    p.read(e).map_err(std::io::Error::other)
}

/// O asset `<name>.<uma das exts>` do `.poly`, como caminho virtual.
pub(crate) fn poly_asset(game: &Path, name: &str, exts: &[&str]) -> Option<PathBuf> {
    if !is_poly(game) {
        return None;
    }
    let p = Poly::open(game).ok()?;
    exts.iter().map(|ext| format!("{name}.{ext}")).find(|n| p.asset(n).is_some()).map(|n| game.join(n))
}

/// As páginas do manual em imagens de dentro do `.poly`, fora de ordem.
pub(crate) fn poly_pages(game: &Path) -> Vec<PathBuf> {
    if !is_poly(game) {
        return Vec::new();
    }
    let Ok(p) = Poly::open(game) else {
        return Vec::new();
    };
    p.entries()
        .iter()
        .filter(|e| e.name.starts_with("manual/") && p.asset(&e.name).is_some())
        .filter(|e| crate::manual::is_page_name(&e.name))
        .map(|e| game.join(&e.name))
        .collect()
}

/// A arte `kind` de `game`, se existir.
pub fn art_path(media_root: &Path, game: &Path, kind: Art) -> Option<PathBuf> {
    poly_asset(game, kind.name(), IMAGE_EXTS).or_else(|| {
        let dir = media_root.join(kind.name());
        let stem = crate::stem(game);
        IMAGE_EXTS.iter().map(|ext| dir.join(format!("{stem}.{ext}"))).find(|p| p.is_file())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_poly_supplies_its_own_art_before_assets() {
        let root = std::env::temp_dir().join(format!("polystnx-media-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("cover")).unwrap();
        fs::create_dir_all(root.join("logo")).unwrap();
        fs::write(root.join("cover/J (USA).png"), b"fora").unwrap();
        fs::write(root.join("logo/J (USA).jpg"), b"logo").unwrap();
        let game = root.join("J (USA).poly");
        let mut b = crate::poly::test_builder(&root, 1);
        b.asset("cover.jpg", b"dentro".to_vec()).unwrap();
        b.write(&game).unwrap();
        let cover = art_path(&root, &game, Art::Cover).unwrap();
        assert_eq!(cover, game.join("cover.jpg"));
        assert_eq!(read_path(&cover).unwrap(), b"dentro");
        assert_eq!(art_path(&root, &game, Art::Logo), Some(root.join("logo/J (USA).jpg")));
        assert_eq!(art_path(&root, &game, Art::Disc), None);
        // O mesmo jogo solto usa só a pasta.
        assert_eq!(art_path(&root, Path::new("/r/J (USA).chd"), Art::Cover), Some(root.join("cover/J (USA).png")));
        assert!(read_path(&game.join("nada.png")).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
