# Decisões

- **Só PlayStation.** Sem Saturn, Neo Geo nem escolha de console. O boot vai para a lista.
- **Alvo:** Pi 3 B+, Pi OS Lite 64-bit (Bookworm), SDL3 em kmsdrm com GLES 2.0, a 60 fps.
- **Resolução:** 1920×1080 por padrão, como no SixteeN Pi. O boot fica em 720p e o app troca ao abrir;
  TV sem 1080p a 60 Hz fica em 720p, e `resolution = 1280x720` volta. As telas são desenhadas em
  1280×720 e ampliadas; o jogo e o painel saem no tamanho real. Falta medir no Pi.
- **Core:** PCSX-ReARMed no processo, alvo `rpi3_64` (recompilador ARM64 e GPU em NEON),
  com o patch de `packaging/pi/patches` (discos dentro do `.poly` e estado do leitor).
- **Telas:** [mock/telas.html](mock/telas.html), aprovado em dezembro de 2026.
- **Imagem do jogo:** curva da tela e cabo AV ligados de fábrica, scanlines desligadas. Mudam em
  Configurações; se um jogo pesado perder quadros, a curva é a primeira a desligar.
- **Memory card:** um por jogo, 15 blocos, em `saves/`. Carregar um estado não volta o cartão.
- **Estados:** 4 por jogo, em `states/<jogo>/`. **Screenshots:** até 8 por jogo.
- **Pastas:** `~/dados` é do jogador e vai para a rede (`polystnx-pi`); `~/polystnx` é do sistema.
- **CPU:** limitada a 1100 MHz, como no SixteeN Pi. Rever se os 60 fps caírem muito no Pi.
- **Imagem:** sem BIOS, jogos ou capas.
