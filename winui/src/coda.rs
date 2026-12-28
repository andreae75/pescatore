//! La coda degli scarichi: uno alla volta, in un thread a parte.
//! La finestra ne legge ogni tanto una fotografia (`foto`); non aspetta mai il lavoro.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use pescatore_nucleo::sito::trova;
use pescatore_nucleo::{Esito, Evento, Impostazioni, Statistiche, scarica};

#[derive(Clone, PartialEq, Debug)]
pub enum Stato {
    InAttesa,
    InCorso,
    /// Fermato a metà: riprendendo, i file già scaricati si saltano.
    InPausa,
    Finito(PathBuf),
    /// Fatto quasi tutto: la cartella resta, rilanciando si riprende. Numero di immagini mancanti.
    ConErrori(PathBuf, usize),
    Annullato,
    Fallito(String),
}

#[derive(Clone)]
pub struct Scarico {
    pub id: u64,
    pub url: String,
    pub sito: &'static str,
    pub titolo: String,
    pub totale: usize,
    pub fatte: usize,
    /// Com'è andato ogni pezzo, per la mappa a quadratini.
    pub pezzi: Vec<Pezzo>,
    pub stato: Stato,
    /// L'ultima cosa che sta facendo ("Leggo la galleria…", "Impacchetto…").
    pub messaggio: String,
    /// Le cifre dello scarico (byte, velocità, tempo che manca…).
    pub statistiche: Statistiche,
    /// Il file di log di questo scarico.
    pub log: Option<PathBuf>,
    pub annulla: Arc<AtomicBool>,
    /// La prima pagina rimpicciolita, quando lo scarico è finito.
    pub copertina: Option<Arc<[u8]>>,
    /// L'icona del sito, finché non c'è la copertina.
    pub icona: Option<Arc<[u8]>>,
    /// Che cosa fare quando lo scarico in corso si ferma per `annulla`.
    dopo: Dopo,
    imp: Impostazioni,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pezzo {
    DaFare,
    Scaricato,
    /// C'era già dall'altra volta.
    GiaPresente,
    Fallito,
}

#[derive(Clone, Copy, PartialEq)]
enum Dopo {
    Annulla,
    Pausa,
    /// In fondo alla coda, ad aspettare il suo turno.
    Salta,
}

#[derive(Default)]
struct Dentro {
    elenco: Vec<Scarico>,
    prossimo: u64,
    lavora: bool,
    /// «Pausa tutto»: non si parte con il prossimo finché non si riprende.
    ferma: bool,
}

#[derive(Clone, Default)]
pub struct Coda(Arc<Mutex<Dentro>>);

impl Coda {
    fn dentro(&self) -> std::sync::MutexGuard<'_, Dentro> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Mette in coda un indirizzo; errore se nessun sito lo riconosce.
    pub fn aggiungi(&self, url: &str, imp: &Impostazioni) -> Result<(), String> {
        let sito = trova(url).ok_or_else(|| format!("Non so leggere questo indirizzo: {url}"))?;
        {
            let mut d = self.dentro();
            d.prossimo += 1;
            let id = d.prossimo;
            d.elenco.push(Scarico {
                id,
                url: url.to_string(),
                sito: sito.nome(),
                titolo: String::new(),
                totale: 0,
                fatte: 0,
                pezzi: Vec::new(),
                stato: Stato::InAttesa,
                messaggio: String::new(),
                statistiche: Statistiche::default(),
                log: None,
                annulla: Arc::new(AtomicBool::new(false)),
                copertina: None,
                icona: None,
                dopo: Dopo::Annulla,
                imp: imp.clone(),
            });
        }
        self.avvia();
        Ok(())
    }

    pub fn foto(&self) -> (Vec<Scarico>, bool) {
        let d = self.dentro();
        (d.elenco.clone(), d.ferma)
    }

    /// Ferma quello in corso (o tiene fermo uno in attesa) senza perdere quello che ha scaricato.
    pub fn pausa(&self, id: u64) {
        let mut d = self.dentro();
        if let Some(s) = d.elenco.iter_mut().find(|s| s.id == id) {
            match s.stato {
                Stato::InCorso => {
                    s.dopo = Dopo::Pausa;
                    s.annulla.store(true, Ordering::Relaxed);
                }
                Stato::InAttesa => s.stato = Stato::InPausa,
                _ => {}
            }
        }
    }

