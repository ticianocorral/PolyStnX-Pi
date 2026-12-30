# Avisos de terceiros

O código do PolyStnX Pi é [MIT](LICENSE). O projeto é pessoal, gratuito e sem
fins comerciais, e **não distribui ROMs, BIOS, nem capas**.

A imagem para o cartão (`polystnx-pi-X.Y.Z.img.xz`) junta programas de outras
pessoas, cada um com a sua licença. Os textos vão nela em
`~/polystnx/licenses/` e estão em [`packaging/pi/licenses/`](packaging/pi/licenses/).

| O quê | Licença | Fonte |
| --- | --- | --- |
| PCSX-ReARMed (core libretro), **modificado** | GPL-2.0 | <https://github.com/libretro/pcsx_rearmed> |
| Zaparoo Core 2.24.0 | GPL-3.0 | <https://github.com/ZaparooProject/zaparoo-core/tree/v2.24.0> |
| Raspberry Pi OS Lite (Debian 12) | várias, em `/usr/share/doc/*/copyright` | <https://www.raspberrypi.com/software/operating-systems/> |

O core é compilado do código oficial, no commit fixado em
[`scripts/build-cores.sh`](scripts/build-cores.sh), com a mudança que está em
[`packaging/pi/patches/`](packaging/pi/patches/) (também na imagem, junto das
licenças). Quem recebe a imagem tem direito a esse código.

No binário `polystnx` e no repositório:

| O quê | Licença |
| --- | --- |
| [SDL3](https://www.libsdl.org/) | zlib |
| [Varela Round](https://fonts.google.com/specimen/Varela+Round) | SIL OFL 1.1 ([texto](crates/app/assets/fonts/OFL.txt)) |
| Som do leitor de CD | **sem licença declarada**, [créditos](crates/app/assets/sfx/CREDITS.md) |
| Ícones da IGDB e do HowLongToBeat | [créditos](crates/app/assets/icons/CREDITS.md) |
| Crates Rust | MIT, Apache-2.0, zlib ou BSD, listadas no `Cargo.lock` |

Nomes e logos de consoles e jogos são marcas dos seus donos. O PolyStnX Pi não
tem ligação com eles.
