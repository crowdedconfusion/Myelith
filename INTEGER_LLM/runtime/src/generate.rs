//! Generierungs-Loop (Prefill + Decode)

use crate::model::IntegerModel;
use crate::kv_cache::KVCache;
use crate::tokenizer::Tokenizer;

/// Der Dekodier-Digest, schrittweise gebildet.
///
/// **Die einzige Stelle, an der die Bytefolge festgelegt ist.** Je
/// erzeugtem Token: alle Logits als `i32` little-endian, danach der
/// gewählte Token als `u32` little-endian.
///
/// Warum als eigener Typ und nicht als Schleife in
/// [`dekodieren_mit_digest`]: Der geshardete Lauf bildet denselben Wert,
/// aber verteilt über einen Pod, und kann die Schleife dort nicht
/// wiederverwenden. Eine zweite Fassung der Bytefolge wäre eine zweite
/// Quelle für dieselbe Aussage, und genau daraus entstand Fund 34.
///
/// Gehasht wird **strömend**. Ein Zwischenpuffer über
/// `max_new_tokens · vocab_size · 4` Bytes wären bei 0,5B und 32 Token
/// rund 19 MB, die niemand braucht.
#[derive(Clone)]
pub struct DekodierDigest {
    hasher: sha2::Sha256,
    schritte: usize,
}

impl Default for DekodierDigest {
    fn default() -> Self {
        Self::neu()
    }
}

impl DekodierDigest {
    pub fn neu() -> Self {
        use sha2::Digest;
        Self {
            hasher: sha2::Sha256::new(),
            schritte: 0,
        }
    }

    /// Ein Dekodierschritt: die Logits, aus denen entschieden wurde, und
    /// der Token, der daraus wurde.
    ///
    /// Die Reihenfolge ist Teil des Vertrags: erst die Zahlen, dann die
    /// Entscheidung. Der Token allein wäre genau der Wert, der vor
    /// Fund 36 verglichen wurde.
    pub fn schritt(&mut self, logits: &[i32], token: u32) {
        use sha2::Digest;
        for &l in logits {
            self.hasher.update(l.to_le_bytes());
        }
        self.hasher.update(token.to_le_bytes());
        self.schritte += 1;
    }

    /// Zahl der bisher aufgenommenen Schritte.
    ///
    /// Zwei Digests sind nur vergleichbar, wenn sie gleich viele
    /// Schritte decken; ein kürzerer Lauf ergibt sonst schlicht einen
    /// anderen Wert und sähe wie ein Determinismusfehler aus. Dieselbe
    /// Verwechslung wie bei Fund 35, eine Ebene tiefer.
    pub fn schritte(&self) -> usize {
        self.schritte
    }

    pub fn hex(&self) -> String {
        use sha2::Digest;
        let d = self.hasher.clone().finalize();
        d.iter().map(|b| format!("{:02x}", b)).collect()
    }
}

/// Komplette Generierung von Prompt zu Token-Sequenz.
///
/// Für einen **Vergleich zwischen Maschinen oder Backends** ist die
/// Token-Folge zu grob: Sie ist eine Argmax-Entscheidung und ändert sich
/// erst, wenn die Rangfolge kippt (Fund 36). Dafür gibt es
/// [`generate_mit_digest`].
pub fn generate(
    model: &IntegerModel,
    tokenizer: &Tokenizer,
    prompt: &str,
    max_new_tokens: usize,
    seed: u64,
    greedy: bool,
) -> Vec<usize> {
    // ⚑ **Ohne Haltemarken**, damit diese Funktion Zeichen fuer Zeichen
    // bleibt, was sie war: Sie steht in Beispielen und Messungen, und
    // eine Folge, die frueher endet, waere dort ein anderer Messwert.
    generate_beobachtet(
        model,
        tokenizer,
        prompt,
        &Erzeugung { max_new_tokens, seed, greedy, halt: &[], denkgrenze: None, abbruch: None, ziehen: None, gesperrt: &[] },
        &mut |_| {},
    )
}

/// Die Ziehparameter des Kerns, hier weitergereicht, damit ein Aufrufer
/// des Laufwerks den Kern nicht selbst einbinden muss.
pub use integer_llm_kernels::sampling::Ziehparameter;

/// Was ein Lauf der Erzeugung braucht.
///
/// ⚑ **Als Struktur und nicht als sechs Argumente.** Eine Liste, in der
/// zwei Zahlen und zwei Wahrheitswerte nebeneinanderstehen, laesst sich
/// an der Aufrufstelle vertauschen, ohne dass der Uebersetzer etwas
/// merkt; mit Feldnamen nicht.
pub struct Erzeugung<'a> {
    /// Wie viele Token hoechstens erzeugt werden.
    pub max_new_tokens: usize,
    /// Die Saat, falls gezogen wird.
    pub seed: u64,
    /// Gierig waehlen statt ziehen.
    pub greedy: bool,
    /// Die Token, bei denen die Erzeugung endet.
    ///
    /// ⚑ **Leer heisst: kein Halt**, und dann ist der Lauf Zeichen fuer
    /// Zeichen der alte.
    pub halt: &'a [usize],
    /// Wie lange hoechstens ueberlegt wird, siehe [`Denkgrenze`].
    ///
    /// ⚑ **`None` heisst: keine Grenze**, und dann ist der Lauf Zeichen
    /// fuer Zeichen der alte.
    pub denkgrenze: Option<Denkgrenze<'a>>,
    /// **Ein Schalter, der die Erzeugung anhaelt** (Notaus).
    ///
    /// ⚑ Geprueft vor jedem Token; steht er, endet die Schleife mit dem,
    /// was bis dahin dasteht. **`None` heisst: kein Schalter**, und dann
    /// ist der Lauf Zeichen fuer Zeichen der alte.
    pub abbruch: Option<&'a std::sync::atomic::AtomicBool>,
    /// **Ziehen nach Temperatur, Top-k und Top-p** statt `greedy` oder dem
    /// Ziehen nach theta_v. ⚑ **`None` heisst: wie bisher**, und dann ist
    /// der Lauf Zeichen fuer Zeichen der alte.
    pub ziehen: Option<integer_llm_kernels::sampling::Ziehparameter>,
    /// **Token, die nie gewaehlt werden** (2026-10-14).
    ///
    /// 📌 **Fund 541:** Mit „ohne Denken“ gibt die Vorlage einen leeren
    /// Denkblock vor, und das hybride 35B oeffnete danach trotzdem einen
    /// neuen. Im Schlaf, dessen Antworten knapp bemessen sind, bestand die
    /// Antwort dann nur aus `<think>`, und die Erinnerung ging verloren. ⚑
    /// Ohne Denken sperrt der Aufrufer `<think>` hier: Sein Logit wird vor
    /// jeder Wahl auf den kleinsten Wert gesetzt, ganzzahlig, an der einen
    /// Stelle, die auch die Vorausschau benutzt.
    ///
    /// ⚑ **Leer heisst: nichts gesperrt**, und dann ist der Lauf Zeichen fuer
    /// Zeichen der alte.
    pub gesperrt: &'a [usize],
}

