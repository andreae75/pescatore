//! Lo scarico di una galleria. Tutto finisce in `<cartella>/<sito>/<nome>/`:
//! le immagini (o il file .cbr) e il log dettagliato dello scarico.

use std::cell::RefCell;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use crate::impostazioni::Impostazioni;
use crate::misure::{Misure, Statistiche, formatta_byte, formatta_durata, formatta_velocita};
use crate::registro::Registro;
use crate::scheda;
use crate::sito::{Formato, Origine, Sito, pulisci, trova};
use crate::video;
use crate::web::Web;

#[derive(Debug, PartialEq, Eq)]
pub enum Esito {
    Scaricata,
    /// C'era già: si riprende da dove si era arrivati.
    Saltata,
    Fallita(String),
}

pub enum Evento {
    Stato(String),
    Titolo {
        titolo: String,
        totale: usize,
    },
    Immagine {
        indice: usize,
        nome: String,
        esito: Esito,
    },
    Impacchetto,
    /// Le cifre aggiornate: dopo ogni immagine.
    Statistiche(Statistiche),
    /// Il file di log di questo scarico.
    Registro(PathBuf),
}

pub struct Risultato {
    /// Il file .cbr, o la cartella con le immagini.
    pub destinazione: PathBuf,
    pub scaricate: usize,
    pub saltate: usize,
    pub fallite: usize,
    pub impacchettato: bool,
    /// Byte scaricati in questo giro e tempo impiegato.
    pub byte: u64,
    pub durata: Duration,
}

/// Il nome del file in fondo a un indirizzo, senza `?…` né `#…`.
fn file_da_url(url: &str) -> String {
    let senza = url.split(['?', '#']).next().unwrap_or(url);
    senza
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("immagine")
        .to_string()
}

/// Dorme a pezzi, per accorgersi subito di una richiesta di annullare.
fn dormi(durata: Duration, annulla: &AtomicBool) {
    let fine = Instant::now() + durata;
    while Instant::now() < fine && !annulla.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(100).min(fine - Instant::now()));
    }
}

fn controlla(annulla: &AtomicBool) -> Result<()> {
    if annulla.load(Ordering::Relaxed) {
        bail!("annullato");
    }
    Ok(())
}

/// Un file .cbr (uno zip, come negli script originali) con questi file.
fn impacchetta(file: &[PathBuf], cbr: &Path) -> Result<()> {
    let mut file = file.to_vec();
    file.sort();
    let parte = cbr.with_extension("cbr.parte");
    let scrivi = || -> Result<()> {
        let mut zip = zip::ZipWriter::new(File::create(&parte)?);
        let opzioni = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for f in &file {
            let nome = f
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| anyhow!("nome strano"))?;
            zip.start_file(nome, opzioni)?;
            std::io::copy(&mut File::open(f)?, &mut zip)?;
        }
        zip.finish()?;
        std::fs::rename(&parte, cbr)?;
        Ok(())
    };
    let esito = scrivi();
    if esito.is_err() {
        let _ = std::fs::remove_file(&parte);
    }
    esito
}

/// Cosa risponde il DNS per il sito di `url`: quando uno scarico fallisce subito, spesso
/// è un filtro DNS (AdGuard, Pi-hole…) che risponde 0.0.0.0 o con una pagina di blocco.
fn diagnosi_dns(url: &str) -> String {
    use std::net::ToSocketAddrs;
    let Some(host) = url
        .split("://")
        .nth(1)
        .and_then(|r| r.split(['/', ':', '?', '#']).next())
        .filter(|h| !h.is_empty())
    else {
        return "DNS: indirizzo senza nome del sito".into();
    };
    match (host, 443).to_socket_addrs() {
        Ok(indirizzi) => {
            let ip: Vec<String> = indirizzi.map(|a| a.ip().to_string()).collect();
            let nullo = !ip.is_empty() && ip.iter().all(|i| i == "0.0.0.0" || i == "::");
            // 94.140.14.35 è la pagina di blocco di AdGuard DNS.
            let adguard = ip.iter().any(|i| i == "94.140.14.35");
            let nota = if nullo {
                " - ATTENZIONE: il DNS risponde 0.0.0.0: il sito è bloccato da un filtro DNS"
            } else if adguard {
                " - ATTENZIONE: è l'indirizzo della pagina di blocco di AdGuard DNS: il sito è bloccato dal filtro"
            } else {
                ""
            };
            format!("DNS: {host} -> {}{nota}", ip.join(", "))
        }
        Err(e) => format!("DNS: {host} non si risolve: {e}"),
    }
}

