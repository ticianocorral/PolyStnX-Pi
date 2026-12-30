//! A pasta de jogos vira a lista: `roms/<jogo>.poly`, `.chd` ou `.m3u`, tudo
//! na mesma pasta. Os CDs que um `.m3u` lista não aparecem soltos.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use crate::{disc, infos, is_poly, DiscId, InfosData, Poly};

/// As extensões aceitas, na ordem de preferência: o `.poly` traz a arte e o
/// manual, o `.m3u` junta os CDs, o `.chd` é um disco só.
pub const EXTS: [&str; 3] = ["poly", "m3u", "chd"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub path: PathBuf,
    /// O nome do arquivo sem a extensão e sem as marcas entre parênteses
    /// ("Tekken 3 (USA)" → "Tekken 3").
    pub title: String,
    /// Quantos CDs.
    pub discs: usize,
    /// Ano, editora, nota e tempos, da tabela pelo serial do disco.
    pub info: Option<InfosData>,
}

impl Game {
    /// Um jogo sem ler o disco (testes e cartões NFC fora da lista).
    pub fn bare(path: PathBuf) -> Game {
        Game { title: display_title(&path), path, discs: 1, info: None }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Library {
    pub games: Vec<Game>,
}

/// O que já se sabe de cada arquivo, para não abrir todos os CDs a cada
/// boot: nome, tamanho e data → serial. Um texto em `cache/seriais.txt`.
#[derive(Debug, Default)]
struct Serials {
    known: HashMap<String, String>,
    fresh: HashMap<String, String>,
}

fn file_key(path: &Path) -> Option<String> {
    let m = std::fs::metadata(path).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}|{}|{t}", path.file_name()?.to_str()?, m.len()))
}

impl Serials {
    fn load(path: Option<&Path>) -> Serials {
        let text = path.and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let known = text.lines().filter_map(|l| l.split_once('\t')).map(|(k, v)| (k.into(), v.into())).collect();
        Serials { known, fresh: HashMap::new() }
    }

    /// O serial de `game`; vazio se o disco não abre (tentado uma vez só).
    fn get(&mut self, game: &Path) -> String {
        let Some(key) = file_key(game) else {
            return String::new();
        };
        let serial = self.known.get(&key).cloned().unwrap_or_else(|| match DiscId::from_path(game) {
            Ok(id) => id.serial,
            Err(e) => {
                log::warn!("{}: {e}", game.display());
                String::new()
            }
        });
        self.fresh.insert(key, serial.clone());
        serial
    }

    fn save(&self, path: Option<&Path>) {
        let Some(path) = path.filter(|_| self.known != self.fresh) else {
            return;
        };
        let mut lines: Vec<String> = self.fresh.iter().map(|(k, v)| format!("{k}\t{v}\n")).collect();
        lines.sort();
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Err(e) = crate::fsutil::write_atomic(path, lines.concat()) {
            log::warn!("{}: {e}", path.display());
        }
    }
}

fn ext(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn is_hidden(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_none_or(|n| n.starts_with('.'))
}

/// Lê `root`. `cache`: onde os seriais ficam lembrados.
pub fn scan(root: &Path, cache: Option<&Path>) -> Library {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Library::default();
    };
    let files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| !is_hidden(p) && EXTS.contains(&ext(p).as_str()) && p.is_file())
        .collect();
    let playlists: HashMap<&PathBuf, Vec<PathBuf>> = files
        .iter()
        .filter(|p| ext(p) == "m3u")
        .map(|p| (p, disc::playlist(p).unwrap_or_default()))
        .collect();
    let listed: HashSet<PathBuf> = playlists.values().flatten().cloned().collect();
    // O mesmo jogo em mais de um formato: fica o primeiro de `EXTS`.
    let rank = |p: &Path| EXTS.iter().position(|e| *e == ext(p)).unwrap_or(EXTS.len());
    let mut best: HashMap<String, usize> = HashMap::new();
    for p in &files {
        let r = best.entry(crate::stem(p)).or_insert(usize::MAX);
        *r = (*r).min(rank(p));
    }
    let mut serials = Serials::load(cache);
    let mut games: Vec<Game> = files
        .iter()
        .filter(|p| !listed.contains(*p) && best[&crate::stem(p)] == rank(p))
        .map(|p| {
            let discs = match ext(p).as_str() {
                "poly" => Poly::open(p).map_or(1, |x| x.discs().len()),
                "m3u" => playlists[p].len(),
                _ => 1,
            };
            let serial = serials.get(p);
            Game { discs: discs.max(1), info: infos::for_game(&serial, p), ..Game::bare(p.clone()) }
        })
        .collect();
    serials.save(cache);
    games.sort_by_key(|g| (g.title.to_lowercase(), g.path.clone()));
    Library { games }
}

