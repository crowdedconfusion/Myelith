//! Integer-KV-Cache
//!
//! Jeder Layer und jeder Head haelt Keys und Values als INT16-Fixed-Point.
//!
//! # 📌 Warum zusammenhaengend und nicht als Karte (2026-09-14)
//!
//! Bis hierher stand jede Position als eigener `Vec<i16>` in einem
//! `BTreeMap`. Die Aufmerksamkeit liest je Token und je Kopf **alle**
//! Positionen, und jede war eine eigene Belegung irgendwo im Speicher.
//! **Gemessen am 4B bei 1 907 Token Kontext:** 63 % eines Decode-Schritts
//! lagen in der Aufmerksamkeit, davon ein Viertel allein im Einsammeln der
//! Positionen aus der Karte; der Decode fiel von 44 auf 108 ms je Token.
//!
//! ⚑ **Jetzt liegt je Ebene und Kopf ein Feld, Position hinter Position.**
//! Das Lesen ist ein Ausschnitt ohne Belegung, und das Punktprodukt laeuft
//! ueber zusammenhaengenden Speicher. **An keiner Zahl aendert das etwas:**
//! gelesen werden dieselben Werte in derselben Reihenfolge.
//!
//! ⚠️ **Eine Luecke gibt es nicht mehr.** Die Karte nahm eine Position
//! hinter dem Ende an und liess die dazwischen einfach aus; die
//! Aufmerksamkeit sah dann weniger Positionen, ohne dass es jemand merkte.
//! Hier ist das ein Abbruch, und wer Positionen von aussen annimmt, prueft
//! vorher mit [`KVCache::laenge`].

pub struct KVCache {
    erste_ebene: usize,
    ebenen: usize,
    koepfe: usize,
    /// Werte je Position in Keys und Values, beim ersten Schreiben
    /// festgelegt; null, solange nichts geschrieben ist.
    breite_k: usize,
    breite_v: usize,
    /// Je Ebene und Kopf ein Feld: `k[(ebene - erste_ebene) * koepfe + kopf]`.
    k: Vec<Vec<i16>>,
    v: Vec<Vec<i16>>,
    /// **Der Zustand der rekurrenten Ebenen**, falls das Modell welche
    /// hat.
    ///
    /// ⚑ **Er wohnt hier und nicht daneben**, weil beide dasselbe sind:
    /// was die Folge mit sich traegt. Zwei Felder nebeneinander liessen
    /// zu, dass jemand das eine kuerzt und das andere vergisst, und
    /// **das waere plausibler, aber falscher Text**.
    zustand: Option<crate::zustandsspeicher::Zustandsspeicher>,
    /// **Die Schluessel der Blockauswahl** (Bauart mit vier Stroemen), je
    /// Ebene: die rohen Schluessel je Position und die fertigen Schluessel je
    /// vollem Block. Leer bei jedem anderen Modell.
    ///
    /// ⚑ **Sie wachsen mit der Folge wie K und V** und werden mit ihnen
    /// gekuerzt; ein Blockschluessel haengt nur an den Positionen seines
    /// Blocks.
    index_roh: Vec<Vec<i16>>,
    index_bloecke: Vec<Vec<i16>>,
    index_breite: usize,
    index_verdichtung: usize,
    /// **Bis zu welcher Position Token durch alle Ebenen dieses Speichers
    /// gelaufen sind** (Fund 704), fortgeschrieben von
    /// [`KVCache::durchgelaufen`].
    ///
    /// 📌 Eine Zustandsschicht legt nichts in `k` ab; ihr Kontext steht im
    /// Zustand, und der zaehlt keine Positionen. Ein Bereich, dessen erste
    /// Ebene eine Zustandsschicht ist, hatte deshalb die Laenge null.
    durch: usize,
    /// **Der Spiegel auf der Karte** (Kartenweg, 12.99i): gilt fuer die
    /// ersten `gespiegelt` Positionen; jede Aenderung ausser dem Anhaengen
    /// verwirft ihn.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) spiegel: Option<crate::kartenweg::KvSpiegel>,
    /// Der Spiegel des Stromwegs (Bauart mit vier Stroemen); verworfen wie
    /// `spiegel`.
    #[cfg(any(feature = "cuda", feature = "rocm"))]
    pub(crate) stromspiegel: Option<crate::stromweg::Stromspiegel>,
}

impl KVCache {
    pub fn new(num_layers: usize, num_heads: usize) -> Self {
        Self::for_range(0, num_layers, num_heads)
    }

