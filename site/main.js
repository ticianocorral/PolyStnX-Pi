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

// O CD desce até o prato, encaixa e gira; depois entra o jogo.
const tv = document.getElementById("tv");
const disco = tv.querySelector(".disco");
const cd = tv.querySelector(".cd");
const parado = matchMedia("(prefers-reduced-motion: reduce)");
const FORA = "-62cqw";
let giro = null;

async function anda(de, ate, curva) {
  if (!parado.matches) {
    const quadros = [de, ate].map((y) => ({ translate: `0 calc(-50% + ${y})` }));
    await disco.animate(quadros, { duration: 900, easing: curva, fill: "none" }).finished;
  }
  disco.style.setProperty("--y", ate);
}
const espera = (ms) => new Promise((r) => setTimeout(r, parado.matches ? 0 : ms));

tv.querySelector("button").addEventListener("click", async () => {
  if (tv.dataset.estado === "fora") {
    tv.dataset.estado = "entrando";
    await anda(FORA, "0px", "cubic-bezier(.3,.1,.3,1)");
    tv.dataset.cd = "";
    if (!parado.matches) giro = cd.animate([{ rotate: "0deg" }, { rotate: "360deg" }], { duration: 1100, iterations: Infinity });
    await espera(1500);
    rotulo("jogo");
  } else if (tv.dataset.estado === "jogo") {
    tv.dataset.estado = "saindo";
    await espera(500);
    giro?.cancel();
    delete tv.dataset.cd;
    await anda("0px", FORA, "cubic-bezier(.6,0,.8,.4)");
    rotulo("fora");
  }
});
function rotulo(estado) {
  tv.dataset.estado = estado;
  tv.querySelectorAll("[data-quando]").forEach((s) => (s.hidden = s.dataset.quando !== estado));
}
