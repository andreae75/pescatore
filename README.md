# Pescatore

Scarica gallerie di immagini da alcuni siti, in Rust. Come Rustabile: una parte comune
(`nucleo/`) e una finestra per sistema: WinUI 3 per Windows (`winui/`) e GTK4 per Linux (`gtk/`).

Fa parte di **Rustbox**, una raccolta di programmini in Rust: [Pescatore](https://github.com/andreae75/pescatore) (scarica gallerie), [Retino](https://github.com/andreae75/retino) (legge i fumetti), [Ferry](https://github.com/andreae75/ferry) (copia e sposta file) e [Rustabile](https://github.com/andreae75/rustabile) (musica).

Nasce dalla raccolta di script Python `my-scripts`, che sostituisce.

## Siti

| Sito | Cosa scarica | Come lo lascia |
|---|---|---|
| [4chan](https://boards.4chan.org/) | le immagini di un thread (`boards.4chan.org/<bacheca>/thread/<numero>`) | una cartella |
| [e-hentai / exhentai](https://e-hentai.org/) | una galleria (cookie facoltativi) | un file `.cbr` |
| [hentaifox](https://hentaifox.com/) | una galleria | un file `.cbr` |
| [freexcafe](https://www.freexcafe.com/) | una galleria | una cartella |
| [hentai-ita.io](https://hentai-ita.io/) | un capitolo (le immagini sono tutte nella pagina) | un file `.cbr` |
| [hentai-archive](https://www.hentai-archive.com/) | un fumetto (le pagine sono tutte nella pagina) | un file `.cbr` |
| [japanworldporn](https://www.japanworldporn.com/) | un video (`japanworldporn.com/video/<numero>/…`), alla qualità più alta | un file `.mp4` (con [ffmpeg](https://ffmpeg.org/); senza, `.ts`) con accanto la scheda `.html`: copertina, dati e trama |

Nella finestra, il pulsante col mondo in basso apre l'elenco con i collegamenti e un indirizzo di esempio per ogni sito.

Un file già scaricato si salta: se uno scarico si interrompe, rilanciandolo riparte da dov'era.
Se qualche immagine fallisce il `.cbr` non si crea e la cartella resta.

## Nella barra di sistema

Ridotto a icona, Pescatore sparisce dalla barra delle applicazioni e resta come icona nella barra
di sistema, accanto all'orologio, continuando a scaricare. Un clic sull'icona lo riapre; il menu
ha «Apri Pescatore» ed «Esci».

Intanto guarda gli appunti: se si copia l'indirizzo di un sito supportato compare in basso a
destra un avviso color ruggine, «Un sito da pescare», con «Pesca» (lo mette in coda) e
«Lascia stare». Da solo se ne va dopo 20 secondi; l'indirizzo resta comunque nella barra.

## Impostazioni

`impostazioni.ini` in `~/.config/pescatore/` (Linux) o `%APPDATA%\pescatore\` (Windows):

```ini
[Pescatore]
cartella=D:\Foto
formato=auto            ; auto, cartella o cbr
cookie_ehentai=ipb_member_id=…; ipb_pass_hash=…; sk=…
```

I cookie stanno solo in questo file tuo, mai nel codice.

## Su Linux

`./installa.sh` compila `pescatore` con GTK4 e lo mette in `~/.local/bin`, col lanciatore e l'icona.
La coda e la libreria sono quelle di Windows; manca solo la barra di sistema (GNOME non ce l'ha):
chiudendo la finestra con scarichi in corso Pescatore chiede conferma. Se si copia l'indirizzo di
un sito supportato, finisce da solo nella barra in alto.

## Provarla su Windows

```
cargo run --release -p pescatore-winui
```

In alto si incolla l'indirizzo (anche più di uno, separati da spazio o a capo), al centro c'è la coda: uno scarico alla volta, con avanzamento, annulla, riprova e «mostra in Esplora file». In basso, cartella e impostazioni.

## Prove

```
cargo test -p pescatore-nucleo
```

Le prove non usano la rete dei siti: un piccolo server locale prova scarico, ripresa, CBR ed errori.
