//! `myl-types` — protokollweite Kern-Datentypen und Primitiven für Myelith.
//!
//! Referenzimplementierung von Whitepaper Anhang A.1. Jede andere
//! Myelith-Komponente importiert diese Typen, statt sie neu zu
//! definieren.
//!
//! Festgelegte Protokoll-Parameter (Design-Entscheidungen vom 2026-08-12):
//!
//! - **Hash:** SHA-256 — ein Hash für das gesamte Protokoll
//!   (konsistent mit den θ_v-/Artefakt-Hashes in INTEGER_LLM).
//!   Quanten-Einordnung: Grover-resistent (~128 bit), unkritisch.
//! - **VRF:** ECVRF (RFC 9381) über curve25519, mit dokumentiertem
//!   Post-Quantum-Migrationspfad (Algorithms-Versionsfeld in `VrfOutput`).
//!   Quanten-Einordnung: Shor-anfällig, Migrationspunkt.
//! - **Signaturen:** BLS12-381 (Anhang A.1). Quanten-Einordnung:
//!   Shor-anfällig, Migrationspunkt.
//! - **Serialisierung:** Borsh — deterministisch und kanonisch, weil
//!   Hashes über serialisierte Strukturen gebildet werden.
//!
//! Dieses Crate darf kein `unsafe` enthalten und keine Gleitkomma-Arithmetik:
//! Konsens-Determinismus ist Verfassungsrang (Whitepaper Kap. 10.3).

#![deny(unsafe_code)]

pub mod zustandsbaum;
pub mod adresstext;
pub mod auslastung;
pub mod korpusanker;
pub mod lernrate;
pub mod schuldbeleg;
pub mod modellversion;
pub mod arbeitsverteilung;
pub mod bls;
pub mod challenge;
pub mod core_types;
pub mod gegenstand;
pub mod geheimdatei;
pub mod hash;
pub mod hashkette;
pub mod kanal;
pub mod ids;
pub mod inferenzauftrag;
pub mod latency_attest;
pub mod merkle;
pub mod pq;
pub mod miner;
pub mod node_metadata;
pub mod ortsleitung;
pub mod poi_botschaft;
pub mod protocol;
/// Die Relaisleitung zwischen Knoten und Koordinator.
pub mod relais;
pub mod seed_rng;
pub mod sitzung;
pub mod trainingssegment;
pub mod treasury;
pub mod uebergang;
pub mod vollmacht;
pub mod vrf;
pub mod quittung;
pub mod zusage;
pub mod podmodell;
pub mod fristmeldung;
pub mod freigabe;
pub mod gegenzeichnung;
pub mod zeitprobe;
pub mod zuteilung;
pub mod erasure;
pub mod historie;
pub mod archivwahl;
pub mod archivteile;
pub mod skalar;
pub mod sitze;
pub mod schwelle;
pub mod anteilchiffre;
pub mod vorlage;

pub use erasure::{
    ErasureCoder, ErasureError, Fragment, DEFAULT_K, DEFAULT_M, GF_POLY,
};
pub use bls::{
    aggregate_signatures, aggregate_verify, fast_aggregate_verify, BlsAggregateSignature,
    BlsError, BlsProofOfPossession, BlsPublicKey, BlsSecretKey, BlsSignature, BLS_DST,
    BLS_POP_DST,
};
pub use challenge::{Challenge, ChallengeStructureError, DST_CHALLENGE};
pub use core_types::{
    ausgabenwurzel, differenz_pruefen, differenzseite, segments_root, Differenzbeweis, Differenzfehler, Differenzseite, spurwurzel, Ausgabenzeugnis, InferenceCredit, PoIBundle, Segment, Segmentzeugnis,
    Spuranfrage, Spurantwort, lieferung_pruefen, Lieferfehler, prompt_laenge, Spurablage, sitzung_und_position, token_aus_eingabe,
    eingabe_aus_bytes, verlauf_pruefen, Verlauffehler,
    sitzungen_abgleichen, sitzungsliste_pruefen, sitzungszeugnisse, FehlendeSitzung, Sitzungsabgleich, Sitzungslistenfehler,
    Sitzungszeugnis, SITZUNGEN_JE_BUENDEL_HOECHSTENS, MAX_SEGMENTE_JE_BUENDEL, spurablage_hoechstens_bytes,
};
pub use hash::Hash;
pub use ids::{
    ActivationHash, Address, EpochId, IdParseError, MerkleRoot, MinerId, PodId, SegmentId,
    SitzungId, ID_LEN,
};
pub use latency_attest::{
    BlsSignatureBytes, LatencyAttest, LatencyAttestError, PeerIdBytes,
};
pub use merkle::{leaf_hash, node_hash, MerkleError, MerkleProof, MerkleTree};
pub use arbeitsverteilung::{Arbeitsverteilung, Verteilungsfehler};
pub use miner::{pod_kennung, HardwareClass, MinerRegistration, DST_PODKENNUNG};
pub use node_metadata::{Asn, DiversityChecker, GeoRegion, NodeMetadata, NodeMetadataError};
pub use seed_rng::{deterministic_shuffle, weighted_sample_without_replacement, SeedRng};
pub use sitzung::{
    pruefe, Agentenbefund, Befund, Grenzen, KontraktFehler, Sitzungskontrakt, Sitzungszustand,
    Vorhaben, Waehrung, Zeugenstufe, DST_SITZUNGSKONTRAKT, MAX_EMPFAENGER, MAX_ZEUGENSTUFEN, Anfragebindung, DST_ANFRAGE,};
pub use uebergang::{Rolle, TransitionSig, DST_SHARD_TRANSITION};
pub use vrf::{VrfError, VrfOutput, VrfProof, VrfPublicKey, VrfSecretKey};