    /// KV-Cache für einen Layer-Bereich `[layer_start, layer_end)`,
    /// für Pipeline-Stages, die nur ihre eigenen Layer halten
    /// (indiziert wird mit den absoluten Layer-Indizes, siehe
    /// `TransformerLayer.layer_idx`).
    pub fn for_range(layer_start: usize, layer_end: usize, num_heads: usize) -> Self {
        let ebenen = layer_end.saturating_sub(layer_start);
        let faecher = ebenen * num_heads;
        KVCache {
            zustand: None,
            erste_ebene: layer_start,
            ebenen,
            koepfe: num_heads,
            breite_k: 0,
            breite_v: 0,
            k: vec![Vec::new(); faecher],
            v: vec![Vec::new(); faecher],
            index_roh: vec![Vec::new(); ebenen],
            index_bloecke: vec![Vec::new(); ebenen],
            index_breite: 0,
            index_verdichtung: 0,
            durch: 0,
            #[cfg(any(feature = "cuda", feature = "rocm"))]
            spiegel: None,
            #[cfg(any(feature = "cuda", feature = "rocm"))]
            stromspiegel: None,
        }
    }

    /// **Die Position `position` ist durch alle Ebenen dieses Speichers
    /// gelaufen.** Wer einen Bereich rechnet, ruft das nach der letzten
    /// Ebene; die Laenge waechst nur.
    pub fn durchgelaufen(&mut self, position: usize) {
        self.durch = self.durch.max(position + 1);
    }

    /// Das Fach einer Ebene fuer die Indexschluessel.
    fn indexfach(&self, ebene: usize) -> usize {
        assert!(
            ebene >= self.erste_ebene && ebene < self.erste_ebene + self.ebenen,
            "Indexspeicher: Ebene {ebene} liegt nicht in [{}, {})",
            self.erste_ebene,
            self.erste_ebene + self.ebenen
        );
        ebene - self.erste_ebene
    }

    /// **Schreibt den rohen Indexschluessel einer Position** (hinter das Ende
    /// oder ueber eine schon geschriebene).
    pub fn index_schreiben(&mut self, ebene: usize, pos: usize, schluessel: &[i16]) {
        let f = self.indexfach(ebene);
        if self.index_breite == 0 {
            self.index_breite = schluessel.len();
        }
        let b = self.index_breite;
        assert_eq!(schluessel.len(), b, "Indexspeicher: Breite {} statt {b}", schluessel.len());
        let n = self.index_roh[f].len() / b;
        assert!(pos <= n, "Indexspeicher: Position {pos} hinter dem Ende {n}");
        if pos == n {
            self.index_roh[f].extend_from_slice(schluessel);
        } else {
            self.index_roh[f][pos * b..(pos + 1) * b].copy_from_slice(schluessel);
        }
    }

    /// Der rohe Indexschluessel einer Position.
    pub fn index_roh(&self, ebene: usize, pos: usize) -> &[i16] {
        let b = self.index_breite;
        &self.index_roh[self.indexfach(ebene)][pos * b..(pos + 1) * b]
    }

    /// Wie viele Blockschluessel einer Ebene stehen.
    pub fn index_bloecke(&self, ebene: usize) -> usize {
        self.index_bloecke[self.indexfach(ebene)].len().checked_div(self.index_breite).unwrap_or(0)
    }

    /// **Schreibt den Schluessel eines vollen Blocks**: genau den naechsten.
    pub fn index_block_schreiben(&mut self, ebene: usize, block: usize, schluessel: &[i16]) {
        let f = self.indexfach(ebene);
        assert_eq!(block, self.index_bloecke(ebene), "Indexspeicher: Block {block} ist nicht der naechste");
        assert_eq!(schluessel.len(), self.index_breite, "Indexspeicher: Blockschluessel hat die falsche Breite");
        self.index_bloecke[f].extend_from_slice(schluessel);
        if self.index_verdichtung == 0 && block == 0 {
            // Die Blockgroesse ergibt sich aus der ersten vollen Position.
            self.index_verdichtung = self.index_roh[f].len() / self.index_breite;
        }
    }

    /// Der Schluessel eines vollen Blocks.
    pub fn index_block(&self, ebene: usize, block: usize) -> &[i16] {
        let b = self.index_breite;
        &self.index_bloecke[self.indexfach(ebene)][block * b..(block + 1) * b]
    }

