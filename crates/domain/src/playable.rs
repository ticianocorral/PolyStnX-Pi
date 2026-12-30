//! O que o core abre para cada jogo. Um `.chd` e um `.m3u` são eles mesmos;
//! um `.poly` de um disco também, porque começa com o CHD. Com vários, um
//! `.m3u` aponta para o byte em que cada disco começa dentro do `.poly`
//! (`jogo.poly#1234`, o nosso ajuste no PCSX-ReARMed): nada é extraído, são
//! centenas de MB por disco.

use std::io;
use std::path::{Path, PathBuf};

use crate::{fsutil::write_atomic, is_poly, Poly};

pub fn playable(game: &Path, cache: &Path) -> io::Result<PathBuf> {
    if !is_poly(game) {
        return Ok(game.to_path_buf());
    }
    let p = Poly::open(game).map_err(io::Error::other)?;
    let discs = p.discs();
    if discs.len() < 2 {
        return Ok(game.to_path_buf());
    }
    let game = std::fs::canonicalize(game)?;
    let list: String = discs
        .iter()
        .map(|d| match d.offset {
            0 => format!("{}\n", game.display()),
            at => format!("{}#{at}\n", game.display()),
        })
        .collect();
    std::fs::create_dir_all(cache)?;
    let m3u = cache.join("discos.m3u");
    write_atomic(&m3u, list)?;
    Ok(m3u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_discs_become_a_playlist_of_offsets() {
        let d = std::env::temp_dir().join(format!("polystnx-playable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let one = d.join("um.poly");
        crate::poly::test_builder(&d, 1).write(&one).unwrap();
        assert_eq!(playable(&one, &d.join("cache")).unwrap(), one);
        assert_eq!(playable(Path::new("/r/x.chd"), &d).unwrap(), Path::new("/r/x.chd"));

        let three = d.join("três discos.poly");
        crate::poly::test_builder(&d, 3).write(&three).unwrap();
        let m3u = playable(&three, &d.join("cache")).unwrap();
        let text = std::fs::read_to_string(m3u).unwrap();
        let bytes = std::fs::read(&three).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].ends_with(".poly"));
        for (n, l) in lines.iter().enumerate().skip(1) {
            let at: usize = l.rsplit_once('#').unwrap().1.parse().unwrap();
            assert_eq!(&bytes[at..at + 8], b"MComprHD");
            assert_eq!(bytes[at + 8], n as u8 + 1);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
