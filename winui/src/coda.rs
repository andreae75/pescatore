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
    pub stato: Stato,
    /// L'ultima cosa che sta facendo ("Leggo la galleria…", "Impacchetto…").
    pub messaggio: String,
    /// Le cifre dello scarico (byte, velocità, tempo che manca…).
    pub statistiche: Statistiche,
    /// Il file di log di questo scarico.
    pub log: Option<PathBuf>,
    pub annulla: Arc<AtomicBool>,
    imp: Impostazioni,
}

#[derive(Default)]
struct Dentro {
    elenco: Vec<Scarico>,
    prossimo: u64,
    lavora: bool,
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
                stato: Stato::InAttesa,
                messaggio: String::new(),
                statistiche: Statistiche::default(),
                log: None,
                annulla: Arc::new(AtomicBool::new(false)),
                imp: imp.clone(),
            });
        }
        self.avvia();
        Ok(())
    }

    pub fn foto(&self) -> Vec<Scarico> {
        self.dentro().elenco.clone()
    }

    /// Ferma quello in corso, o toglie dall'attesa quello che non è ancora partito.
    pub fn annulla(&self, id: u64) {
        let mut d = self.dentro();
        if let Some(s) = d.elenco.iter_mut().find(|s| s.id == id) {
            match s.stato {
                Stato::InCorso => s.annulla.store(true, Ordering::Relaxed),
                Stato::InAttesa => s.stato = Stato::Annullato,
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
            if matches!(s.stato, Stato::InAttesa | Stato::InCorso | Stato::Finito(_)) {
                return;
            }
            s.annulla = Arc::new(AtomicBool::new(false));
            s.fatte = 0;
            s.statistiche = Statistiche::default();
            s.messaggio.clear();
            s.stato = Stato::InAttesa;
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
                let Some(s) = d.elenco.iter_mut().find(|s| s.stato == Stato::InAttesa) else {
                    d.lavora = false;
                    return;
                };
                s.stato = Stato::InCorso;
                (s.id, s.url.clone(), s.imp.clone(), s.annulla.clone())
            };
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
                s.messaggio.clear();
            }
            Evento::Immagine { indice, esito, .. } => {
                s.fatte = indice;
                if let Esito::Fallita(e) = esito {
                    s.messaggio = e;
                }
            }
            Evento::Impacchetto => s.messaggio = "Impacchetto…".into(),
            Evento::Statistiche(st) => s.statistiche = st,
            Evento::Registro(p) => s.log = Some(p),
        });
    }

    fn fine(&self, id: u64, esito: anyhow::Result<pescatore_nucleo::Risultato>) {
        self.con(id, |s| {
            s.messaggio.clear();
            s.stato = match esito {
                Ok(r) if r.fallite == 0 => Stato::Finito(r.destinazione),
                Ok(r) => Stato::ConErrori(r.destinazione, r.fallite),
                Err(e) if e.to_string() == "annullato" => Stato::Annullato,
                Err(e) => Stato::Fallito(format!("{e:#}")),
            };
        });
    }
}