    pub fn riprendi(&self, id: u64) {
        {
            let mut d = self.dentro();
            let Some(s) = d.elenco.iter_mut().find(|s| s.id == id) else {
                return;
            };
            if s.stato != Stato::InPausa {
                return;
            }
            rimetti_in_attesa(s);
        }
        self.avvia();
    }

    /// Ferma quello in corso e non fa partire gli altri.
    pub fn pausa_tutto(&self) {
        let in_corso = {
            let mut d = self.dentro();
            d.ferma = true;
            d.elenco
                .iter()
                .find(|s| s.stato == Stato::InCorso)
                .map(|s| s.id)
        };
        if let Some(id) = in_corso {
            self.pausa(id);
        }
    }

    pub fn riprendi_tutto(&self) {
        {
            let mut d = self.dentro();
            d.ferma = false;
            d.elenco
                .iter_mut()
                .filter(|s| s.stato == Stato::InPausa)
                .for_each(rimetti_in_attesa);
        }
        self.avvia();
    }

    /// Manda in fondo alla coda quello in corso e passa al prossimo (se ce n'è uno).
    pub fn salta(&self) {
        let mut d = self.dentro();
        if !d.elenco.iter().any(|s| s.stato == Stato::InAttesa) {
            return;
        }
        if let Some(s) = d.elenco.iter_mut().find(|s| s.stato == Stato::InCorso) {
            s.dopo = Dopo::Salta;
            s.annulla.store(true, Ordering::Relaxed);
        }
    }

    /// Scambia di posto uno che aspetta con il vicino che aspetta, sopra o sotto.
    pub fn sposta(&self, id: u64, su: bool) {
        let mut d = self.dentro();
        let aspetta = |s: &Scarico| matches!(s.stato, Stato::InAttesa | Stato::InPausa);
        let Some(i) = d.elenco.iter().position(|s| s.id == id && aspetta(s)) else {
            return;
        };
        let vicino = if su {
            d.elenco[..i].iter().rposition(aspetta)
        } else {
            d.elenco[i + 1..]
                .iter()
                .position(aspetta)
                .map(|j| i + 1 + j)
        };
        if let Some(j) = vicino {
            d.elenco.swap(i, j);
        }
    }

    /// Ferma quello in corso, o toglie dall'attesa quello che non è ancora partito.
    pub fn annulla(&self, id: u64) {
        let mut d = self.dentro();
        if let Some(s) = d.elenco.iter_mut().find(|s| s.id == id) {
            match s.stato {
                Stato::InCorso => s.annulla.store(true, Ordering::Relaxed),
                Stato::InAttesa | Stato::InPausa => s.stato = Stato::Annullato,
                _ => {}
            }
        }
    }

    /// Rimette in coda uno finito male: i file già scaricati si saltano.
    pub fn riprova(&self, id: u64) {
        {
            let mut d = self.dentro();
            let Some(s) = d.elenco.iter_mut().find(|s| s.id == id) else {
                return;
            };
            if matches!(
                s.stato,
                Stato::InAttesa | Stato::InCorso | Stato::InPausa | Stato::Finito(_)
            ) {
                return;
            }
            rimetti_in_attesa(s);
        }
        self.avvia();
    }

    /// Toglie dall'elenco (non il lavoro in corso: quello si annulla prima).
    pub fn rimuovi(&self, id: u64) {
        self.dentro()
            .elenco
            .retain(|s| s.id != id || s.stato == Stato::InCorso);
    }

    /// Toglie in un colpo quelli finiti senza errori; gli altri restano, da riprovare.
    pub fn togli_completati(&self) {
        self.dentro()
            .elenco
            .retain(|s| !matches!(s.stato, Stato::Finito(_)));
    }

    /// Il thread che li fa uno dopo l'altro, finché ce ne sono.
    fn avvia(&self) {
        {
            let mut d = self.dentro();
            if d.lavora {
                return;
            }
            d.lavora = true;
        }
        let coda = self.clone();
        std::thread::spawn(move || coda.lavora());
    }