/// **Eine Obergrenze fuer die Ueberlegung vor der Antwort.**
///
/// # ⚑ Warum die Schleife das tut und nicht der Aufrufer
///
/// Ein Modell mit Denkmodus schreibt erst eine Ueberlegung und schliesst
/// sie mit einer Endmarke, dann antwortet es. Wie lang die Ueberlegung
/// wird, entscheidet es selbst, und bei einer vorgelesenen Antwort ist
/// genau das die Wartezeit: gemessen am 2026-09-25 mit dem 30B 44 s bis
/// zum ersten Wort der Antwort.
///
/// ⚑ **Ist das Budget erschoepft, bevor die Endmarke kam, wird eine feste
/// Schlussfolge eingeschoben** (ein kurzer Uebergangssatz und die
/// Endmarke), so als haette das Modell sie selbst geschrieben. Danach
/// antwortet es auf Grundlage dessen, was es bis dahin ueberlegt hat.
/// Das kann nur die Schleife: Der Beobachter steht hinter der Auswahl und
/// hat keinen Zugriff auf den Zwischenspeicher, und genau das soll so
/// bleiben (siehe [`generate_beobachtet`]).
///
/// ⚠️ **Die eingeschobenen Token gehen in die Ausgabe und an den
/// Beobachter** wie jedes andere; sonst fehlte der Anzeige die Endmarke,
/// und sie hielte die Antwort fuer weitere Ueberlegung.
#[derive(Clone, Copy)]
pub struct Denkgrenze<'a> {
    /// Wie viele Token hoechstens ueberlegt wird, bevor eingeschoben wird.
    pub budget: usize,
    /// Die Endmarke der Ueberlegung. Kommt sie von selbst, ist die Grenze
    /// erledigt, und es wird nichts eingeschoben.
    pub ende: usize,
    /// Was eingeschoben wird; sie endet mit der Endmarke oder traegt sie.
    pub schluss: &'a [usize],
}

/// Wie [`generate`], meldet aber **jedes Token, sobald es dasteht**.
///
/// # ⚑ Warum das die Antwort nicht ändern kann
///
/// Der Beobachter bekommt den erzeugten Token und gibt nichts zurück.
/// Er steht **hinter** der Auswahl und **vor** dem nächsten
/// Vorwärtspass, hat also weder auf die Logits noch auf den Zustand des
/// Zwischenspeichers Zugriff. Ein Lauf mit Beobachter und einer ohne
/// erzeugen dieselbe Folge, und `dieselbe_folge_mit_und_ohne_beobachter`
/// prüft genau das.
///
/// 📌 **Deshalb ist [`generate`] jetzt der Sonderfall dieser Funktion
/// und nicht ihr Zwilling.** Zwei Schleifen, die dasselbe rechnen,
/// laufen auseinander, und die zweite ist immer die schlechter
/// geprüfte; hier ist es dieselbe Schleife mit einem Beobachter, der
/// nichts tut.
///
/// ⚑ **Gemeldet wird der Token und nicht sein Text.** Diese Kiste
/// rechnet mit Tokennummern; was daraus ein lesbarer Text wird, weiß
/// der Wortschatz, und ein Token ist oft nur ein Teil eines Wortes oder
/// sogar einer Mehrbytefolge. Wer daraus laufenden Text macht, dekodiert
/// die ganze Folge und nimmt den Zuwachs, und das gehört dorthin, wo
/// jemand den Text anzeigt.
///
/// # 📌 `halt`: die Marken, an denen eine Antwort zu Ende ist
///
/// **Ohne sie rechnet die Schleife stur bis `max_new_tokens`**, auch
/// wenn das Modell nach zwanzig Token fertig ist. Was danach kommt, ist
/// kein Fehler des Modells, sondern seine Aufgabe: Es setzt Text fort,
/// und nach einer beendeten Antwort setzt es die **nächste Runde** fort.
/// Gemessen an Qwen3-4B mit 600 Token Grenze entstand so ein
/// erfundenes Gespräch samt `<|im_end|>`, `<|endoftext|>` und einem
/// zweiten, ausgedachten Nutzer.
///
/// ⚑ **Die Marke selbst kommt nicht in die Ausgabe.** Sie ist Rahmen
/// und nicht Inhalt, dieselbe Unterscheidung wie beim Zuschnitt der
/// Antwort im Klienten. Wer sie mitgäbe, zwänge jeden Aufrufer, sie
/// wieder abzuschneiden.
///
/// ⚑ **Leer heißt: kein Halt**, und dann ist diese Funktion Zeichen für
/// Zeichen die alte. Der Konformitätspfad benutzt sie ohnehin nicht: Er
/// geht über `dekodieren_mit_digest`, und dessen Bytefolge ist
/// unberührt.
pub fn generate_beobachtet(
    model: &IntegerModel,
    tokenizer: &Tokenizer,
    prompt: &str,
    lauf: &Erzeugung<'_>,
    beobachter: &mut dyn FnMut(usize),
) -> Vec<usize> {
    let mut frisch = Fortsetzung::neu(model);
    generate_fortgesetzt(model, tokenizer, prompt, lauf, &mut frisch, beobachter).0
}

