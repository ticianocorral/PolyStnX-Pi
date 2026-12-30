//! Tamanho da capa na lista de jogos. A capa nunca é ampliada: o script de
//! importação gera cada PNG já na altura da lista, e uma arte menor aparece no
//! tamanho dela, centralizada. Ampliar é o que deixa a capa pixelada.

/// A caixa da capa na tela de jogos, em pixels de 1280×720.
pub const COVER_BOX: (u32, u32) = (574, 395);

/// Encaixa `src` dentro de `boxed` mantendo a proporção, só reduzindo.
/// Devolve o tamanho final em pixels.
pub fn fit_without_upscale(src: (u32, u32), boxed: (u32, u32)) -> (u32, u32) {
    let (sw, sh) = src;
    let (bw, bh) = boxed;
    if sw == 0 || sh == 0 {
        return (0, 0);
    }
    if sw <= bw && sh <= bh {
        return (sw, sh);
    }
    // Escala pelo lado que estoura mais; arredonda para baixo para nunca
    // passar do quadro.
    if (sw as u64) * (bh as u64) >= (sh as u64) * (bw as u64) {
        (bw, ((sh as u64 * bw as u64) / sw as u64) as u32)
    } else {
        (((sw as u64 * bh as u64) / sh as u64) as u32, bh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_art_is_never_upscaled_and_big_art_keeps_its_ratio() {
        assert_eq!(fit_without_upscale((574, 395), COVER_BOX), (574, 395));
        assert_eq!(fit_without_upscale((256, 224), COVER_BOX), (256, 224));
        assert_eq!(fit_without_upscale((1000, 1000), COVER_BOX), (395, 395));
        assert_eq!(fit_without_upscale((1148, 200), COVER_BOX), (574, 100));
    }
}
