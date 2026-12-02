# Pescatore

Scarica gallerie di immagini da alcuni siti, in Rust. Come Rustabile: una parte comune
(`nucleo/`) e due finestre: WinUI 3 per Windows (`winui/`) e GTK4 per Linux (da fare).

Nasce dalla raccolta di script Python `my-scripts`, che sostituisce.

## Siti

| Sito | Cosa scarica | Come lo lascia |
|---|---|---|
| 4chan | le immagini di un thread (`boards.4chan.org/<bacheca>/thread/<numero>`) | una cartella |
| e-hentai / exhentai | una galleria (cookie facoltativi) | un file `.cbr` |
| hentaifox | una galleria | un file `.cbr` |
| freexcafe | una galleria | una cartella |
| hentai-ita.io | un capitolo (le immagini sono tutte nella pagina) | un file `.cbr` |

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

## Prove

```
cargo test -p pescatore-nucleo
```

Le prove non usano la rete dei siti: un piccolo server locale prova scarico, ripresa, CBR ed errori.