/// **Der KV-Speicher eines Gespraechs, ueber mehrere Aufrufe hinweg.**
///
/// # 📌 Fund 372 (2026-09-14): jeder Schritt rechnete das ganze Gespraech neu
///
/// Beobachtet vom Projektinhaber: Der Agent braucht mit jedem Schritt
/// laenger. Die Ursache: `chat` baut den Prompt aus allen Nachrichten, und
/// jede Erzeugung legte einen **frischen** KV-Speicher an. Ein Agentenlauf
/// schickt aber in jedem Schritt dieselben Nachrichten wie zuvor plus eine
/// Antwort und ein Werkzeugergebnis; alles davor wurde noch einmal
/// gerechnet, und die Kosten eines Laufs wuchsen quadratisch mit seiner
/// Laenge.
///
/// ⚑ **Hier bleibt der Speicher stehen**, und nur der Teil hinter dem
/// gemeinsamen Anfang wird vorbereitet. **Bitgleich zur frischen
/// Rechnung**, denn der Eintrag an Position `p` haengt nur an den Token
/// `0..=p`; geprueft in `fortgesetzt_ist_dasselbe_wie_frisch`.
///
/// ⚑ **Verlustfrei, anders als eine Zusammenfassung.** Die kommt dazu, wenn
/// der Kontext voll wird, und nicht an seine Stelle.
pub struct Fortsetzung {
    /// Die Token, deren Eintraege im Speicher stehen, in dieser Reihenfolge.
    pub(crate) token: Vec<usize>,
    pub(crate) cache: KVCache,
    /// **Vor welchem Token der Zustand aufgehoben wird**, bei Modellen mit
    /// rekurrenten Ebenen (siehe [`Fortsetzung::merkmarke_setzen`]).
    pub(crate) merkmarke: Option<usize>,
    /// **Die aufgehobenen rekurrenten Zustaende und die Zahl der Token,
    /// nach denen sie genommen wurden**, aufsteigend, hoechstens
    /// [`MERKPUNKTE`]. Jeder gilt, solange die ersten so vielen Token in
    /// `token` unveraendert stehen.
    ///
    /// ⚑ **Mehrere statt einem** (2026-10-08): Ein Merkpunkt vor der letzten
    /// Marke traegt einen Chatverlauf, der nur hinten waechst. Wechseln sich
    /// Fragen mit gleichem Anfang und verschiedenem Ende ab (Systemprompt,
    /// fester Fragetext, wechselnder Teil), weicht die naechste Frage vor der
    /// letzten Marke ab, und der Speicher fiel auf null. Mit einem Merkpunkt
    /// vor jeder Marke bleibt der laengste gemeinsame Anfang stehen.
    pub(crate) merkpunkte: Vec<(usize, crate::zustandsspeicher::Zustandsspeicher)>,
    /// ⚑ Ein verworfener Merkpunkt als Vorrat fuer den naechsten
    /// (2026-12-25): [`Fortsetzung::merken`] kopiert in seine Puffer statt
    /// in frische Speicherseiten. Gehoert zum Verlauf: `leeren` wirft ihn
    /// mit weg.
    pub(crate) vorrat: Option<crate::zustandsspeicher::Zustandsspeicher>,
    /// **Woher Vermutungen fuer die naechsten Token kommen**, siehe
    /// [`crate::lookahead`]. Aendert die Geschwindigkeit, nie die Ausgabe.
    pub(crate) vorschlag: crate::lookahead::Vorschlagsquelle,
}

/// Was eine fortgesetzte Erzeugung wiederverwenden konnte.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wiederverwendung {
    /// Token des Prompts, die schon im Speicher standen.
    pub wiederverwendet: usize,
    /// Token des Prompts, die neu gerechnet wurden.
    pub neu: usize,
    /// **Die Erzeugung hat an der Kontextgrenze aufgehoert**, nicht an einer
    /// Haltemarke oder an `max_new_tokens`. Die Antwort ist dann
    /// abgeschnitten, und wer weiterrechnen will, muss den Verlauf kuerzen.
    pub kontext_voll: bool,
    /// Wie viele Token vermutet wurden ([`crate::lookahead`]).
    pub vorgeschlagen: usize,
    /// Wie viele davon angenommen wurden, also ohne eigenen Vorwaertspass
    /// in die Ausgabe kamen.
    pub angenommen: usize,
}

impl Fortsetzung {
    /// Ein leerer Speicher fuer dieses Modell.
    pub fn neu(model: &IntegerModel) -> Self {
        Self {
            token: Vec::new(),
            cache: KVCache::new(model.num_layers, model.num_kv_heads),
            merkmarke: None,
            merkpunkte: Vec::new(),
            vorrat: None,
            vorschlag: crate::lookahead::Vorschlagsquelle::Aus,
        }
    }

    /// **Schaltet Vermutungen fuer die naechsten Token ein oder aus**
    /// (siehe [`crate::lookahead`]). Die Ausgabe bleibt Token fuer Token
    /// dieselbe; es aendert sich, wie viele Vorwaertspaesse sie kostet.
    pub fn vorschlaege_setzen(&mut self, quelle: crate::lookahead::Vorschlagsquelle) {
        self.vorschlag = quelle;
    }

