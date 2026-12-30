//! As 100 curiosidades do boot, só de jogos de PS1 (fontes em
//! `docs/curiosidades.md`): o jogo e o fato.

pub const FACTS: [(&str, &str); 100] = [
    ("Final Fantasy VII", "Final Fantasy VII ocupa 3 CDs e levou os RPGs japoneses ao grande público no Ocidente."),
    ("Final Fantasy VII", "Custou cerca de 40 milhões de dólares, um dos jogos mais caros já feitos até então."),
    ("Final Fantasy VII", "A Square fez testes para o Nintendo 64, mas escolheu o PlayStation, em boa parte por causa do espaço do CD."),
    ("Final Fantasy VIII", "A música tema, Eyes On Me, é cantada por Faye Wong, estrela pop de Hong Kong."),
    ("Final Fantasy IX", "O jogo foi feito no Havaí, um meio-termo para a parte da equipe que morava nos Estados Unidos."),
    ("Final Fantasy IX", "Na época do lançamento, Hironobu Sakaguchi, o criador da série, disse que este era o seu Final Fantasy favorito."),
    ("Final Fantasy Tactics", "Foi dirigido por Yasumi Matsuno, que antes tinha criado a série Ogre Battle em outra empresa."),
    ("Vagrant Story", "Foi o único jogo de PlayStation a receber a nota máxima, 40 de 40, da revista japonesa Famitsu."),
    ("Xenogears", "Nasceu como uma proposta para Final Fantasy VII. A Square gostou da ideia e deixou virar um jogo próprio."),
    ("Chrono Cross", "Tem 45 personagens jogáveis, e não dá para reunir todos numa única partida."),
    ("Chrono Cross", "A trilha é de Yasunori Mitsuda, que também compôs a de Chrono Trigger."),
    ("Parasite Eve", "O jogo é a continuação de um livro japonês de mesmo nome, escrito por Hideaki Sena."),
    ("Parasite Eve", "Foi o primeiro jogo da Square com classificação Mature, para maiores de 17 anos, nos Estados Unidos."),
    ("The Legend of Dragoon", "Teve mais de 100 pessoas na equipe e um orçamento de 16 milhões de dólares, enorme para um jogo de PlayStation."),
    ("Suikoden", "A história é inspirada no romance chinês Water Margin. Dele vêm os 108 guerreiros que você procura."),
    ("Suikoden II", "Se você carregar um save do primeiro Suikoden no começo, o herói antigo pode entrar para o seu grupo."),
    ("Wild Arms", "Mistura fantasia com faroeste, e a trilha é inspirada nos filmes de bangue-bangue italianos."),
    ("Star Ocean: The Second Story", "O jogo tem 86 finais possíveis."),
    ("Valkyrie Profile", "A história é inspirada na mitologia nórdica."),
    ("Dragon Quest VII", "Vendeu mais de 4 milhões de cópias no Japão e foi o jogo de PlayStation mais vendido do país."),
    ("Alundra", "Parte da equipe tinha feito Landstalker, do Mega Drive, e Alundra é visto como o seu sucessor espiritual."),
    ("Grandia", "Começou a ser planejado para o Mega-CD, saiu primeiro no Saturn e só depois chegou ao PlayStation."),
    ("Front Mission 3", "São duas histórias diferentes no mesmo jogo, cada uma quase do tamanho de um jogo inteiro."),
    ("Metal Gear Solid", "De 1998, foi dirigido por Hideo Kojima e levou o jogo de infiltração da série ao 3D."),
    ("Metal Gear Solid", "O Psycho Mantis lê o seu Memory Card e faz o controle vibrar para provar seus poderes."),
    ("Metal Gear Solid", "A equipe montou cenários com peças de Lego para testar como a câmera mostraria cada lugar."),
    ("Metal Gear Solid", "Quase todos os dubladores em inglês aparecem nos créditos com nomes falsos."),
    ("Metal Gear Solid: VR Missions", "O disco traz 300 missões de treino em realidade virtual."),
    ("Castlevania: Symphony of the Night", "De 1997, ajudou a criar o estilo que hoje chamamos de metroidvania."),
    ("Castlevania: Symphony of the Night", "A ideia de explorar e voltar aos mesmos lugares do castelo veio de The Legend of Zelda."),
    ("Castlevania: Symphony of the Night", "Foi a estreia da ilustradora Ayami Kojima nos videogames."),
    ("Resident Evil", "De 1996, popularizou o termo survival horror, usado pela Capcom para o jogo."),
    ("Resident Evil", "A inspiração foi Sweet Home, um jogo de terror da própria Capcom, de 1989, baseado num filme japonês."),
    ("Resident Evil", "As cenas com atores de verdade foram filmadas no Japão, com um elenco americano."),
    ("Resident Evil 2", "Veio em 2 discos, um para a história do Leon e outro para a da Claire."),
    ("Resident Evil 2", "Uma primeira versão, apelidada de Resident Evil 1.5, foi cancelada com cerca de dois terços prontos."),
    ("Resident Evil 2", "Os dois CDs do PlayStation foram espremidos depois num cartucho de Nintendo 64 de apenas 64 MB."),
    ("Resident Evil 3: Nemesis", "O Nemesis foi inspirado no T-1000, o vilão de metal líquido de O Exterminador do Futuro 2."),
    ("Dino Crisis", "É da mesma equipe de Resident Evil. A Capcom chamava o estilo de panic horror, o horror do pânico."),
    ("Silent Hill", "A névoa e a escuridão escondem o limite do que o PlayStation conseguia desenhar, e viraram a marca do jogo."),
    ("Silent Hill", "A ideia inicial era adaptar O Nevoeiro, de Stephen King. Sem acordo, virou uma história original."),
    ("MediEvil", "O visual foi muito influenciado pelo filme O Estranho Mundo de Jack, de Tim Burton."),
    ("MediEvil", "Sir Daniel é lembrado como herói, mas na verdade caiu com a primeira flecha da batalha."),
    ("Tomb Raider", "De 1996, fez da Lara Croft um dos primeiros grandes ícones dos jogos em 3D."),
    ("Tomb Raider", "Lara Croft quase se chamou Laura Cruz."),
    ("Tomb Raider", "Os primeiros desenhos traziam um herói homem, muito parecido com o Indiana Jones."),
    ("Barbie: Explorer", "Barbie procura as peças de um espelho antigo. A imprensa comparou o jogo a um Tomb Raider para crianças."),
    ("Legacy of Kain: Soul Reaver", "O jogo carrega o mundo aos poucos enquanto você anda, para ter o mínimo de telas de espera."),
    ("Fear Effect", "Os cenários são vídeos em movimento, e os personagens imitam desenho animado."),
    ("Syphon Filter", "O nome veio primeiro: Syphon Filter era só um título, antes de alguém saber como seria o jogo."),
    ("Medal of Honor", "A ideia e a história são de Steven Spielberg, que se inspirou vendo o filho jogar GoldenEye 007."),
    ("Crash Bandicoot", "A Naughty Dog escolheu o PlayStation porque a Sony ainda não tinha um mascote."),
    ("Crash Bandicoot", "Como o jogador veria o herói sempre de costas, o projeto tinha o apelido de brincadeira Sonic's Ass Game."),
    ("Crash Bandicoot 2", "São 25 cristais espalhados por 25 fases, abertas a partir das Warp Rooms."),
    ("Crash Bandicoot: Warped", "As fases de avião e jet ski e as de moto usam motores gráficos criados só para elas."),
    ("Crash Team Racing", "Foi o último Crash feito pela Naughty Dog."),
    ("Crash Team Racing", "Com um multitap, até quatro pessoas correm ao mesmo tempo."),
    ("Spyro the Dragon", "A trilha é de Stewart Copeland, o baterista da banda The Police."),
    ("Spyro the Dragon", "De 1998, foi o segundo jogo da Insomniac Games. O primeiro foi Disruptor."),
    ("Spyro 2", "Na Europa, o jogo saiu com outro nome: Gateway to Glimmer."),
    ("Spyro: Year of the Dragon", "O nome vem do horóscopo chinês: o jogo saiu em 2000, um Ano do Dragão."),
    ("Spyro: Year of the Dragon", "A proteção contra pirataria segurou os hackers por dois meses. A de Spyro 2 tinha caído em uma semana."),
    ("Ape Escape", "De 1999, foi o primeiro jogo a exigir o controle DualShock, com os dois analógicos."),
    ("Croc", "Começou como um jogo do Yoshi, oferecido à Nintendo. Ela recusou, e o Yoshi deu lugar ao Croc."),
    ("Rayman", "Antes de sair em 1995, chegou a ser planejado para o leitor de CD do Super Nintendo, que nunca foi lançado."),
    ("Klonoa", "O cenário é todo em 3D, mas o herói anda por um caminho em 2D."),
    ("Tomba!", "O criador, Tokuro Fujiwara, trabalhou 13 anos na Capcom antes deste jogo."),
    ("Jumping Flash!", "Está no Guinness como o primeiro jogo de plataforma em 3D de verdade."),
    ("Pac-Man World", "O jogo comemorou os 20 anos do Pac-Man."),
    ("Oddworld: Abe's Oddysee", "O Abe conversa com os companheiros: ele cumprimenta, dá ordens, elogia e até dá bronca."),
    ("Mega Man X4", "Os golpes do Zero foram baseados nos de Street Fighter."),
    ("Gran Turismo", "Vendeu 10,85 milhões de cópias e é o jogo mais vendido do PlayStation."),
    ("Gran Turismo", "Levou cinco anos para ficar pronto."),
    ("Gran Turismo 2", "Tem quase 650 carros e 27 pistas."),
    ("Ridge Racer", "Enquanto o jogo carrega, você joga Galaxian, um clássico de fliperama da Namco."),
    ("Ridge Racer", "Foi um dos jogos de lançamento do PlayStation no Japão."),
    ("Ridge Racer Type 4", "Edições especiais vinham com o JogCon, um controle criado para o jogo."),
    ("Wipeout", "Foi um dos jogos de lançamento do PlayStation na Europa, com visual do estúdio The Designers Republic."),
    ("Wipeout 2097", "A trilha tem The Prodigy e The Chemical Brothers."),
    ("Grand Theft Auto", "Durante a criação, o jogo se chamava Race'n'Chase."),
    ("Tony Hawk's Pro Skater", "No protótipo, quem andava de skate era o Bruce Willis, tirado do jogo anterior do estúdio."),
    ("Winning Eleven", "É o nome japonês da série que ficou conhecida no resto do mundo como Pro Evolution Soccer."),
    ("Tekken", "Foi o primeiro jogo de PlayStation a vender mais de 1 milhão de cópias."),
    ("Tekken 3", "Vendeu mais de 8 milhões de cópias no PlayStation e está entre os cinco jogos mais vendidos do console."),
    ("Tekken 3", "O Gon, o dinossauro lutador, é um convidado: ele vem de um mangá de mesmo nome."),
    ("Soul Blade", "No Japão se chama Soul Edge. O nome mudou lá fora para evitar problemas com a empresa Edge Games."),
    ("Street Fighter EX", "Foi o primeiro Street Fighter com gráficos em 3D."),
    ("Marvel vs. Capcom", "A troca de lutadores no meio da luta foi cortada no PlayStation por falta de memória."),
    ("Bushido Blade", "Não tem barra de vida nem tempo: quase todo golpe certeiro acaba com a luta."),
    ("Tobal No. 1", "Vinha com um disco extra: uma demonstração jogável de Final Fantasy VII, ainda inédito."),
    ("Ehrgeiz", "É um jogo de luta em que você pode jogar com Cloud, Tifa e Sephiroth, de Final Fantasy VII."),
    ("PaRappa the Rapper", "De 1996, é considerado o primeiro jogo de ritmo de verdade. O rapper é um cachorro fino como papel."),
    ("Um Jammer Lammy", "A heroína é uma ovelha tímida e guitarrista canhota, que só ganha coragem com a guitarra na mão."),
    ("Vib-Ribbon", "Com o jogo já carregado, você troca o disco por um CD de música seu, e ele cria uma fase com ela."),
    ("Monster Rancher", "Os monstros nascem dos seus CDs: cada disco de música ou de jogo pode dar um diferente."),
    ("LSD: Dream Emulator", "O jogo é baseado num diário de sonhos que uma pessoa da produtora escreveu por mais de dez anos."),
    ("I.Q.: Intelligent Qube", "Foi criado por Masahiko Sato, professor da Universidade de Artes de Tóquio."),
    ("Einhänder", "O nome é alemão e indica uma espada de uma mão só, como o braço único da nave."),
    ("Ace Combat 3", "As cenas animadas são do Production I.G, um estúdio de anime."),
    ("Time Crisis", "Chegou ao PlayStation em 1997 junto com a GunCon, a pistola da Namco."),
];