/// La cartella di uno scarico: `<cartella>/<sito>/<nome dall'indirizzo>`.
pub fn cartella_dello_scarico(sito: &dyn Sito, url: &str, imp: &Impostazioni) -> PathBuf {
    imp.cartella
        .join(pulisci(sito.nome()))
        .join(pulisci(&sito.nome_cartella(url)))
}

/// Scarica la galleria all'indirizzo `url`.
pub fn scarica(
    url: &str,
    imp: &Impostazioni,
    annulla: &AtomicBool,
    evento: &mut dyn FnMut(Evento),
) -> Result<Risultato> {
    let sito = trova(url).ok_or_else(|| anyhow!("non so leggere questo indirizzo"))?;
    scarica_da(sito, url, imp, annulla, evento)
}

/// Come `scarica`, per un sito dato. Scrive il log dello scarico, comunque finisca.
pub fn scarica_da(
    sito: &dyn Sito,
    url: &str,
    imp: &Impostazioni,
    annulla: &AtomicBool,
    evento: &mut dyn FnMut(Evento),
) -> Result<Risultato> {
    let radice = cartella_dello_scarico(sito, url, imp);
    std::fs::create_dir_all(&radice)
        .with_context(|| format!("creazione della cartella {}", radice.display()))?;
    // Due scarichi della stessa galleria insieme si pesterebbero (uno toglie le immagini
    // che l'altro sta per impacchettare): il blocco sul file lo impedisce, anche fra
    // due copie del programma, e sparisce da solo se il programma si chiude.
    let file_blocco = radice.join(".pescatore.lock");
    let mut blocco = fd_lock::RwLock::new(
        std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&file_blocco)
            .with_context(|| format!("creazione di {}", file_blocco.display()))?,
    );
    let esito = match blocco.try_write() {
        Ok(_guardia) => scarica_con_log(sito, url, imp, annulla, evento, &radice),
        Err(_) => Err(anyhow!(
            "Un altro scarico di questa galleria è già in corso ({})",
            radice.display()
        )),
    };
    drop(blocco);
    let _ = std::fs::remove_file(&file_blocco);
    esito
}

/// Lo scarico vero e proprio, con il suo log.
fn scarica_con_log(
    sito: &dyn Sito,
    url: &str,
    imp: &Impostazioni,
    annulla: &AtomicBool,
    evento: &mut dyn FnMut(Evento),
    radice: &Path,
) -> Result<Risultato> {
    let mut registro = Registro::nuovo(radice, sito.nome(), url);
    if let Some(p) = registro.percorso() {
        evento(Evento::Registro(p.to_path_buf()));
    }
    let esito = lavora(sito, url, imp, annulla, evento, &mut registro, radice);
    match &esito {
        Ok(r) => registro.riga(format!(
            "STATISTICHE: {} in {} - velocita media {}",
            formatta_byte(r.byte),
            formatta_durata(r.durata),
            formatta_velocita(r.byte as f64 / r.durata.as_secs_f64().max(0.001))
        )),
        _ => {}
    }
    match &esito {
        Ok(r) => registro.riga(format!(
            "FINE: {}. Scaricate {}, saltate {}, fallite {}. Risultato: {}",
            if r.fallite == 0 {
                "tutto bene"
            } else {
                "con immagini mancanti"
            },
            r.scaricate,
            r.saltate,
            r.fallite,
            r.destinazione.display()
        )),
        Err(e) if e.to_string() == "annullato" => registro.riga("FINE: annullato dall'utente"),
        Err(e) => {
            registro.riga(diagnosi_dns(url));
            registro.riga(format!("FINE: ERRORE\n{e:?}"));
        }
    }
    esito
}

