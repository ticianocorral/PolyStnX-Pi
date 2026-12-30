// Idioma: o <head> já escolheu antes de pintar; aqui ficam os botões.
const raiz = document.documentElement;
const titulos = { pt: "PolyStnX Pi · PlayStation no Raspberry Pi 3 B+", en: "PolyStnX Pi · PlayStation on the Raspberry Pi 3 B+" };
function idioma(l) {
  raiz.dataset.lang = l;
  raiz.lang = l === "pt" ? "pt-BR" : "en";
  document.title = titulos[l];
  document.querySelectorAll("[data-idioma]").forEach((b) => b.setAttribute("aria-pressed", String(b.dataset.idioma === l)));
  document.querySelectorAll("img[data-en]").forEach((i) => {
    i.dataset.pt ??= i.alt;
    i.alt = i.dataset[l];
  });
}
document.querySelectorAll("[data-idioma]").forEach((b) =>
  b.addEventListener("click", () => {
    try { localStorage.setItem("polystnx-pi-lang", b.dataset.idioma); } catch {}
    idioma(b.dataset.idioma);
  })
);
idioma(raiz.dataset.lang);

// A última versão vem da release do GitHub. Sem resposta, vale a que está
// escrita no HTML.
fetch("https://api.github.com/repos/ticianocorral/PolyStnX-Pi/releases/latest")
  .then((r) => (r.ok ? r.json() : null))
  .then((rel) => {
    const img = rel?.assets.find((a) => a.name.endsWith(".img.xz"));
    if (!img) return;
    const por = (sel, txt) => document.querySelectorAll(sel).forEach((e) => (e.textContent = txt));
    document.querySelectorAll("[data-baixar]").forEach((a) => (a.href = img.browser_download_url));
    por("[data-versao]", rel.tag_name.replace(/^v/, ""));
    por("[data-tamanho]", Math.round(img.size / 1e6));
    por("[data-arquivo]", img.name);
  })
  .catch(() => {});

// Escolher uma caixa troca o jogo da TV: apaga, carrega e acende.
const tv = document.getElementById("tv");
const tela = tv.querySelector(".imagem");
const caixas = [...document.querySelectorAll("[data-jogo]")];
let pedido = 0;
caixas.forEach((b) =>
  b.addEventListener("click", async () => {
    if (b.getAttribute("aria-pressed") === "true") return;
    const este = ++pedido;
    const { jogo, nome } = b.dataset;
    caixas.forEach((c) => c.setAttribute("aria-pressed", String(c === b)));
    tv.dataset.trocando = "";
    const novas = [`img/tv-${jogo}.webp`, `img/cd-${jogo}.webp`].map((src) => Object.assign(new Image(), { src }));
    await Promise.all([...novas.map((i) => i.decode().catch(() => {})), new Promise((r) => setTimeout(r, 320))]);
    if (este !== pedido) return;
    tela.src = tv.querySelector(".luz").src = novas[0].src;
    tv.querySelector(".cd").src = novas[1].src;
    tela.dataset.pt = `${nome} rodando no PolyStnX Pi, com o painel do console ao lado`;
    tela.dataset.en = `${nome} running on PolyStnX Pi, with the console panel beside it`;
    tela.alt = tela.dataset[raiz.dataset.lang];
    delete tv.dataset.trocando;
  })
);
