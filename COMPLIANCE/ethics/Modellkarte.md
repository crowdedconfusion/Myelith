# Modellkarte (erzeugt)

> ⚑ **Diese Datei wird erzeugt, nicht geschrieben.**
> Quelle: `INTEGER_LLM/theta_v/spec.json`,
> `BENCHMARKS/Inferenz/results/` und `MODELS/llm/KATALOG.json`. Wer sie von Hand ändert, verliert
> die Änderung beim nächsten Lauf von
> `COMPLIANCE/ethics/werkzeuge/modellkarte.py`.

**θ_v-Fassung:** `0.22.0`

## Ausführungsspezifikation

| Feld | Wert |
|---|---|
| Zahlenformat der Gewichte | `int8` |
| Zahlenformat der Aktivierungen | `int16` |
| Akkumulator | `int64` |
| Nichtlinearitäten | rsqrt: `lut`, silu: `lut`, softmax: `lut_exp`, rope: `lut_sin_cos`, sigmoid: `lut`, softplus_rest: `lut_plus_linear`, zerfall_exp: `lut_plus_reihe`, silu_zerlegt: `decomposition` |
| Abtastung | `integer_cdf` |

## Gemessene Qualität gegen die Gleitkomma-Referenz

| Modell | Datensatz | Positionen | ganzzahlig | Gleitkomma | Abstand | Quelle |
|---|---|---|---|---|---|---|
| crow-27b-int8 | wikitext-2-raw-v1 (Testsplit) | 5398 | 11,24 | 11,19 | 0,44 % | `perplexity_comparison_crow-27b-int8.json` |
| jay-8b-int8 | wikitext-2-raw-v1 (Testsplit) | 435 | 13,27 | 12,79 | 3,75 % | `perplexity_comparison_myelith-8b.json` |
| magpie-30b-a3b-int8 | wikitext-2-raw-v1 (Testsplit) | 435 | 10,42 | 10,48 | -0,59 % | `perplexity_comparison_myelith-30b-a3b.json` |
| pigeon-4b-int8 | wikitext-2-raw-v1 (Testsplit) | 435 | 19,95 | 19,63 | 1,65 % | `perplexity_comparison_myelith-4b.json` |
| sparrow-0.6b-int8 | wikitext-2-raw-v1 (Testsplit) | 3558 | 43,49 | 42,26 | 2,92 % | `perplexity_comparison_myelith-06b.json` |

## Private lokale Modelle (nicht für den Netzbetrieb zugelassen)

⛔️ **Diese Modelle rechnen nur auf der Maschine, die sie gebaut hat.**
Die Lizenz ihrer Gewichte erlaubt keinen Dienst für Dritte, also keinen
Netzbetrieb. Ihr Artefakt trägt `betrieb: lokal` in `model_config.json`;
ein Knoten lädt es nicht, und der Klient zeigt es mit dem Zusatz
„(privat)“ und ohne Netzeintrag. Was ein Nutzer selbst baut
(`INTEGER_LLM/scripts/modell_bauen.sh`), steht im lokalen Katalog
`MODELS/llm/KATALOG.lokal.json`, den Git nicht kennt, und ist immer privat.

| Modell | Grundgewichte | Lizenz der Gewichte | Parameter | Status |
|---|---|---|---|---|
| vulture-126b-a7b-int8 | Qwen/Qwen3.8-Flash-Next | qwen-community-1.0 | rund 126 Mrd. gesamt, rund 7 Mrd. aktiv je Token (mit Einbettung und Kopf; ohne die N-Gramm-Tabelle von 51 Mrd. und den MTP-Kopf) | vorgemerkt |

## Was diese Karte nicht sagt

⚑ **Sie sagt nichts über Eignung.** Wofür das Netz geeignet ist
und wofür nicht, steht in `COMPLIANCE/ethics/Risikoklassen.toml`; das ist eine
Aussage über Vertraulichkeit und keine über Qualität.

⚑ **Und sie bewertet den Inhalt der Trainingsdaten nicht.**
Grundsatz G1 verbietet das ausdrücklich: Geprüft wird die Herkunft
eines Korpus, nicht seine Meinung. Die Herkunft steht im
Aufnahmeantrag, nicht hier.
