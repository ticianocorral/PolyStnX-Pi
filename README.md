# PolyStnX Pi

Um PlayStation para a TV num Raspberry Pi 3 B+: liga direto na lista de jogos.

## Gravar o cartão

1. Grave `target/img/polystnx-pi-1.0.0.img.xz` num microSD com o Raspberry Pi
   Imager ("Usar personalizado"). Não aplique personalização do Imager.
2. Ligue o Pi. O primeiro boot leva alguns minutos e reinicia sozinho.
3. Nas boas-vindas, configure o Wi-Fi (ou use o cabo de rede).
4. No computador, abra `smb://polystnx-pi.local/polystnx-pi` e copie:

| Pasta | O que vai nela |
| --- | --- |
| `bios/` | a BIOS do PlayStation (sua) |
| `roms/` | os jogos: `.poly`, `.chd` ou `.m3u` com `.chd` (não lê `.cue`) |
| `assets/cover`, `backcover`, `disc`, `logo` | imagens com o mesmo nome do jogo |
| `assets/manual` | manuais em PDF com o mesmo nome do jogo |
| `saves/`, `states/`, `screenshots/` | criadas pelo sistema |

Um `.poly` já traz as imagens dentro. SSH: usuário `polystnx`, senha `psx`
(troque nas boas-vindas ou em Configurações).

## Durante o jogo

| Botões | O que faz |
| --- | --- |
| L1 + R1 + START + SELECT | sair |
| R1 + SELECT por 3 s | reiniciar |
| L2 + R2 + SELECT | opções: estados, screenshots, manual |
| L1 + SELECT por 3 s | trocar o disco |

## Desenvolver

```bash
cargo run --release -- --dados pasta/dados --sistema pasta/sistema
```

`scripts/build-pi.sh` faz o binário, `scripts/build-cores.sh` o core e
`scripts/build-img.sh` a imagem (precisam do Docker). Decisões em
[docs/plano.md](docs/plano.md), licenças em
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