    /// **Kuerzt die Indexschluessel auf `laenge` Positionen**: die rohen auf
    /// `laenge`, die Bloecke auf die, die darin voll sind.
    fn index_kuerzen(&mut self, laenge: usize) {
        let b = self.index_breite;
        let bloecke = laenge.checked_div(self.index_verdichtung).unwrap_or(0);
        for f in self.index_roh.iter_mut() {
            f.truncate(laenge.saturating_mul(b));
        }
        for f in self.index_bloecke.iter_mut() {
            f.truncate(bloecke.saturating_mul(b));
        }
    }

    /// Das Fach einer Ebene und eines Kopfes; ausserhalb des Bereichs ein
    /// Abbruch, wie vorher beim `unwrap` auf der Karte.
    fn fach(&self, layer: usize, head: usize) -> usize {
        assert!(
            layer >= self.erste_ebene && layer < self.erste_ebene + self.ebenen && head < self.koepfe,
            "KV-Speicher: Ebene {layer} Kopf {head} liegt nicht in Ebenen [{}, {}) mit {} Koepfen",
            self.erste_ebene,
            self.erste_ebene + self.ebenen,
            self.koepfe
        );
        (layer - self.erste_ebene) * self.koepfe + head
    }

    /// Wie viele Positionen in einem Fach stehen.
    fn positionen(&self, fach: usize) -> usize {
        self.k[fach].len().checked_div(self.breite_k).unwrap_or(0)
    }

    /// **Schreibt eine Position**: hinter das Ende oder ueber eine schon
    /// geschriebene.
    pub fn write(&mut self, layer: usize, head: usize, pos: usize, key: &[i16], value: &[i16]) {
        let fach = self.fach(layer, head);
        if self.breite_k == 0 && self.breite_v == 0 {
            self.breite_k = key.len();
            self.breite_v = value.len();
        }
        assert!(
            key.len() == self.breite_k && value.len() == self.breite_v && self.breite_k > 0,
            "KV-Speicher: Breite {}/{} statt {}/{}",
            key.len(),
            value.len(),
            self.breite_k,
            self.breite_v
        );
        let n = self.positionen(fach);
        assert!(pos <= n, "KV-Speicher: Position {pos} hinter dem Ende {n} (Ebene {layer}, Kopf {head})");
        let (bk, bv) = (self.breite_k, self.breite_v);
        if pos == n {
            self.k[fach].extend_from_slice(key);
            self.v[fach].extend_from_slice(value);
        } else {
            // Eine ueberschriebene Position: der Spiegel ist veraltet.
            #[cfg(any(feature = "cuda", feature = "rocm"))]
            {
                self.spiegel = None;
                self.stromspiegel = None;
            }
            self.k[fach][pos * bk..(pos + 1) * bk].copy_from_slice(key);
            self.v[fach][pos * bv..(pos + 1) * bv].copy_from_slice(value);
        }
    }

    /// **Die Positionen bis einschliesslich `upto`, als zwei
    /// zusammenhaengende Ausschnitte** (Keys, Values), Position hinter
    /// Position.
    pub fn lesen(&self, layer: usize, head: usize, upto: usize) -> (&[i16], &[i16]) {
        let fach = self.fach(layer, head);
        let n = self.positionen(fach).min(upto.saturating_add(1));
        (&self.k[fach][..n * self.breite_k], &self.v[fach][..n * self.breite_v])
    }

    /// Dasselbe wie [`KVCache::lesen`], je Position ein Ausschnitt.
    pub fn read_scheiben(
        &self,
        layer: usize,
        head: usize,
        upto: usize,
    ) -> (Vec<&[i16]>, Vec<&[i16]>) {
        let (k, v) = self.lesen(layer, head, upto);
        if self.breite_k == 0 {
            return (Vec::new(), Vec::new());
        }
        (k.chunks_exact(self.breite_k).collect(), v.chunks_exact(self.breite_v).collect())
    }

    pub fn read(&self, layer: usize, head: usize, upto: usize) -> (Vec<Vec<i16>>, Vec<Vec<i16>>) {
        let (k, v) = self.read_scheiben(layer, head, upto);
        (k.into_iter().map(<[i16]>::to_vec).collect(), v.into_iter().map(<[i16]>::to_vec).collect())
    }