/// O mesmo jogo num formato melhor ao lado (o cartão NFC pode apontar para o
/// `.chd` solto quando a lista mostra o `.poly`).
pub fn best_twin(path: PathBuf) -> PathBuf {
    if is_poly(&path) {
        return path;
    }
    let twin = path.with_extension("poly");
    if twin.is_file() {
        twin
    } else {
        path
    }
}

pub fn display_title(path: &Path) -> String {
    let stem = crate::stem(path);
    let cut = stem.find(" (").or_else(|| stem.find(" [")).unwrap_or(stem.len());
    let title = stem[..cut].trim();
    if title.is_empty() {
        return stem;
    }
    // CDs soltos, sem `.m3u`: sem o número, a lista mostraria nomes iguais.
    let disc = ["(Disc ", "(Disco ", "(CD "].iter().find_map(|m| {
        let rest = &stem[stem.find(m)? + m.len()..];
        Some(rest[..rest.find(')')?].trim().to_string())
    });
    match disc {
        Some(n) => format!("{title} (disco {n})"),
        None => title.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn titles_drop_the_tags_but_keep_the_disc() {
        assert_eq!(display_title(Path::new("Tekken 3 (USA).chd")), "Tekken 3");
        assert_eq!(display_title(Path::new("Wipeout [!].chd")), "Wipeout");
        assert_eq!(display_title(Path::new("FF VII (USA) (Disc 2).chd")), "FF VII (disco 2)");
        assert_eq!(display_title(Path::new("(x).chd")), "(x)");
    }

    #[test]
    fn scans_one_folder_and_shows_each_game_once() {
        let root = std::env::temp_dir().join(format!("polystnx-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        for n in ["b (USA) (Disc 1).chd", "b (USA) (Disc 2).chd", "Tekken 3 (USA).chd", "a (USA).chd", "leia.txt", "._a (USA).chd"] {
            fs::write(root.join(n), b"x").unwrap();
        }
        fs::write(root.join("b (USA).m3u"), "b (USA) (Disc 1).chd\nb (USA) (Disc 2).chd\n").unwrap();
        let mut b = crate::poly::test_builder(&root, 3);
        b.asset("infos.json", br#"{"name":"Tekken 3 (USA)","year":"1998"}"#.to_vec()).unwrap();
        b.write(&root.join("Tekken 3 (USA).poly")).unwrap();

        let cache = root.join("cache/seriais.txt");
        let lib = scan(&root, Some(&cache));
        let seen: Vec<_> = lib.games.iter().map(|g| (g.title.as_str(), g.discs, ext(&g.path))).collect();
        assert_eq!(seen, [("a", 1, "chd".into()), ("b", 2, "m3u".into()), ("Tekken 3", 3, "poly".into())]);
        assert_eq!(lib.games[2].info.as_ref().unwrap().year.as_deref(), Some("1998"));
        assert_eq!(fs::read_to_string(&cache).unwrap().lines().count(), 3);
        // Um serial lembrado vale sem abrir o disco.
        let key = file_key(&root.join("a (USA).chd")).unwrap();
        fs::write(&cache, format!("{key}\tSLUS-00402\n")).unwrap();
        let lib = scan(&root, Some(&cache));
        assert_eq!(lib.games[0].info.as_ref().unwrap().name, crate::infos::lookup("SLUS-00402").unwrap().name);
        assert_eq!(best_twin(root.join("Tekken 3 (USA).chd")), root.join("Tekken 3 (USA).poly"));
        assert_eq!(best_twin(root.join("a (USA).chd")), root.join("a (USA).chd"));
        assert!(scan(&root.join("nada"), None).games.is_empty());
        let _ = fs::remove_dir_all(&root);
    }
}