/// La scheda è un di più: se non riesce, il video resta buono. Dà la riga per il log.
fn scheda_del_video(web: &Web, sito: &dyn Sito, url: &str, video: &Path) -> String {
    match scheda::salva(web, sito, url, video) {
        Ok(Some(dove)) => format!("Scheda: {}", dove.display()),
        Ok(None) => "Scheda: il sito non ne ha".into(),
        Err(e) => format!("Scheda non creata: {e:#}"),
    }
}

fn lavora(
    sito: &dyn Sito,
    url: &str,
    imp: &Impostazioni,
    annulla: &AtomicBool,
    evento: &mut dyn FnMut(Evento),
    registro: &mut Registro,
    radice: &Path,
) -> Result<Risultato> {
    let formato = imp.formato.unwrap_or_else(|| sito.formato());
    registro.riga(format!("Sito: {} - indirizzo: {url}", sito.nome()));
    registro.riga(format!(
        "Cartella: {} - formato: {formato:?}{} - cookie: {}",
        radice.display(),
        if imp.formato.is_none() {
            " (automatico)"
        } else {
            ""
        },
        // Il valore dei cookie non va mai nel log.
        if sito.cookie().and_then(|c| imp.cookie(c)).is_some() {
            "impostati"
        } else {
            "no"
        }
    ));
    registro.riga(format!(
        "Regole del sito: {} tentativi per immagine, pausa {} ms",
        sito.tentativi(),
        sito.pausa().as_millis()
    ));

    let web = Web::nuovo(sito.cookie().and_then(|c| imp.cookie(c)));
    let evento = RefCell::new(evento);
    let registro = RefCell::new(registro);
    let manda = |e: Evento| (evento.borrow_mut())(e);
    let scrivi = |t: String| registro.borrow_mut().riga(t);

    let galleria = sito.galleria(&web, url, &|m| {
        scrivi(m.to_string());
        manda(Evento::Stato(m.to_string()))
    })?;
    let totale = galleria.immagini.len();
    if totale == 0 {
        bail!("nessuna immagine trovata");
    }
    scrivi(format!("Titolo: {} - immagini: {totale}", galleria.titolo));
    manda(Evento::Titolo {
        titolo: galleria.titolo.clone(),
        totale,
    });

    let titolo = pulisci(&galleria.titolo);
    // Un video già unito non si riscarica da capo.
    if let Some(fatto) = ["mp4", "ts"]
        .map(|e| radice.join(format!("{titolo}.{e}")))
        .into_iter()
        .find(|f| sito.video() && f.exists())
    {
        scrivi(format!("Video già presente: {}", fatto.display()));
        scrivi(scheda_del_video(&web, sito, url, &fatto));
        return Ok(Risultato {
            destinazione: fatto,
            scaricate: 0,
            saltate: totale,
            fallite: 0,
            impacchettato: false,
            byte: 0,
            durata: Duration::ZERO,
        });
    }
    // I file di questo giro: servono per il CBR, che non deve prendere il log né altro.
    let mut presenti: Vec<PathBuf> = Vec::new();
    let (mut scaricate, mut saltate, mut fallite) = (0, 0, 0);
    let mut misure = Misure::nuove(totale);
    manda(Evento::Statistiche(misure.statistiche()));
    for (i, immagine) in galleria.immagini.iter().enumerate() {
        controlla(annulla)?;
        let indice = i + 1;
        let mut nome_mostrato = format!("{indice:04}");
        let mut esito = Esito::Fallita("nessun tentativo".into());
        let mut byte_immagine = 0u64;
        let tentativi = sito.tentativi().max(1);
        for tentativo in 1..=tentativi {
            let inizio = Instant::now();
            let mut indirizzo = String::new();
            let provato = (|| -> Result<(Esito, u64, PathBuf)> {
                indirizzo = match &immagine.origine {
                    Origine::Url(u) | Origine::Cifrato { url: u, .. } => u.clone(),
                    Origine::Pagina(p) => {
                        scrivi(format!(
                            "{indice:04} tentativo {tentativo}/{tentativi}: leggo la pagina {p}"
                        ));
                        sito.risolvi(&web, p)?
                    }
                };
                let nome = match &immagine.nome {
                    Some(n) => pulisci(n),
                    None => format!("{indice:04}_{}", pulisci(&file_da_url(&indirizzo))),
                };
                nome_mostrato.clone_from(&nome);
                let dest = radice.join(&nome);
                if dest.exists() {
                    return Ok((Esito::Saltata, 0, dest));
                }
                let byte = match &immagine.origine {
                    Origine::Cifrato { chiave, iv, .. } => {
                        let cifrato = web.byte(&indirizzo, &immagine.referer)?;
                        let chiaro = video::decifra(cifrato, chiave, iv)?;
                        let parte = dest.with_extension("parte");
                        std::fs::write(&parte, &chiaro)?;
                        std::fs::rename(&parte, &dest)?;
                        chiaro.len() as u64
                    }
                    _ => web.scarica(&indirizzo, &dest, &immagine.referer, sito.solo_immagini())?,
                };
                Ok((Esito::Scaricata, byte, dest))
            })();
            let durata = inizio.elapsed().as_millis();
            match provato {
                Ok((e, byte, dest)) => {
                    scrivi(match &e {
                        Esito::Saltata => format!("{indice:04} gia presente: {nome_mostrato}"),
                        _ => format!(
                            "{indice:04} ok (tentativo {tentativo}/{tentativi}): {nome_mostrato} - {byte} byte in {durata} ms - {indirizzo}"
                        ),
                    });
                    presenti.push(dest);
                    byte_immagine = byte;
                    esito = e;
                    break;
                }
                Err(e) if tentativo < tentativi => {
                    let attesa = sito.attesa(tentativo);
                    scrivi(format!(
                        "{indice:04} ERRORE (tentativo {tentativo}/{tentativi}, {durata} ms) {indirizzo}\n    {e:#}\n    riprovo tra {} s",
                        attesa.as_secs()
                    ));
                    manda(Evento::Stato(format!(
                        "{indice}/{totale}: tentativo {tentativo} fallito ({e:#}), riprovo"
                    )));
                    dormi(attesa, annulla);
                    controlla(annulla)?;
                }
                Err(e) => {
                    scrivi(format!(
                        "{indice:04} FALLITA dopo {tentativi} tentativi, {indirizzo}\n    {e:#}"
                    ));
                    esito = Esito::Fallita(format!("{e:#}"));
                }
            }
        }
        match esito {
            Esito::Scaricata => {
                scaricate += 1;
                misure.scaricata(byte_immagine);
            }
            Esito::Saltata => {
                saltate += 1;
                misure.saltata();
            }
            Esito::Fallita(_) => {
                fallite += 1;
                misure.fallita();
            }
        }
        manda(Evento::Statistiche(misure.statistiche()));
        manda(Evento::Immagine {
            indice,
            nome: nome_mostrato,
            esito,
        });
        if indice < totale {
            dormi(sito.pausa(), annulla);
        }
    }

    // Con immagini mancanti le immagini restano: rilanciando si riprende da lì.
    if sito.video() && fallite == 0 {
        manda(Evento::Stato("Unisco i pezzi del video...".into()));
        scrivi(format!("Unisco {} pezzi", presenti.len()));
        let destinazione = video::unisci(&presenti, radice, &titolo)?;
        scrivi(scheda_del_video(&web, sito, url, &destinazione));
        for f in &presenti {
            std::fs::remove_file(f).with_context(|| format!("rimozione di {}", f.display()))?;
        }
        return Ok(Risultato {
            destinazione,
            scaricate,
            saltate,
            fallite,
            impacchettato: false,
            byte: misure.statistiche().byte,
            durata: misure.inizio().elapsed(),
        });
    }
    if formato == Formato::Cbr && !sito.video() && fallite == 0 {
        manda(Evento::Impacchetto);
        scrivi(format!("Impacchetto {} file in un CBR", presenti.len()));
        let cbr = radice.join(format!("{titolo}.cbr"));
        impacchetta(&presenti, &cbr)?;
        for f in &presenti {
            std::fs::remove_file(f).with_context(|| format!("rimozione di {}", f.display()))?;
        }
        return Ok(Risultato {
            destinazione: cbr,
            scaricate,
            saltate,
            fallite,
            impacchettato: true,
            byte: misure.statistiche().byte,
            durata: misure.inizio().elapsed(),
        });
    }
    Ok(Risultato {
        destinazione: radice.to_path_buf(),
        scaricate,
        saltate,
        fallite,
        impacchettato: false,
        byte: misure.statistiche().byte,
        durata: misure.inizio().elapsed(),
    })
}