    /// **Behaelt nur die Positionen unter `laenge`**, in allen Ebenen und
    /// Koepfen. Fuer die Fortsetzung eines Gespraechs, dessen Anfang gleich
    /// geblieben ist (siehe `generate::Fortsetzung`).
    /// **Kuerzt auf `laenge` und gibt zurueck, wie weit es wirklich ging.**
    ///
    /// # ⛔️ Ein rekurrenter Zustand laesst sich nicht kuerzen
    ///
    /// Ein KV-Eintrag je Position ist unabhaengig und laesst sich
    /// wegwerfen. Ein Zustand `S_t` ist das Ergebnis von `t`
    /// Fortschreibungen; es gibt **keinen Weg zurueck** auf Position
    /// `laenge`, ohne von vorn zu rechnen.
    ///
    /// ⚑ **Deshalb der Rueckgabewert.** Hat das Modell rekurrente
    /// Ebenen, wird auf **null** gekuerzt und alles geleert; der
    /// Aufrufer erfaehrt es und setzt dort auf, wo wirklich gekuerzt
    /// wurde. Zu einer frueheren Laenge zurueck geht es nur ueber einen
    /// aufgehobenen Zustand ([`KVCache::zurueck_auf`]).
    ///
    /// 📌 **Ein Wert, den der Aufrufer benutzen MUSS, ist sicherer als
    /// ein Kommentar, den er lesen KANN.** Ohne ihn kuerzte jemand den
    /// KV-Speicher, liesse den Zustand stehen und bekaeme plausiblen,
    /// aber falschen Text; niemand saehe es, weil die Ausgabe gut
    /// aussieht.
    #[must_use]
    pub fn kuerzen(&mut self, laenge: usize) -> usize {
        let wirklich = if self.zustand.is_some() && laenge > 0 {
            0
        } else {
            laenge
        };
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            self.spiegel = None;
            if let Some(s) = self.stromspiegel.as_mut() {
                s.kuerzen(wirklich);
            }
        }
        if let Some(z) = self.zustand.as_mut() {
            if wirklich == 0 {
                z.leeren();
            }
        }
        let (bk, bv) = (self.breite_k, self.breite_v);
        for f in self.k.iter_mut() {
            f.truncate(wirklich.saturating_mul(bk));
        }
        for f in self.v.iter_mut() {
            f.truncate(wirklich.saturating_mul(bv));
        }
        self.index_kuerzen(wirklich);
        self.durch = self.durch.min(wirklich);
        wirklich
    }

    /// **Eine Kopie des rekurrenten Zustands**, falls es einen gibt.
    ///
    /// ⚑ **Aufheben statt zurueckrechnen.** Ein Zustand laesst sich nicht
    /// auf eine fruehere Position zurueckrechnen, aber aufheben: Die Kopie
    /// sind genau die Zahlen, die eine neue Rechnung ueber dieselben Token
    /// ergaebe. Welche Position sie meint, weiss nur der Aufrufer (siehe
    /// `generate::Fortsetzung`); der Speicher selbst zaehlt sie nicht.
    pub fn zustand_kopie(&self) -> Option<crate::zustandsspeicher::Zustandsspeicher> {
        self.zustand.clone()
    }

    /// Wie [`Self::zustand_kopie`], aber in einen vorhandenen Speicher
    /// (`Zustandsspeicher::kopie_in`); `false`: kein Zustand, oder `ziel`
    /// passt nicht (dann ist es unbrauchbar).
    pub fn zustand_kopie_in(&self, ziel: &mut crate::zustandsspeicher::Zustandsspeicher) -> bool {
        self.zustand.as_ref().is_some_and(|z| z.kopie_in(ziel))
    }

    /// **Setzt den Speicher auf eine aufgehobene Stelle zurueck**: den
    /// rekurrenten Zustand auf die Kopie, den KV-Speicher auf `laenge`.
    ///
    /// ⛔️ **Der Aufrufer verbuergt, dass die Kopie genau bei `laenge`
    /// genommen wurde, in derselben Folge.** Das kann nur er wissen; hier
    /// ist es eine Zusicherung und keine Pruefung, und darum ist die
    /// Funktion so eng gefasst wie moeglich.
    pub fn zurueck_auf(&mut self, laenge: usize, zustand: &crate::zustandsspeicher::Zustandsspeicher) {
        // ⚑ **Der Spiegel des Stromwegs bleibt** (2026-12-16): Bis `laenge`
        //   standen dieselben Token, seine Werte dort gelten weiter; vorher
        //   wurde er bei jedem Schritt des Agenten verworfen, neu angelegt,
        //   ganz neu hinaufgeladen, und die Ablaeufe wurden neu aufgenommen.
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            self.spiegel = None;
            if let Some(s) = self.stromspiegel.as_mut() {
                s.kuerzen(laenge);
            }
        }
        match self.zustand.as_mut() {
            Some(z) => z.clone_from(zustand),
            None => self.zustand = Some(zustand.clone()),
        }
        let (bk, bv) = (self.breite_k, self.breite_v);
        for f in self.k.iter_mut() {
            f.truncate(laenge.saturating_mul(bk));
        }
        for f in self.v.iter_mut() {
            f.truncate(laenge.saturating_mul(bv));
        }
        self.index_kuerzen(laenge);
        self.durch = laenge;
    }

    /// Ob ein rekurrenter Zustand mitgefuehrt wird.
    pub fn hat_zustand(&self) -> bool {
        self.zustand.is_some()
    }

    /// **Der Zustandsspeicher, bei Bedarf angelegt.**
    ///
    /// ⚑ **Traege und nicht im Konstruktor**, weil erst das Modell die
    /// Masse kennt und weil ein rein achtsames Modell nichts belegen
    /// soll.
    pub fn zustand_bereit(
        &mut self,
        rekurrent: &[bool],
        koepfe: usize,
        schluessel_dim: usize,
        wert_dim: usize,
        kanaele: usize,
    ) -> &mut crate::zustandsspeicher::Zustandsspeicher {
        self.zustand.get_or_insert_with(|| {
            crate::zustandsspeicher::Zustandsspeicher::neu(
                rekurrent, koepfe, schluessel_dim, wert_dim, kanaele,
            )
        })
    }

    /// Der Zustandsspeicher, falls angelegt.
    pub fn zustand_mut(&mut self) -> Option<&mut crate::zustandsspeicher::Zustandsspeicher> {
        self.zustand.as_mut()
    }

    /// **Wie viele Positionen im Speicher stehen**: die meisten in einem
    /// Fach, mindestens so viele, wie durch alle Ebenen gelaufen sind.
    ///
    /// 📌 **Fund 704 (2026-11-15): Bis hierher zaehlte nur das erste Fach**,
    /// also die erste Ebene des Bereichs. Beim hybriden 35B ist sie oft eine
    /// Zustandsschicht, deren Fach leer bleibt: Die Laenge war null, und ein
    /// Shard wies jede Position hinter dem ersten Stapel als „hinter dem Ende
    /// des KV-Speichers“ ab. Das 35B rechnete so in keinem Pod; alle
    /// Pod-Proben rechnen am 0,6B ohne Zustandsschichten. Gefunden im
    /// Auftragslauf (TESTCLIENT 0.70.0).
    pub fn laenge(&self) -> usize {
        let faecher = (0..self.k.len()).map(|f| self.positionen(f)).max().unwrap_or(0);
        faecher.max(self.durch)
    }

    /// Wie viele Bytes Keys und Values belegen.
    pub fn belegte_bytes(&self) -> usize {
        self.k
            .iter()
            .chain(self.v.iter())
            .chain(self.index_roh.iter())
            .chain(self.index_bloecke.iter())
            .map(|f| f.len() * 2)
            .sum()
    }

    /// Wie viele Positionen eine Ebene (Kopf 0) haelt.
    pub fn positionen_der_ebene(&self, layer: usize) -> usize {
        self.positionen(self.fach(layer, 0))
    }

    pub fn truncate(&mut self, layer: usize, head: usize, max_len: usize) {
        #[cfg(any(feature = "cuda", feature = "rocm"))]
        {
            self.spiegel = None;
            self.stromspiegel = None;
        }
        let fach = self.fach(layer, head);
        let (bk, bv) = (self.breite_k, self.breite_v);
        self.k[fach].truncate(max_len.saturating_mul(bk));
        self.v[fach].truncate(max_len.saturating_mul(bv));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **`kuerzen` laesst genau die Positionen unter der Laenge stehen**,
    /// in jeder Ebene und jedem Kopf, Keys wie Values.
    ///
    /// Die Fortsetzungspruefung im Lader faengt einen Eintrag zu viel nicht:
    /// Die Vorbereitung ueberschreibt die Position hinter dem gemeinsamen
    /// Anfang ohnehin. Wer den Speicher anders kuerzt, etwa beim
    /// Verdichten eines Gespraechs, verlaesst sich aber auf die Grenze.
    /// ⚑ **Fund 704: Ohne Fach zaehlt, was durchgelaufen ist.** Ein Bereich,
    /// dessen erste Ebene nichts in `k` ablegt (eine Zustandsschicht), hat die
    /// Laenge der Positionen, die durch ihn liefen, und auch die einer
    /// spaeteren Ebene mit Fach. Gegenprobe: ohne `durchgelaufen` und ohne
    /// beschriebenes Fach bleibt sie null.
    #[test]
    fn die_laenge_haengt_nicht_an_der_ersten_ebene() {
        let mut cache = KVCache::for_range(0, 4, 2);
        assert_eq!(cache.laenge(), 0);
        for pos in 0..5 {
            cache.durchgelaufen(pos);
        }
        assert_eq!(cache.laenge(), 5, "durchgelaufen, ohne Fach");
        // Eine spaetere Ebene (3) mit Fach, die erste (0) leer.
        let mut zweiter = KVCache::for_range(0, 4, 2);
        for pos in 0..7 {
            zweiter.write(3, 0, pos, &[1], &[1]);
        }
        assert_eq!(zweiter.laenge(), 7, "das laengste Fach zaehlt, nicht das erste");
        assert_eq!(cache.kuerzen(2), 2);
        assert_eq!(cache.laenge(), 2, "kuerzen zieht die Zaehlung mit");
    }

    #[test]
    fn kuerzen_laesst_genau_die_vorderen_positionen_stehen() {
        let mut cache = KVCache::for_range(2, 4, 3);
        for ebene in 2..4 {
            for kopf in 0..3 {
                for pos in 0..6 {
                    cache.write(ebene, kopf, pos, &[pos as i16], &[-(pos as i16)]);
                }
            }
        }
        assert_eq!(cache.laenge(), 6);
        assert_eq!(cache.kuerzen(4), 4, "ohne Zustand kuerzt es auf die gewuenschte Laenge");
        assert_eq!(cache.laenge(), 4);
        for ebene in 2..4 {
            for kopf in 0..3 {
                // `read_scheiben` liest Keys und Values je fuer sich; `read`
                // naehme die Positionen der Keys auch fuer die Values.
                let (k, v) = cache.read_scheiben(ebene, kopf, usize::MAX);
                let erwartet_k: Vec<Vec<i16>> = (0..4).map(|p| vec![p as i16]).collect();
                let erwartet_v: Vec<Vec<i16>> = (0..4).map(|p| vec![-(p as i16)]).collect();
                assert_eq!(k, erwartet_k.iter().map(Vec::as_slice).collect::<Vec<_>>(), "Ebene {ebene} Kopf {kopf}");
                assert_eq!(v, erwartet_v.iter().map(Vec::as_slice).collect::<Vec<_>>(), "Ebene {ebene} Kopf {kopf}");
            }
        }
        // ⚑ Der Rueckgabewert ist die ERREICHTE Laenge, nicht die
        //   gewuenschte: laenger kuerzen geht nicht.
        assert_eq!(cache.kuerzen(9), 9, "gemeldet wird die gewuenschte Laenge");
        assert_eq!(cache.laenge(), 4, "laenger kuerzen aendert nichts");
        assert_eq!(cache.kuerzen(0), 0);
        assert_eq!(cache.laenge(), 0);
        assert_eq!(KVCache::new(0, 0).laenge(), 0, "ohne Ebenen ist der Speicher leer");
    }

    /// **Ueberschreiben ersetzt, Anhaengen verlaengert, und eine Luecke
    /// bricht ab.** Die Karte davor liess eine Luecke stillschweigend zu.
    #[test]
    fn schreiben_ueberschreibt_und_haengt_an() {
        let mut cache = KVCache::for_range(1, 2, 2);
        cache.write(1, 1, 0, &[1, 2], &[3]);
        cache.write(1, 1, 1, &[4, 5], &[6]);
        cache.write(1, 1, 0, &[7, 8], &[9]);
        let (k, v) = cache.lesen(1, 1, 5);
        assert_eq!((k, v), (&[7i16, 8, 4, 5][..], &[9i16, 6][..]));
        assert_eq!(cache.lesen(1, 1, 0), (&[7i16, 8][..], &[9i16][..]), "bis einschliesslich upto");
        assert_eq!(cache.lesen(1, 0, 9), (&[][..], &[][..]), "der andere Kopf ist leer");
        assert_eq!(cache.belegte_bytes(), 12);
        let luecke = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut c = KVCache::for_range(1, 2, 2);
            c.write(1, 0, 1, &[1, 2], &[3]);
        }));
        assert!(luecke.is_err(), "eine Position hinter dem Ende muss abbrechen");
    }
}