    fn lavora(&self) {
        loop {
            let (id, url, imp, annulla) = {
                let mut d = self.dentro();
                let ferma = d.ferma;
                let Some(s) = d
                    .elenco
                    .iter_mut()
                    .find(|s| s.stato == Stato::InAttesa)
                    .filter(|_| !ferma)
                else {
                    d.lavora = false;
                    return;
                };
                s.stato = Stato::InCorso;
                (s.id, s.url.clone(), s.imp.clone(), s.annulla.clone())
            };
            // Su un thread suo: un sito lento a darla non deve far aspettare lo scarico.
            let coda = self.clone();
            let indirizzo = url.clone();
            std::thread::spawn(move || {
                let icona = trova(&indirizzo).and_then(crate::libreria::icona_del_sito);
                coda.con(id, |s| s.icona = icona);
            });
            let esito = scarica(&url, &imp, &annulla, &mut |e| self.evento(id, e));
            self.fine(id, esito);
        }
    }

    fn con(&self, id: u64, cambia: impl FnOnce(&mut Scarico)) {
        if let Some(s) = self.dentro().elenco.iter_mut().find(|s| s.id == id) {
            cambia(s);
        }
    }

    fn evento(&self, id: u64, evento: Evento) {
        self.con(id, |s| match evento {
            Evento::Stato(m) => s.messaggio = m,
            Evento::Titolo { titolo, totale } => {
                s.titolo = titolo;
                s.totale = totale;
                s.pezzi = vec![Pezzo::DaFare; totale];
                s.messaggio.clear();
            }
            Evento::Immagine { indice, esito, .. } => {
                s.fatte = indice;
                let pezzo = match esito {
                    Esito::Scaricata => Pezzo::Scaricato,
                    Esito::Saltata => Pezzo::GiaPresente,
                    Esito::Fallita(e) => {
                        s.messaggio = e;
                        Pezzo::Fallito
                    }
                };
                if let Some(p) = indice.checked_sub(1).and_then(|i| s.pezzi.get_mut(i)) {
                    *p = pezzo;
                }
            }
            Evento::Impacchetto => s.messaggio = "Impacchetto…".into(),
            Evento::Statistiche(st) => s.statistiche = st,
            Evento::Registro(p) => s.log = Some(p),
        });
    }

    fn fine(&self, id: u64, esito: anyhow::Result<pescatore_nucleo::Risultato>) {
        // Fuori dal lucchetto: leggere il CBR e rimpicciolire la pagina vuole un po'.
        let copertina = esito
            .as_ref()
            .ok()
            .and_then(|r| crate::libreria::copertina(&r.destinazione));
        let mut d = self.dentro();
        let Some(i) = d.elenco.iter().position(|s| s.id == id) else {
            return;
        };
        let s = &mut d.elenco[i];
        s.messaggio.clear();
        s.copertina = copertina;
        let dopo = std::mem::replace(&mut s.dopo, Dopo::Annulla);
        s.stato = match esito {
            Ok(r) if r.fallite == 0 => Stato::Finito(r.destinazione),
            Ok(r) => Stato::ConErrori(r.destinazione, r.fallite),
            Err(e) if e.to_string() == "annullato" => match dopo {
                Dopo::Annulla => Stato::Annullato,
                Dopo::Pausa => Stato::InPausa,
                Dopo::Salta => {
                    rimetti_in_attesa(s);
                    let saltato = d.elenco.remove(i);
                    d.elenco.push(saltato);
                    return;
                }
            },
            Err(e) => Stato::Fallito(format!("{e:#}")),
        };
    }
}

/// Di nuovo in attesa, con un interruttore nuovo: i file già scaricati si saltano.
fn rimetti_in_attesa(s: &mut Scarico) {
    s.annulla = Arc::new(AtomicBool::new(false));
    s.dopo = Dopo::Annulla;
    s.fatte = 0;
    s.statistiche = Statistiche::default();
    s.messaggio.clear();
    s.stato = Stato::InAttesa;
}