#[cfg(test)]
mod test {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;

    use super::*;
    use crate::sito::{Galleria, Immagine};

    /// Un piccolo server locale: `/ok/N.png` risponde con un'immagine, il resto con 404.
    fn server() -> (String, Arc<AtomicUsize>) {
        let ascolto = TcpListener::bind("127.0.0.1:0").unwrap();
        let indirizzo = format!("http://{}", ascolto.local_addr().unwrap());
        let richieste = Arc::new(AtomicUsize::new(0));
        let conta = richieste.clone();
        std::thread::spawn(move || {
            for flusso in ascolto.incoming().flatten() {
                let mut flusso = flusso;
                let mut buf = [0u8; 2048];
                let n = flusso.read(&mut buf).unwrap_or(0);
                let testo = String::from_utf8_lossy(&buf[..n]).to_string();
                let percorso = testo.split_whitespace().nth(1).unwrap_or("/").to_string();
                conta.fetch_add(1, Ordering::SeqCst);
                let risposta = if percorso.starts_with("/ok/") {
                    let corpo = format!("immagine {percorso}");
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{corpo}",
                        corpo.len()
                    )
                } else if percorso.starts_with("/testo/") {
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno".into()
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        .into()
                };
                let _ = flusso.write_all(risposta.as_bytes());
            }
        });
        (indirizzo, richieste)
    }

    struct Finto {
        base: String,
        percorsi: Vec<&'static str>,
        formato: Formato,
    }

    impl Sito for Finto {
        fn nome(&self) -> &'static str {
            "finto"
        }
        fn indirizzo(&self) -> &'static str {
            "https://prova.test/"
        }
        fn cosa_scarica(&self) -> &'static str {
            "Prova"
        }
        fn esempio(&self) -> &'static str {
            "https://prova.test/x"
        }
        fn riconosce(&self, _: &str) -> bool {
            true
        }
        fn galleria(&self, _: &Web, _: &str, _: &dyn Fn(&str)) -> Result<Galleria> {
            Ok(Galleria {
                titolo: "Una: galleria?".into(),
                immagini: self
                    .percorsi
                    .iter()
                    .map(|p| Immagine {
                        nome: None,
                        origine: Origine::Url(format!("{}{p}?x=1", self.base)),
                        referer: String::new(),
                    })
                    .collect(),
            })
        }
        fn nome_cartella(&self, _: &str) -> String {
            "x".into()
        }
        fn formato(&self) -> Formato {
            self.formato
        }
        fn solo_immagini(&self) -> bool {
            true
        }
        fn pausa(&self) -> Duration {
            Duration::ZERO
        }
        fn tentativi(&self) -> u32 {
            2
        }
        fn attesa(&self, _: u32) -> Duration {
            Duration::ZERO
        }
    }

    fn imposta(nome: &str) -> Impostazioni {
        let d = std::env::temp_dir().join(format!("pescatore-test-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Impostazioni {
            cartella: d,
            ..Default::default()
        }
    }

    fn logs_in(cartella: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(cartella)
            .unwrap()
            .filter_map(Result::ok)
            .map(|v| v.path())
            .filter(|p| p.extension().is_some_and(|e| e == "log"))
            .collect()
    }

    /// Il testo dell'unico log nella cartella dello scarico.
    fn log_in(cartella: &Path) -> String {
        let log = logs_in(cartella);
        assert_eq!(log.len(), 1, "un log per scarico");
        std::fs::read_to_string(&log[0]).unwrap()
    }

    #[test]
    fn diagnosi_del_dns() {
        assert!(diagnosi_dns("https://localhost/x").starts_with("DNS: localhost -> "));
        assert!(diagnosi_dns("nessun indirizzo").contains("senza nome"));
    }

    #[test]
    fn un_solo_scarico_alla_volta_per_cartella() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png"],
            formato: Formato::Cartella,
        };
        let imp = imposta("blocco");
        let cartella = cartella_dello_scarico(&sito, "x", &imp);
        std::fs::create_dir_all(&cartella).unwrap();
        // Un altro scarico (o un'altra copia del programma) tiene la cartella.
        let mut altro = fd_lock::RwLock::new(
            std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(false)
                .open(cartella.join(".pescatore.lock"))
                .unwrap(),
        );
        let tenuta = altro.try_write().unwrap();
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |_| {});
        assert!(r.is_err_and(|e| e.to_string().contains("già in corso")));
        assert!(
            !cartella.join("0001_a.png").exists(),
            "il secondo non deve scaricare nulla"
        );
        drop(tenuta);
        // Libero il blocco, si può scaricare, e il file del blocco non resta.
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!(r.scaricate, 1);
        assert!(!cartella.join(".pescatore.lock").exists());
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn nomi_dagli_indirizzi() {
        assert_eq!(file_da_url("https://x.org/a/b/foto.jpg?k=1#z"), "foto.jpg");
        assert_eq!(file_da_url("https://x.org/"), "immagine");
    }

    #[test]
    fn cartella_con_ripresa_e_log() {
        let (base, richieste) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/ok/b.png"],
            formato: Formato::Cartella,
        };
        let imp = imposta("cartella");
        let mut eventi = Vec::new();
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |e| {
            eventi.push(e)
        })
        .unwrap();
        assert_eq!(
            (r.scaricate, r.saltate, r.fallite, r.impacchettato),
            (2, 0, 0, false)
        );
        // <cartella>/<sito>/<nome dall'indirizzo>
        assert_eq!(r.destinazione, imp.cartella.join("finto").join("x"));
        assert!(r.destinazione.join("0001_a.png").is_file());
        assert!(r.destinazione.join("0002_b.png").is_file());
        assert!(matches!(eventi[0], Evento::Registro(_)));
        assert!(
            eventi
                .iter()
                .any(|e| matches!(e, Evento::Titolo { totale: 2, .. }))
        );
        let log = log_in(&r.destinazione);
        assert!(log.contains("Sito: finto - indirizzo: x"));
        assert!(log.contains("0001 ok (tentativo 1/2): 0001_a.png"));
        assert!(log.contains("FINE: tutto bene. Scaricate 2, saltate 0, fallite 0"));
        assert!(log.contains("STATISTICHE: "));
        // Le statistiche: zero all'inizio, poi dopo ogni immagine.
        let cifre: Vec<&Statistiche> = eventi
            .iter()
            .filter_map(|e| match e {
                Evento::Statistiche(s) => Some(s),
                _ => None,
            })
            .collect();
        assert_eq!(cifre.len(), 3, "una all'inizio e una per immagine");
        assert_eq!((cifre[0].fatte(), cifre[0].totale), (0, 2));
        let ultima = cifre[2];
        assert_eq!((ultima.scaricate, ultima.fatte()), (2, 2));
        // I byte sono quelli veri dei file ("immagine /ok/a.png?x=1" e quello di b: 22 byte l'uno).
        assert_eq!(ultima.byte, 22 + 22);
        assert_eq!(r.byte, 44);
        assert!((ultima.percentuale() - 100.0).abs() < 1e-9);

        // Rilanciando non si riscarica nulla, e si fa un altro log.
        let prima = richieste.load(Ordering::SeqCst);
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert_eq!((r.scaricate, r.saltate), (0, 2));
        assert_eq!(richieste.load(Ordering::SeqCst), prima);
        assert_eq!(logs_in(&r.destinazione).len(), 2);
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn cbr_nella_stessa_cartella_del_log() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/ok/b.png"],
            formato: Formato::Cbr,
        };
        let imp = imposta("cbr");
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |_| {}).unwrap();
        assert!(r.impacchettato);
        let cartella = imp.cartella.join("finto").join("x");
        assert_eq!(r.destinazione, cartella.join("Una_ galleria_.cbr"));
        // Le immagini sciolte si tolgono, il log resta accanto al CBR.
        assert!(!cartella.join("0001_a.png").exists());
        assert!(log_in(&cartella).contains("Impacchetto 2 file in un CBR"));
        let mut zip = zip::ZipArchive::new(File::open(&r.destinazione).unwrap()).unwrap();
        let nomi: Vec<String> = (0..zip.len())
            .map(|i| zip.by_index(i).unwrap().name().unwrap().to_string())
            .collect();
        assert_eq!(
            nomi,
            ["0001_a.png", "0002_b.png"],
            "dentro il CBR non c'è il log"
        );
        let mut contenuto = String::new();
        zip.by_name("0001_a.png")
            .unwrap()
            .read_to_string(&mut contenuto)
            .unwrap();
        assert_eq!(contenuto, "immagine /ok/a.png?x=1");
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn errori_senza_impacchettare_e_nel_log() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/manca.png", "/testo/b.png"],
            formato: Formato::Cbr,
        };
        let imp = imposta("errori");
        let mut esiti = Vec::new();
        let r = scarica_da(&sito, "x", &imp, &AtomicBool::new(false), &mut |e| {
            if let Evento::Immagine { esito, .. } = e {
                esiti.push(esito);
            }
        })
        .unwrap();
        assert_eq!((r.scaricate, r.fallite, r.impacchettato), (1, 2, false));
        assert!(matches!(esiti[1], Esito::Fallita(_)) && matches!(esiti[2], Esito::Fallita(_)));
        assert!(
            r.destinazione.join("0001_a.png").is_file(),
            "le immagini restano per riprendere"
        );
        assert!(
            !r.destinazione.join("0003_b.png").exists(),
            "una pagina non è un'immagine"
        );
        assert!(!r.destinazione.join("0003_b.png.parte").exists());
        let log = log_in(&r.destinazione);
        assert!(log.contains("0002 ERRORE (tentativo 1/2"), "{log}");
        assert!(log.contains("riprovo tra 0 s"));
        assert!(log.contains("0002 FALLITA dopo 2 tentativi"));
        assert!(log.contains("http status: 404"));
        assert!(log.contains("non è un'immagine"));
        assert!(log.contains("FINE: con immagini mancanti. Scaricate 1, saltate 0, fallite 2"));
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn errore_prima_delle_immagini_nel_log() {
        struct Rotto;
        impl Sito for Rotto {
            fn nome(&self) -> &'static str {
                "rotto"
            }
            fn indirizzo(&self) -> &'static str {
                "https://prova.test/"
            }
            fn cosa_scarica(&self) -> &'static str {
                "Prova"
            }
            fn esempio(&self) -> &'static str {
                "https://prova.test/x"
            }
            fn riconosce(&self, _: &str) -> bool {
                true
            }
            fn galleria(&self, _: &Web, _: &str, _: &dyn Fn(&str)) -> Result<Galleria> {
                Err(anyhow!("il sito non risponde")).context("lettura della pagina")
            }
        }
        let imp = imposta("rotto");
        let r = scarica_da(
            &Rotto,
            "https://x.org/g/uno/",
            &imp,
            &AtomicBool::new(false),
            &mut |_| {},
        );
        assert!(r.is_err());
        let cartella = imp.cartella.join("rotto").join("uno");
        let log = log_in(&cartella);
        assert!(log.contains("FINE: ERRORE"));
        assert!(log.contains("lettura della pagina") && log.contains("il sito non risponde"));
        assert!(log.contains("DNS: x.org"), "{log}");
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }

    #[test]
    fn annullare() {
        let (base, _) = server();
        let sito = Finto {
            base,
            percorsi: vec!["/ok/a.png", "/ok/b.png"],
            formato: Formato::Cartella,
        };
        let imp = imposta("annulla");
        let annulla = AtomicBool::new(false);
        let r = scarica_da(&sito, "x", &imp, &annulla, &mut |e| {
            if matches!(e, Evento::Immagine { indice: 1, .. }) {
                annulla.store(true, Ordering::Relaxed);
            }
        });
        assert!(r.is_err_and(|e| e.to_string() == "annullato"));
        let cartella = imp.cartella.join("finto").join("x");
        assert!(cartella.join("0001_a.png").is_file());
        assert!(!cartella.join("0002_b.png").exists());
        assert!(log_in(&cartella).contains("FINE: annullato dall'utente"));
        let _ = std::fs::remove_dir_all(&imp.cartella);
    }
}