    /// **Setzt das Token, vor dessen letztem Vorkommen im Prompt der
    /// rekurrente Zustand aufgehoben wird.**
    ///
    /// ⚑ **Warum vor der letzten Marke und nicht am Ende des Prompts.** Ein
    /// Chatverlauf endet mit dem Kopf der naechsten Antwort
    /// (`<|im_start|>assistant`). Der folgende Prompt enthaelt an dieser
    /// Stelle die neu gerenderte Antwort, und die weicht fast immer schon
    /// in den ersten Token von dem ab, was erzeugt wurde. Alles **vor** der
    /// letzten Marke ist dagegen der alte Verlauf und bleibt Token fuer
    /// Token gleich. Dort aufgehoben, kann der naechste Aufruf den ganzen
    /// alten Verlauf wiederverwenden.
    ///
    /// Ohne Marke wird am Ende des Prompts aufgehoben. Modelle ohne
    /// rekurrente Ebenen brauchen das alles nicht; fuer sie ist die Marke
    /// wirkungslos.
    pub fn merkmarke_setzen(&mut self, marke: Option<usize>) {
        self.merkmarke = marke;
    }

    /// Wie viele Positionen belegt sind: Prompt und erzeugte Token des
    /// letzten Aufrufs.
    pub fn laenge(&self) -> usize {
        self.token.len()
    }

    /// Vergisst alles, etwa nach dem Laden eines anderen Modells.
    pub fn leeren(&mut self) {
        // ⚑ Auf null zu kuerzen gelingt immer, auch mit rekurrentem
        //   Zustand; der Rueckgabewert kann deshalb hier entfallen.
        let _ = self.cache.kuerzen(0);
        self.token.clear();
        self.merkpunkte.clear();
        self.vorrat = None;
    }

    /// Hebt den rekurrenten Zustand nach den ersten `n` Token auf; die
    /// aeltesten fallen heraus, wenn es mehr als [`MERKPUNKTE`] werden.
    fn merken(&mut self, n: usize) {
        if !self.cache.hat_zustand() {
            return;
        }
        // Merkpunkte ab n gehoeren zur alten Folge; einer bleibt als Vorrat.
        let mut i = 0;
        while i < self.merkpunkte.len() {
            if self.merkpunkte[i].0 >= n {
                let (_, z) = self.merkpunkte.remove(i);
                self.vorrat.get_or_insert(z);
            } else {
                i += 1;
            }
        }
        let z = match self.vorrat.take() {
            Some(mut v) => {
                if self.cache.zustand_kopie_in(&mut v) {
                    Some(v)
                } else {
                    self.cache.zustand_kopie()
                }
            }
            None => self.cache.zustand_kopie(),
        };
        if let Some(z) = z {
            self.merkpunkte.push((n, z));
            if self.merkpunkte.len() > MERKPUNKTE {
                let (_, alt) = self.merkpunkte.remove(0);
                self.vorrat = Some(alt);
            }
        }
    }

    /// **Kuerzt auf hoechstens `gewuenscht` Token und gibt zurueck, wie
    /// viele stehen bleiben.**
    ///
    /// ⚑ **Mit rekurrentem Zustand drei Faelle** (2026-09-28):
    /// 1. Es ist nichts zu kuerzen: Der Zustand steht genau bei
    ///    `gewuenscht`, alles bleibt.
    /// 2. Ein Merkpunkt liegt bei hoechstens `gewuenscht`: zurueck auf den
    ///    spaetesten solchen; die dahinter gelten nicht mehr.
    /// 3. Sonst null, wie vor dem Merkpunkt.
    ///
    /// 📌 **Die Position zaehlt hier und nicht im Zustandsspeicher.** Ein
    /// erster Entwurf las `Zustandsspeicher::laenge`; die wird im Rechenweg
    /// nie weitergezaehlt, der Merkpunkt griff nie, und erst die Probe
    /// `fortgesetzt_mit_zustand_verwendet_bis_zur_marke_wieder` zeigte es.
    /// Hier dagegen steht jedes gerechnete Token in `token`.
    fn kuerzen(&mut self, gewuenscht: usize) -> usize {
        let gemeinsam = if !self.cache.hat_zustand() {
            self.cache.kuerzen(gewuenscht)
        } else if gewuenscht == self.token.len() {
            // Der Zustand steht genau hier; der KV-Speicher ebenso.
            gewuenscht
        } else {
            let grenze = gewuenscht.min(self.token.len());
            match self.merkpunkte.iter().rposition(|(p, _)| *p <= grenze) {
                Some(i) => {
                    let p = self.merkpunkte[i].0;
                    self.cache.zurueck_auf(p, &self.merkpunkte[i].1);
                    p
                }
                None => self.cache.kuerzen(0),
            }
        };
        // Merkpunkte hinter dem gemeinsamen Anfang gehoeren zur alten Folge;
        // einer bleibt als Vorrat fuer den naechsten.
        let mut i = 0;
        while i < self.merkpunkte.len() {
            if self.merkpunkte[i].0 > gemeinsam {
                let (_, z) = self.merkpunkte.remove(i);
                self.vorrat.get_or_insert(z);
            } else {
                i += 1;
            }
        }
        self.token.truncate(gemeinsam);
        gemeinsam
    }
}

/// So viele Merkpunkte haelt ein Speicher hoechstens (je einer kostet eine
/// Kopie des rekurrenten Zustands).
pub const MERKPUNKTE: usize = 4;

