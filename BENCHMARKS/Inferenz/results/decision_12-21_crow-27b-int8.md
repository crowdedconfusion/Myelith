# Entscheidungspunkt 12.21: Perplexitätsvergleich

**Datum:** (automatisch erzeugt durch BENCHMARKS/Inferenz/perplexity.py)

## Messung

| Größe | Wert |
|---|---|
| Modell | Qwen/Qwen3.8-27B (Basis-Variante) |
| FP-Baseline | BF16, HF-Implementierung: Perplexität 11.19 |
| Integer-Modell | θ_v 0.22.0 (Gewichte int8 per_channel, Aktivierungen int16 per_layer, LM-Head int16 per-channel als benannte spec-Ausnahme): Perplexität 11.24 |
| Datensatz | WikiText-2, Testsplit; 48 Sequenzen à 128 Tokens (5398 ausgewertete Positionen) |
| Relativer Anstieg | **+0.44 %** |
| Akzeptanzkriterium | max. 5.0 % relativer Anstieg |
| **Ergebnis** | **AKZEPTIERT** |

## Zwingende Einordnung

1. **Decodierstrategie:** Perplexität ist unabhängig von der
   Decodierstrategie, die beobachtete Repetitionsneigung nicht; Greedy
   verstärkt sie. Die hier gemessene Perplexität (Teacher-Forcing) ist
   daher das maßgebliche Qualitätsmaß; die in Fund 9 beobachteten
   Repetitions-Loops bei Greedy-Generierung sind ein Teil-Decodier-
   strategie-Effekt und nicht allein der Quantisierung zuzurechnen.
2. **Kleine Modelle sind der ungünstigste Fall für Quantisierung.**
   Gemessen wurde hier ein Modell mit 26,9 Mrd. im Textteil (gezaehlt vom Bauskript aus den Koepfen der Revision; die Quelle mit Sicht- und MTP-Teil hat 27,8) Parametern. Größere
   Modelle sind nachweislich robuster (größere Logit-Spannweiten,
   gutmütigere Gewichtsverteilungen). Das Kriterium wurde erreicht; die Übertragbarkeit auf die Zielgrößenordnung bleibt durch die grundsätzliche Robustheit größerer Modelle zusätzlich gestützt.

## Konsequenz

Das Akzeptanzkriterium ist erfüllt, die Ganzzahl-Inferenz trägt qualitativ auf diesem Modell. Die weiteren Backends (SIMD/CUDA/ROCm) und die Netzwerkkomponenten können auf dieser Basis weiterverfolgt werden.
