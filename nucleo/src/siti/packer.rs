//! Il «JS Packer» di Dean Edwards: `eval(function(p,a,c,k,e,d){...}('testo',a,c,'parole'.split('|'),0,{}))`.
//! Molti siti ci nascondono gli indirizzi dei video. Qui lo si apre senza eseguire JavaScript:
//! ogni parola del testo è un numero in base `a` che indica una voce del dizionario.

use std::collections::HashMap;

use regex::Regex;

const INIZIO: &str = "eval(function(p,a,c,k,e,";
/// Le cifre del Packer: 0-9, a-z e poi A-Z, fino alla base 62.
const CIFRE: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
/// Un pacchetto può contenerne un altro: oltre questa profondità ci si ferma.
const PROFONDITA: usize = 5;

/// Il testo in chiaro di tutti i pacchetti della pagina, anche di quelli chiusi dentro un altro.
pub fn apri_tutti(pagina: &str) -> Vec<String> {
    let mut aperti = Vec::new();
    raccogli(pagina, 0, &mut aperti);
    aperti
}

fn raccogli(testo: &str, livello: usize, aperti: &mut Vec<String>) {
    if livello >= PROFONDITA {
        return;
    }
    let mut resto = testo;
    while let Some(dove) = resto.find(INIZIO) {
        resto = &resto[dove + INIZIO.len()..];
        if let Some(chiaro) = apri(resto) {
            raccogli(&chiaro, livello + 1, aperti);
            aperti.push(chiaro);
        }
    }
}

/// Apre un pacchetto; `codice` parte subito dopo `eval(function(p,a,c,k,e,`.
fn apri(codice: &str) -> Option<String> {
    // Il corpo della funzione finisce con `return p}(`: lì cominciano gli argomenti.
    let argomenti = &codice[codice.find("return p}(")? + "return p}(".len()..];
    let mut lettore = Lettore { testo: argomenti };
    let p = lettore.stringa()?;
    lettore.segno(',')?;
    let base = lettore.numero()?;
    lettore.segno(',')?;
    let quante = lettore.numero()?;
    lettore.segno(',')?;
    let parole = lettore.stringa()?;
    let separatore = lettore
        .testo
        .trim_start()
        .strip_prefix(".split(")
        .and_then(|r| Lettore { testo: r }.stringa())
        .unwrap_or_else(|| "|".into());
    if !(2..=62).contains(&base) {
        return None;
    }
    let parole: Vec<&str> = parole.split(separatore.as_str()).collect();
    Some(sostituisci(&p, base, quante, &parole))
}

/// Ogni parola che è il numero di una voce non vuota del dizionario diventa quella voce;
/// le altre restano come sono. È quello che fa il Packer nei browser, in un solo passaggio.
fn sostituisci(p: &str, base: usize, quante: usize, parole: &[&str]) -> String {
    let dizionario: HashMap<String, &str> = (0..quante)
        .filter_map(|n| {
            let voce = *parole.get(n)?;
            (!voce.is_empty()).then(|| (in_base(n, base), voce))
        })
        .collect();
    let parola = Regex::new(r"(?-u:\b)\w+(?-u:\b)").unwrap();
    parola
        .replace_all(p, |c: &regex::Captures| {
            let p = &c[0];
            dizionario.get(p).map_or(p, |v| *v).to_string()
        })
        .into_owned()
}

fn in_base(mut n: usize, base: usize) -> String {
    let mut cifre = Vec::new();
    loop {
        cifre.push(CIFRE[n % base]);
        n /= base;
        if n == 0 {
            break;
        }
    }
    cifre.reverse();
    String::from_utf8(cifre).unwrap()
}

/// Legge gli argomenti della chiamata, un pezzo alla volta.
struct Lettore<'a> {
    testo: &'a str,
}

impl Lettore<'_> {
    fn segno(&mut self, atteso: char) -> Option<()> {
        self.testo = self.testo.trim_start().strip_prefix(atteso)?;
        Some(())
    }

    fn numero(&mut self) -> Option<usize> {
        let t = self.testo.trim_start();
        let fine = t.find(|c: char| !c.is_ascii_digit()).unwrap_or(t.len());
        self.testo = &t[fine..];
        t[..fine].parse().ok()
    }

    /// Una stringa JavaScript tra apici o virgolette, con le sequenze `\` sciolte.
    fn stringa(&mut self) -> Option<String> {
        let t = self.testo.trim_start();
        let apice = t.chars().next().filter(|c| *c == '\'' || *c == '"')?;
        let mut fuori = String::new();
        let mut lettere = t[1..].char_indices();
        while let Some((i, c)) = lettere.next() {
            match c {
                c if c == apice => {
                    self.testo = &t[1 + i + 1..];
                    return Some(fuori);
                }
                '\\' => {
                    let (_, dopo) = lettere.next()?;
                    match dopo {
                        'n' => fuori.push('\n'),
                        'r' => fuori.push('\r'),
                        't' => fuori.push('\t'),
                        'b' => fuori.push('\u{8}'),
                        'f' => fuori.push('\u{c}'),
                        'v' => fuori.push('\u{b}'),
                        '0' => fuori.push('\0'),
                        'x' | 'u' => {
                            let quante = if dopo == 'x' { 2 } else { 4 };
                            let cifre: String = (0..quante)
                                .filter_map(|_| lettere.next().map(|x| x.1))
                                .collect();
                            let codice = u32::from_str_radix(&cifre, 16).ok()?;
                            fuori.push(char::from_u32(codice).unwrap_or('\u{fffd}'));
                        }
                        // A capo dentro la stringa: in JavaScript continua la riga.
                        '\n' => {}
                        altro => fuori.push(altro),
                    }
                }
                c => fuori.push(c),
            }
        }
        None
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn numeri_nelle_basi_del_packer() {
        assert_eq!(in_base(0, 16), "0");
        assert_eq!(in_base(15, 16), "f");
        assert_eq!(in_base(36, 62), "A");
        assert_eq!(in_base(62, 62), "10");
    }

    #[test]
    fn apre_un_pacchetto_semplice() {
        let js = r"eval(function(p,a,c,k,e,d){e=function(c){return c};return p}('0 1=\'2\';',3,3,'var|x|ciao'.split('|'),0,{}))";
        assert_eq!(apri_tutti(js), vec!["var x='ciao';"]);
    }

    #[test]
    fn le_parole_senza_voce_restano() {
        // La voce 1 è vuota: la parola «1» resta com'è, e «zz» non è nel dizionario.
        let js = r"eval(function(p,a,c,k,e,d){return p}('0 1 zz',36,2,'uno|'.split('|'),0,{}))";
        assert_eq!(apri_tutti(js), vec!["uno 1 zz"]);
    }

    #[test]
    fn apre_la_pagina_di_njavtv_salvata() {
        let pagina = include_str!("prove/njavtv.html");
        let aperti = apri_tutti(pagina);
        let tutto = aperti.join("\n");
        assert!(tutto.contains(
            "source='https://c.surrit.com/068603c1-e228-4412-af89-f1edb215e8f9/playlist.m3u8'"
        ));
        assert!(tutto.contains(
            "source1280='https://c.surrit.com/068603c1-e228-4412-af89-f1edb215e8f9/720p/video.m3u8'"
        ));
        // Il secondo blocco è un pacchetto dentro un pacchetto dentro un pacchetto.
        assert!(aperti.len() >= 3, "aperti solo {}", aperti.len());
    }
}