/// O sorteio sem repetir: a semente embaralha as 100 e a posição anda uma
/// por boot; no fim, embaralha de novo. Fica num texto de dois números.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Deck {
    seed: u64,
    at: usize,
}

impl Deck {
    /// Lê `path`, avança uma e grava. Sem arquivo (ou sem poder gravar),
    /// começa de uma semente nova.
    pub fn draw(path: Option<&std::path::Path>) -> Deck {
        let fresh = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64 | 1);
        let old = path.and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| {
            let (seed, at) = t.trim().split_once(' ')?;
            Some(Deck { seed: seed.parse().ok()?, at: at.parse().ok()? })
        });
        let deck = match old {
            Some(d) if d.at + 1 < FACTS.len() => Deck { at: d.at + 1, ..d },
            _ => Deck { seed: fresh(), at: 0 },
        };
        if let Some(p) = path {
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(p, format!("{} {}\n", deck.seed, deck.at));
        }
        deck
    }

    /// Vira `n` curiosidades (← → na tela de boot).
    pub fn turn(&mut self, n: isize) {
        self.at = (self.at as isize + n).rem_euclid(FACTS.len() as isize) as usize;
    }

    pub fn fact(self) -> (&'static str, &'static str) {
        let mut order: Vec<usize> = (0..FACTS.len()).collect();
        let mut x = self.seed | 1;
        for i in (1..order.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            order.swap(i, (x % (i as u64 + 1)) as usize);
        }
        FACTS[order[self.at % order.len()]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hundred_different_facts_that_fit_the_screen() {
        assert_eq!(FACTS.len(), 100);
        let unique: std::collections::HashSet<_> = FACTS.iter().map(|f| f.1).collect();
        assert_eq!(unique.len(), 100);
        // Três linhas de 860 px a 28 px cabem ~190 letras.
        assert!(FACTS.iter().all(|f| f.1.chars().count() <= 190));
    }

    #[test]
    fn boots_go_through_all_before_repeating() {
        let p = std::env::temp_dir().join(format!("polystnx-deck-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let seen: std::collections::HashSet<_> = (0..100).map(|_| Deck::draw(Some(&p)).fact().1).collect();
        assert_eq!(seen.len(), 100);
        assert_eq!(Deck::draw(Some(&p)).at, 0);
        let _ = std::fs::remove_file(&p);
    }
}