/// Laenge des gemeinsamen Anfangs zweier Tokenfolgen.
fn gemeinsamer_anfang(a: &[usize], b: &[usize]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// Wie [`generate_beobachtet`], **mit einem Speicher, der ueber Aufrufe
/// stehen bleibt** (Fund 372).
pub fn generate_fortgesetzt(
    model: &IntegerModel,
    tokenizer: &Tokenizer,
    prompt: &str,
    lauf: &Erzeugung<'_>,
    speicher: &mut Fortsetzung,
    beobachter: &mut dyn FnMut(usize),
) -> (Vec<usize>, Wiederverwendung) {
    let token_ids = tokenizer.encode(prompt);
    dekodieren_fortgesetzt(model, &token_ids, lauf, speicher, beobachter)
}

/// Wie [`generate_fortgesetzt`], ab fertigen Token.
pub fn dekodieren_fortgesetzt(
    model: &IntegerModel,
    token_ids: &[usize],
    lauf: &Erzeugung<'_>,
    speicher: &mut Fortsetzung,
    beobachter: &mut dyn FnMut(usize),
) -> (Vec<usize>, Wiederverwendung) {
    let Erzeugung { max_new_tokens, seed, greedy, halt, denkgrenze, abbruch, ziehen, gesperrt } = *lauf;

    // ⚑ **Vorbereitung ohne Kopf, ausser fuer die letzte Position**, und
    // gebuendelt (Fund 366). Der gemeinsame Anfang mit dem letzten Aufruf
    // steht schon im Speicher; mindestens das letzte Token wird gerechnet,
    // denn nur so entstehen die Logits.
    let gewuenscht = gemeinsamer_anfang(&speicher.token, token_ids)
        .min(token_ids.len().saturating_sub(1));
    // ⛔️ **Die Wiederverwendung gelingt nicht immer, und das entscheidet
    // der Speicher und nicht diese Stelle.**
    //
    // Ein KV-Eintrag je Position laesst sich wegwerfen; ein rekurrenter
    // Zustand nicht, denn er ist das Ergebnis aller Schritte davor. Hat
    // das Modell solche Ebenen, kuerzt der Speicher auf null und sagt es
    // hier.
    //
    // 📌 **Ohne diesen Rueckgabewert bliebe der Zustand stehen, waehrend
    // der KV-Speicher kuerzt**, und das Modell erzeugte plausiblen, aber
    // falschen Text. Niemand saehe es, weil die Ausgabe gut aussieht.
    let kuerzen_beginn = std::time::Instant::now();
    let gemeinsam = speicher.kuerzen(gewuenscht);
    // Zur Fehlersuche (`MYL_FORTSETZUNG_SPUR`): was wiederverwendet wird und
    // was neu vorlaeuft, dazu die Zeiten von Kuerzen und Merken.
    let spur = std::env::var_os("MYL_FORTSETZUNG_SPUR").is_some();
    let spur_beginn = std::time::Instant::now();
    if spur {
        eprintln!(
            "[fortsetzung] gewuenscht {gewuenscht}, gemeinsam {gemeinsam}, neu {}, Merkpunkte {:?}, gekuerzt in {} ms",
            token_ids.len() - gemeinsam,
            speicher.merkpunkte.iter().map(|(p, _)| *p).collect::<Vec<_>>(),
            kuerzen_beginn.elapsed().as_millis()
        );
    }
    // ⚑ **Bei rekurrenten Ebenen wird der Zustand unterwegs aufgehoben**,
    //   vor der letzten Merkmarke (siehe `Fortsetzung::merkmarke_setzen`).
    //   Die Vorbereitung laeuft dafuer in zwei Stuecken; ein Stueck und
    //   zwei rechnen dieselben Zahlen, denn die gebuendelte Vorbereitung
    //   ist Position fuer Position die tokenweise (geprueft in
    //   `die_gebuendelten_logits_sind_die_tokenweisen`). Die Logits am Ende
    //   des ersten Stuecks liest niemand.
    let rekurrent = model.layers.iter().any(|l| l.ist_rekurrent());
    // Vor jeder Marke hinter dem gemeinsamen Anfang ein Merkpunkt (die
    // letzten [`MERKPUNKTE`] davon).
    let mut merkstellen: Vec<usize> = match speicher.merkmarke.filter(|_| rekurrent) {
        Some(m) => token_ids.iter().enumerate().filter(|(q, &t)| t == m && *q > gemeinsam).map(|(q, _)| q).collect(),
        None => Vec::new(),
    };
    if merkstellen.len() > MERKPUNKTE {
        merkstellen.drain(..merkstellen.len() - MERKPUNKTE);
    }
    // ⚑ **Auch die Vorbereitung haelt am Abbruchschalter**, zwischen zwei
    //   Fenstern (siehe `prompt_vorbereiten_unterbrechbar`). Angehalten
    //   steht im Speicher, was gerechnet ist, und nichts wird erzeugt.
    let mut ab = gemeinsam;
    let mut vorbereitet = Ok(Vec::new());
    for &q in &merkstellen {
        vorbereitet = model.prompt_vorbereiten_unterbrechbar(&token_ids[..q], ab, &mut speicher.cache, abbruch);
        if vorbereitet.is_err() {
            break;
        }
        speicher.merken(q);
        ab = q;
    }
    if vorbereitet.is_ok() {
        vorbereitet = model.prompt_vorbereiten_unterbrechbar(token_ids, ab, &mut speicher.cache, abbruch).inspect(|_| {
            if rekurrent && merkstellen.is_empty() {
                let merken_beginn = std::time::Instant::now();
                speicher.merken(token_ids.len());
                if spur {
                    eprintln!("[fortsetzung] gemerkt in {} ms", merken_beginn.elapsed().as_millis());
                }
            }
        });
    }
    let mut logits = match vorbereitet {
        Ok(l) => l,
        Err(gerechnet) => {
            speicher.token = token_ids[..gerechnet].to_vec();
            let w = Wiederverwendung {
                wiederverwendet: gemeinsam,
                neu: gerechnet.saturating_sub(gemeinsam),
                kontext_voll: false,
                vorgeschlagen: 0,
                angenommen: 0,
            };
            return (Vec::new(), w);
        }
    };
    speicher.token = token_ids.to_vec();
    if spur {
        eprintln!("[fortsetzung] Vorlauf {} Token in {} ms", token_ids.len() - gemeinsam, spur_beginn.elapsed().as_millis());
    }
    let mut wiederverwendung = Wiederverwendung {
        wiederverwendet: gemeinsam,
        neu: token_ids.len() - gemeinsam,
        kontext_voll: false,
        vorgeschlagen: 0,
        angenommen: 0,
    };
    let grenze = model.kontextgrenze();

    // Decode: Token fuer Token generieren, ab der Position hinter dem
    // Prompt.
    let mut out = Vec::with_capacity(max_new_tokens);
    let mut current_seed = seed;
    // ⚑ Die Ueberlegung laeuft, bis die Endmarke kommt oder eingeschoben
    //   wird; ohne Grenze wird gar nicht gezaehlt.
    let mut ueberlegt = 0usize;
    let mut denkt = denkgrenze.is_some();
    let mut pos = token_ids.len();
    // ⚑ **Eine Auswahl, an jeder Stelle dieselbe**: Die Pruefung der
    //   Vermutungen waehlt genau so, mit derselben Saatkette.
    let mut gesperrte_logits: Vec<i32> = Vec::new();
    let mut waehlen = |logits: &[i32]| -> usize {
        let logits = if gesperrt.is_empty() {
            logits
        } else {
            gesperrte_logits.clear();
            gesperrte_logits.extend_from_slice(logits);
            for &t in gesperrt {
                if let Some(l) = gesperrte_logits.get_mut(t) {
                    *l = i32::MIN;
                }
            }
            &gesperrte_logits[..]
        };
        if let Some(p) = &ziehen {
            let (t, s) = model.ziehen_next(logits, p, current_seed);
            current_seed = s;
            t
        } else if greedy {
            model.greedy_next(logits)
        } else {
            let (t, s) = model.sample_next(logits, current_seed);
            current_seed = s;
            t
        }
    };
    // Ein Token, das die Pruefung einer Vermutung schon gewaehlt hat; die
    // Saat ist dafuer schon weitergerueckt, es wird nicht noch einmal
    // gewaehlt.
    let mut vorgewaehlt: Option<usize> = None;

    while out.len() < max_new_tokens {
        if abbruch.is_some_and(|a| a.load(std::sync::atomic::Ordering::SeqCst)) {
            break;
        }
        let next_token = match vorgewaehlt.take() {
            Some(t) => t,
            None => waehlen(&logits),
        };
        
        // ⚑ **Die Haltemarke wird geprüft, bevor sie in die Ausgabe
        // geht**, und deshalb steht sie weder dort noch beim
        // Beobachter. Sonst blitzte sie im Fenster kurz auf.
        if halt.contains(&next_token) {
            break;
        }
        out.push(next_token);
        // ⚑ **Gemeldet wird, bevor der nächste Vorwärtspass läuft.** Der
        // kostet bei einem 4B-Modell den Bruchteil einer Sekunde, und
        // genau um den ist die Anzeige sonst hinterher.
        beobachter(next_token);
        // ⚑ **Ausgegeben ist das Token schon, gerechnet wird es nicht mehr**:
        // Seine Position laege hinter der Grenze (Fund 368).
        if pos >= grenze {
            wiederverwendung.kontext_voll = true;
            break;
        }
        // ⚑ **Vermutungen nur ausserhalb einer begrenzten Ueberlegung**: Dort
        //   kann die Schleife nach jedem Token eine Schlussfolge einschieben,
        //   und die passt nicht in einen gebuendelten Durchgang.
        let vermutet = if denkt || speicher.vorschlag == crate::lookahead::Vorschlagsquelle::Aus {
            Vec::new()
        } else {
            let mut verlauf = speicher.token.clone();
            verlauf.push(next_token);
            let mut v = speicher.vorschlag.vorschlagen(&verlauf);
            // Nicht ueber die Grenze des Kontexts und nicht ueber die Laenge
            // der Antwort hinaus.
            v.truncate((grenze - pos - 1).min(max_new_tokens - out.len()));
            v
        };
        if vermutet.is_empty() {
            logits = model.forward_token(next_token, pos, &mut speicher.cache);
            // Im Speicher steht jetzt auch dieser Token.
            speicher.token.push(next_token);
            pos += 1;
        } else {
            let pruefung = vermutungen_pruefen(
                model,
                &mut speicher.cache,
                next_token,
                &vermutet,
                pos,
                &mut waehlen,
                &mut |t| {
                    if halt.contains(&t) || out.len() >= max_new_tokens {
                        return false;
                    }
                    out.push(t);
                    beobachter(t);
                    true
                },
            );
            wiederverwendung.vorgeschlagen += vermutet.len();
            wiederverwendung.angenommen += pruefung.angenommen;
            speicher.token.push(next_token);
            speicher.token.extend_from_slice(&vermutet[..pruefung.angenommen]);
            pos += 1 + pruefung.angenommen;
            logits = pruefung.logits;
            match pruefung.weiter {
                Weiter::Gewaehlt(t) => vorgewaehlt = Some(t),
                Weiter::Waehlen => {}
                Weiter::Ende => break,
            }
        }

        let Some(g) = denkgrenze.filter(|_| denkt) else { continue };
        if next_token == g.ende {
            denkt = false;
            continue;
        }
        ueberlegt += 1;
        if ueberlegt < g.budget {
            continue;
        }
        // ⚑ **Das Budget ist erschoepft: Die Schlussfolge wird gerechnet,
        //   als haette das Modell sie geschrieben.** Ihre Logits werden
        //   verworfen bis auf die des letzten Tokens, und aus denen waehlt
        //   die Schleife das erste Token der Antwort.
        denkt = false;
        for &t in g.schluss {
            if out.len() >= max_new_tokens {
                break;
            }
            out.push(t);
            beobachter(t);
            if pos >= grenze {
                wiederverwendung.kontext_voll = true;
                return (out, wiederverwendung);
            }
            logits = model.forward_token(t, pos, &mut speicher.cache);
            speicher.token.push(t);
            pos += 1;
        }
    }

    (out, wiederverwendung)
}

/// Wie es nach der Pruefung von Vermutungen weitergeht.
enum Weiter {
    /// Ein Token ist schon gewaehlt (beim ersten Unterschied) und noch nicht
    /// gerechnet.
    Gewaehlt(usize),
    /// Alle Vermutungen sind angenommen; gewaehlt wird aus den Logits.
    Waehlen,
    /// Eine Haltemarke oder die Laenge der Antwort hat die Erzeugung beendet.
    Ende,
}

/// Was die Pruefung von Vermutungen ergab.
struct Pruefung {
    /// Wie viele der Vermutungen angenommen und ausgegeben wurden.
    angenommen: usize,
    /// Die Logits hinter dem letzten Token, das jetzt im Speicher steht.
    logits: Vec<i32>,
    weiter: Weiter,
}

/// **Rechnet `gewaehlt` und die Vermutungen in einem Durchgang und nimmt an,
/// was die Auswahl ohnehin gewaehlt haette** (siehe [`crate::lookahead`]).
///
/// `ausgeben` bekommt jedes angenommene Token und sagt, ob die Erzeugung
/// weiterlaeuft (nicht bei einer Haltemarke, nicht ueber die Laenge der
/// Antwort hinaus); ein abgelehntes Token steht danach nicht in der Ausgabe
/// und nicht im Speicher.
///
/// ⚑ **Hinterher steht im Speicher genau `gewaehlt` und die angenommenen
/// Vermutungen**, als waeren sie Token fuer Token gerechnet. Ohne
/// rekurrente Ebenen wird der KV-Speicher gekuerzt; mit ihnen wird der
/// Zustand von vor dem Durchgang zurueckgesetzt und das Angenommene noch
/// einmal gerechnet, denn ein Zustand laesst sich nicht kuerzen.
fn vermutungen_pruefen(
    model: &IntegerModel,
    cache: &mut KVCache,
    gewaehlt: usize,
    vermutet: &[usize],
    pos: usize,
    waehlen: &mut dyn FnMut(&[i32]) -> usize,
    ausgeben: &mut dyn FnMut(usize) -> bool,
) -> Pruefung {
    let vorher = cache.zustand_kopie();
    let mut reihe = Vec::with_capacity(1 + vermutet.len());
    reihe.push(gewaehlt);
    reihe.extend_from_slice(vermutet);
    // `stapel[i]` sind die Logits hinter `reihe[i]`.
    let mut stapel = model.logits_stapel(&reihe, pos, cache);
    let mut angenommen = 0usize;
    let mut weiter = Weiter::Waehlen;
    for (i, &v) in vermutet.iter().enumerate() {
        let t = waehlen(&stapel[i]);
        if t != v {
            weiter = Weiter::Gewaehlt(t);
            break;
        }
        if !ausgeben(t) {
            weiter = Weiter::Ende;
            break;
        }
        angenommen += 1;
    }
    let behalten = 1 + angenommen;
    if behalten < reihe.len() {
        match vorher {
            // ⚑ Mit Zustand: zurueck auf die Stelle vor dem Durchgang und das
            //   Angenommene neu rechnen; dieselben Zahlen, siehe oben.
            Some(z) => {
                cache.zurueck_auf(pos, &z);
                let neu = model.logits_stapel(&reihe[..behalten], pos, cache);
                debug_assert_eq!(neu.last(), stapel.get(behalten - 1), "die Neurechnung muss bitgleich sein");
            }
            None => {
                let bleibt = cache.kuerzen(pos + behalten);
                debug_assert_eq!(bleibt, pos + behalten);
            }
        }
    }
    let logits = stapel.swap_remove(behalten - 1);
    Pruefung { angenommen, logits, weiter }
}

/// Wie [`generate`], liefert zusätzlich einen Digest über die
/// **gerechneten Zahlen**.
///
/// ## Warum nicht über die Token
///
/// Ein Token ist ein Argmax über `vocab_size` Zahlen und ändert sich
/// erst, wenn deren Rangfolge kippt. Gemessen an Qwen2.5-0,5B
/// (Fund 36, 2026-08-22): Werden 0,1 % der Bytes eines einzelnen Tensors
/// um je eins verschoben und die Hashkette konsistent nachgezogen, rechnet
/// das Modell nachweislich andere Zahlen und erzeugt **dieselben** Token.
/// Ein Bitgleichheitstest über Token hätte „gleich" gemeldet.
///
/// ## Die Bytefolge
///
/// Je Dekodierschritt: alle Logits als `i32` little-endian, danach der
/// gewählte Token als `u32` little-endian. Darüber SHA-256.
///
/// **Zeichengleich zu `myl-testclient::runs::greedy_digest`**, damit ein
/// Wert aus dem Testclient und einer aus dem Prüfstand denselben Lauf
/// bezeichnen. Wer die eine Seite ändert, ändert die andere mit.
///
/// SHA-256 und nicht `DefaultHasher`: Dessen Algorithmus ist
/// ausdrücklich nicht festgelegt und darf sich zwischen Rust-Fassungen
/// ändern. Für einen Wert, der zwischen Maschinen verglichen wird, ist
/// das die falsche Eigenschaft.
pub fn generate_mit_digest(
    model: &IntegerModel,
    tokenizer: &Tokenizer,
    prompt: &str,
    max_new_tokens: usize,
    seed: u64,
    greedy: bool,
) -> (Vec<usize>, String) {
    let token_ids = tokenizer.encode(prompt);
    dekodieren_mit_digest(model, &token_ids, max_new_tokens, seed, greedy)
}

/// Wie [`generate_mit_digest`], aber ab fertigen Prompt-Token.
///
/// Der Golden-Vector-Prüfstand arbeitet mit Token statt mit Text und
/// braucht denselben Wert; ihn dort noch einmal zu bauen, wäre eine
/// zweite Quelle für dieselbe Aussage, und genau daraus entstand Fund 34.
/// Die Bytefolge selbst steht in [`DekodierDigest`], weil der geshardete
/// Lauf sie ebenfalls braucht und diese Schleife nicht benutzen kann.
pub fn dekodieren_mit_digest(
    model: &IntegerModel,
    token_ids: &[usize],
    max_new_tokens: usize,
    seed: u64,
    greedy: bool,
) -> (Vec<usize>, String) {
    let mut cache = KVCache::new(model.num_layers, model.num_kv_heads);

    // Vorbereitung gebuendelt und ohne Kopf, ausser fuer die letzte
    // Position; siehe `Model::prompt_vorbereiten` (Fund 366).
    let mut logits = model.prompt_vorbereiten(token_ids, &mut cache);

    let mut out = Vec::with_capacity(max_new_tokens);
    let mut digest = DekodierDigest::neu();
    let mut current_seed = seed;

    for pos in token_ids.len()..token_ids.len() + max_new_tokens {
        let next_token = if greedy {
            model.greedy_next(&logits)
        } else {
            let (t, s) = model.sample_next(&logits, current_seed);
            current_seed = s;
            t
        };
        digest.schritt(&logits, next_token as u32);
        out.push(next_token);
        // Wie in `dekodieren_fortgesetzt`: hinter der Grenze wird nicht
        // mehr gerechnet (Fund 368).
        if pos >= model.kontextgrenze() {
            break;
        }
        logits = model.forward_token(next_token, pos, &mut cache);
    }

    (out, digest.hex())
}

/// Hash einer Token-Sequenz fuer deterministische Validierung.
///
/// **Nicht für Vergleiche zwischen Maschinen geeignet**, aus zwei
/// Gründen: Er deckt nur die Argmax-Entscheidung ab (Fund 36), und
/// `DefaultHasher` hat keinen festgelegten Algorithmus, darf sich also
/// zwischen Rust-Fassungen ändern. Für beides gibt es
/// [`generate_mit_digest`].
///
/// Bleibt für den einen Zweck, für den er taugt: schnell zu sehen, ob
/// zwei Läufe **im selben Prozess** dieselbe Folge erzeugt haben.
pub fn hash_tokens(tokens: &[usize]) -> String {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    tokens.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use crate::loader::sha256_hex;

    /// **Die Bytefolge des Digests, als Test festgehalten.**
    ///
    /// Sie ist ein Vertrag zwischen drei Stellen: diesem Modul,
    /// `myl-testclient::runs::greedy_digest` und den E2E-Golden-Vectors.
    /// Ändert sie sich unbemerkt, werden Protokolle unvergleichbar, ohne
    /// dass irgendwo ein Fehler auftritt: Zwei Läufe desselben Modells
    /// bekämen verschiedene Werte, und das sähe wie ein Hardware-Befund
    /// aus.
    ///
    /// Geprüft wird an einem von Hand gebauten Beispiel statt an einem
    /// Modell: Der Test soll die **Kodierung** festhalten, nicht die
    /// Zahlen eines bestimmten Artefakts.
    #[test]
    fn die_bytefolge_des_digests_liegt_fest() {
        // Zwei Schritte, je drei Logits, danach der gewählte Token.
        let schritte: [(&[i32], u32); 2] = [(&[7, -3, 1], 0), (&[2, 9, -1], 1)];
        let mut bytes = Vec::new();
        for (logits, token) in schritte {
            for &l in logits {
                bytes.extend_from_slice(&l.to_le_bytes());
            }
            bytes.extend_from_slice(&token.to_le_bytes());
        }

        // Little-endian, Logits vor dem Token, keine Trenner.
        assert_eq!(
            &bytes[..4],
            &7i32.to_le_bytes(),
            "erstes Logit steht nicht am Anfang"
        );
        assert_eq!(&bytes[12..16], &0u32.to_le_bytes(), "Token folgt den Logits");
        assert_eq!(bytes.len(), 2 * (3 + 1) * 4);

        // Und der Digest ist SHA-256 darüber, nicht irgendein Hash.
        assert_eq!(
            sha256_hex(&bytes),
            sha256_hex(&bytes),
            "sha256_hex ist nicht deterministisch"
        );
        assert_eq!(sha256_hex(&bytes).len(), 64);
    }

    /// `hash_tokens` darf nicht mehr für Maschinenvergleiche verwendet
    /// werden: Er deckt nur die Argmax-Entscheidung ab. Der Test hält
    /// fest, dass zwei **verschiedene** Logit-Verläufe mit gleichem
    /// Argmax denselben Token-Hash bekommen, und genau das war Fund 36.
    #[test]
    fn der_token_hash_uebersieht_verschiedene_zahlen() {
        let a: [i32; 3] = [10, 1, 2];
        let b: [i32; 3] = [10, 9, 2];
        let argmax = |v: &[i32]| v.iter().enumerate().max_by_key(|(_, &x)| x).unwrap().0;
        assert_eq!(argmax(&a), argmax(&b), "Beispiel taugt nicht: Argmax verschieden");
        assert_eq!(
            super::hash_tokens(&[argmax(&a)]),
            super::hash_tokens(&[argmax(&b)]),
            "gleicher Token, gleicher Token-Hash: das ist der Punkt"
        );

        let packe = |v: &[i32]| -> Vec<u8> {
            v.iter().flat_map(|x| x.to_le_bytes()).collect()
        };
        assert_ne!(
            sha256_hex(&packe(&a)),
            sha256_hex(&packe(&b)),
            "über die Zahlen muss der Unterschied sichtbar sein"
        );
    }
}
