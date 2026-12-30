//! O manual em PDF (o do PolystnX): o Pi não lê PDF, então cada página vira
//! uma imagem quando é aberta, pelo `pdftoppm` (poppler-utils, instalado
//! com o sistema), e fica no cache de miniaturas. Uma página é um caminho
//! virtual: `…/manual.pdf/007`.

use std::path::{Path, PathBuf};
use std::process::Command;

use polystnx_domain::media;

/// A largura em que as páginas são desenhadas (a do zoom).
pub const PAGE_W: u32 = 1000;

fn is_pdf(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
}

/// `(o PDF, a página)` de um caminho virtual.
pub fn split(path: &Path) -> Option<(&Path, u32)> {
    let pdf = path.parent().filter(|p| is_pdf(p))?;
    Some((pdf, path.file_name()?.to_str()?.parse().ok()?))
}

/// Um PDF de dentro de um `.poly` sai para `dir` na primeira vez (as
/// ferramentas pedem um arquivo). Só o último manual aberto fica.
fn on_disk(pdf: &Path, dir: &Path) -> Option<PathBuf> {
    if pdf.is_file() {
        return Some(pdf.to_path_buf());
    }
    let (game, _) = media::split(pdf)?;
    let out = dir.join(format!("{}.pdf", polystnx_domain::stem(&game)));
    let newer = |a: &Path, b: &Path| Some(a.metadata().ok()?.modified().ok()? >= b.metadata().ok()?.modified().ok()?);
    if newer(&out, &game) != Some(true) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).ok()?;
        polystnx_domain::fsutil::write_atomic(&out, media::read_path(pdf).ok()?).ok()?;
    }
    Some(out)
}

fn run(cmd: &mut Command) -> Option<Vec<u8>> {
    match cmd.output() {
        Ok(o) if o.status.success() => Some(o.stdout),
        Ok(o) => {
            log::warn!("pdf: {}", String::from_utf8_lossy(&o.stderr).trim());
            None
        }
        Err(e) => {
            log::warn!("pdf (poppler-utils instalado?): {e}");
            None
        }
    }
}

/// As páginas de um manual: as imagens dele ou, se for um PDF, uma por
/// página. Vazio se o PDF não abre.
pub fn pages(manual: &[PathBuf], dir: &Path) -> Vec<PathBuf> {
    let [one] = manual else {
        return manual.to_vec();
    };
    if !is_pdf(one) {
        return manual.to_vec();
    }
    let count = on_disk(one, dir).and_then(|f| run(Command::new("pdfinfo").arg(f))).and_then(|out| page_count(&String::from_utf8_lossy(&out)));
    (1..=count.unwrap_or(0)).map(|n| one.join(format!("{n:03}"))).collect()
}

fn page_count(info: &str) -> Option<u32> {
    info.lines().find_map(|l| l.strip_prefix("Pages:"))?.trim().parse().ok()
}

/// A página em JPEG, com `PAGE_W` de largura.
pub fn render(pdf: &Path, page: u32, dir: &Path) -> Option<Vec<u8>> {
    let n = page.to_string();
    run(Command::new("pdftoppm")
        .args(["-f", &n, "-l", &n, "-jpeg", "-scale-to-x", &PAGE_W.to_string(), "-scale-to-y", "-1"])
        .arg(on_disk(pdf, dir)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_virtual_paths() {
        let p = Path::new("/a/manual/MediEvil (USA).pdf/012");
        assert_eq!(split(p), Some((Path::new("/a/manual/MediEvil (USA).pdf"), 12)));
        assert_eq!(split(Path::new("/a/manual/MediEvil/012.jpg")), None);
        assert_eq!(page_count("Title: x\nPages:          24\nEncrypted: no\n"), Some(24));
        let images = [PathBuf::from("/a/1.jpg"), PathBuf::from("/a/2.jpg")];
        assert_eq!(pages(&images, Path::new("/nada")), images);
    }
}
