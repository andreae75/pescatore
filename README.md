# Pescatore

Scarica gallerie di immagini da alcuni siti, in Rust. Come Rustabile: una parte comune
(`nucleo/`) e due finestre: WinUI 3 per Windows (`winui/`) e GTK4 per Linux (da fare).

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

Nella finestra, il pulsante col mondo in basso apre l'elenco con i collegamenti e un indirizzo di esempio per ogni sito.

Un file già scaricato si salta: se uno scarico si interrompe, rilanciandolo riparte da dov'era.
Se qualche immagine fallisce il `.cbr` non si crea e la cartella resta.

## Impostazioni

`impostazioni.ini` in `~/.config/pescatore/` (Linux) o `%APPDATA%\pescatore\` (Windows):

```ini
[Pescatore]
cartella=D:\Foto
formato=auto            ; auto, cartella o cbr
cookie_ehentai=ipb_member_id=…; ipb_pass_hash=…; sk=…
```

I cookie stanno solo in questo file tuo, mai nel codice.

## Provarla su Windows

```
cargo run --release -p pescatore-winui
```

In alto si incolla l'indirizzo (anche più di uno, separati da spazio o a capo), al centro c'è la coda: uno scarico alla volta, con avanzamento, annulla, riprova e «mostra in Esplora file». In basso, cartella e impostazioni.

## Sul Mac

Una finestra nativa (AppKit) con le stesse funzioni: indirizzo in alto, «Coda» e «Completati», cartella e
impostazioni in fondo (anche in Pescatore ▸ Impostazioni…, ⌘,). Usa gli stessi file della versione Windows per
coda e libreria e le parti comuni di [rustbox](https://github.com/andreae75/rustbox).

```
macos/crea-app.sh
```

compila e mette `Pescatore.app` in `~/Applications/Rustbox`, accanto a Retino, che apre i fumetti con «Leggi».
Le impostazioni stanno in `~/Library/Application Support/pescatore/impostazioni.ini`.

## Prove

```
cargo test -p pescatore-nucleo
```

Le prove non usano la rete dei siti: un piccolo server locale prova scarico, ripresa, CBR ed errori.
