# Karten: cuda, 2026-12-13, 2 x NVIDIA GeForce RTX 3090 Ti

Erzeugt von SYSTEM/install/karten-pruefen.sh.

```
Linux 6.18.67 x86_64
index, name, driver_version, memory.total [MiB]
0, NVIDIA GeForce RTX 3090 Ti, 620.73.04, 23028 MiB
1, NVIDIA GeForce RTX 3090 Ti, 620.73.04, 23028 MiB
```

## Maschine und Plan

```
Kerne            32
Arbeitsspeicher  125,7 GiB (frei 120,7 GiB)
Platte           670,0 GiB frei von 906,2 GiB unter /home/entity/Myelith/Repository
Rechenwerk       NVIDIA GeForce RTX 3090 Ti (CUDA) [pci-0000-0c-00-0]: nicht erkannt, frei 22,1 GiB, PCI 0000:0c:00.0
Rechenwerk       NVIDIA GeForce RTX 3090 Ti (CUDA) [pci-0000-0b-00-0]: nicht erkannt, frei 21,7 GiB, PCI 0000:0b:00.0
```

### Plan fuer pigeon-4b-int8

```
Angebot: 120,7 GiB Arbeitsspeicher, 32 Kerne, 2 Rechenwerke; Rücklage 1,0 GiB, zu verteilen 119,7 GiB
Agent    pigeon-4b-int8: 10,8 GiB im Speicher (Gewichte 4,1 GiB, von der Platte 0,4 GiB), Kontext 40960, 32 Kerne, Rechenwerke pci-0000-0c-00-0 pci-0000-0b-00-0
         Die Steckkarten rechnen die gebündelten Matrizen; die Gewichte gehen je Aufruf hinauf, ihr Speicher ist Puffer und keine Ablage.
Karte    pci-0000-0c-00-0: 22,1 GiB frei; dauerhaft passten 36 von 36 Ebenen von pigeon-4b-int8 (dicht und alle Experten, Kontext 40960)
Karte    pci-0000-0b-00-0: 21,7 GiB frei; dauerhaft passten 36 von 36 Ebenen von pigeon-4b-int8 (dicht und alle Experten, Kontext 40960)
Frei danach: 108,9 GiB
```

### Plan fuer magpie-30b-a3b-int8

```
Angebot: 120,7 GiB Arbeitsspeicher, 32 Kerne, 2 Rechenwerke; Rücklage 1,0 GiB, zu verteilen 119,7 GiB
Agent    magpie-30b-a3b-int8: 33,2 GiB im Speicher (Gewichte 28,5 GiB, von der Platte 0,6 GiB), Kontext 40960, 32 Kerne, Rechenwerke pci-0000-0c-00-0 pci-0000-0b-00-0
         Die Steckkarten rechnen die gebündelten Matrizen; die Gewichte gehen je Aufruf hinauf, ihr Speicher ist Puffer und keine Ablage.
Karte    pci-0000-0c-00-0: 22,1 GiB frei; dauerhaft passten 31 von 48 Ebenen von magpie-30b-a3b-int8 (dicht und alle Experten, Kontext 40960)
Karte    pci-0000-0b-00-0: 21,7 GiB frei; dauerhaft passten 31 von 48 Ebenen von magpie-30b-a3b-int8 (dicht und alle Experten, Kontext 40960)
Frei danach: 86,5 GiB
```

### Plan fuer raven-35b-a3b-int4

```
Angebot: 120,7 GiB Arbeitsspeicher, 32 Kerne, 2 Rechenwerke; Rücklage 1,0 GiB, zu verteilen 119,7 GiB
Agent    raven-35b-a3b-int4: 20,2 GiB im Speicher (Gewichte 17,8 GiB, von der Platte 0,9 GiB), Kontext 65536, 32 Kerne, Rechenwerke pci-0000-0c-00-0 pci-0000-0b-00-0
         Die Steckkarten rechnen die gebündelten Matrizen; die Gewichte gehen je Aufruf hinauf, ihr Speicher ist Puffer und keine Ablage.
Karte    pci-0000-0c-00-0: 22,1 GiB frei; dauerhaft passten 40 von 40 Ebenen von raven-35b-a3b-int4 (dicht und alle Experten, Kontext 65536)
Karte    pci-0000-0b-00-0: 21,7 GiB frei; dauerhaft passten 40 von 40 Ebenen von raven-35b-a3b-int4 (dicht und alle Experten, Kontext 65536)
Frei danach: 99,5 GiB
```

## Pruefung (Nachbau, Selbstpruefung je Karte): bestanden

```
bestanden: cuda Karte 0 (NVIDIA GeForce RTX 3090 Ti, sm_86)
bestanden: cuda Karte 1 (NVIDIA GeForce RTX 3090 Ti, sm_86)
test result: ok. 24 passed; 0 failed; 0 ignored; 0 measured; 393 filtered out; finished in 1.92s
```

## Messung

# Karten

| Rechenweg | Nummer | Name | Architektur | Gewicht | Speicher frei/ganz (MiB) |
|---|---|---|---|---|---|
| cuda | 0 | NVIDIA GeForce RTX 3090 Ti | sm_86 | 84 | 21962/22603 |
| cuda | 1 | NVIDIA GeForce RTX 3090 Ti | sm_86 | 84 | 22327/22606 |

Kerne der CPU: 32

# int8, eine Matrix

| Form | Stapel | CPU us | Karten us | CPU/Karten x100 | gleich |
|---|---|---|---|---|---|
| 4B down_proj | 1 | 351 | 2270 | 15 | ja |
| 4B down_proj | 4 | 370 | 2332 | 15 | ja |
| 4B down_proj | 16 | 1487 | 2403 | 61 | ja |
| 4B down_proj | 64 | 4691 | 3067 | 152 | ja |
| 4B down_proj | 256 | 20946 | 7524 | 278 | ja |
| 4B down_proj | 512 | 42394 | 12599 | 336 | ja |
| 4B up_proj | 1 | 252 | 1749 | 14 | ja |
| 4B up_proj | 4 | 408 | 1785 | 22 | ja |
| 4B up_proj | 16 | 1545 | 1903 | 81 | ja |
| 4B up_proj | 64 | 5263 | 2622 | 200 | ja |
| 4B up_proj | 256 | 22174 | 4964 | 446 | ja |
| 4B up_proj | 512 | 43856 | 9766 | 449 | ja |
| 30B q_proj | 1 | 139 | 785 | 17 | ja |
| 30B q_proj | 4 | 184 | 808 | 22 | ja |
| 30B q_proj | 16 | 546 | 799 | 68 | ja |
| 30B q_proj | 64 | 2207 | 986 | 223 | ja |
| 30B q_proj | 256 | 8521 | 1903 | 447 | ja |
| 30B q_proj | 512 | 16229 | 3149 | 515 | ja |
| Experte | 1 | 75 | 346 | 21 | ja |
| Experte | 4 | 74 | 328 | 22 | ja |
| Experte | 16 | 172 | 353 | 48 | ja |
| Experte | 64 | 679 | 403 | 168 | ja |
| Experte | 256 | 2751 | 761 | 361 | ja |
| Experte | 512 | 5215 | 1286 | 405 | ja |

Hochladen und eine Eingabe, 23 MiB Gewichte: 2399 us, also hoechstens 9899 MiB/s

# 128 Experten, je 8 Eingaben, ein Buendel

CPU 13062 us, Karten 25101 us, gleich: ja

# Skalierung ueber die Karten

Buendel: 2560 x 9728 mit 256 Eingaben, dazu die 128 Experten von oben.

| Karten | Matrix us | Experten us | gleich |
|---|---|---|---|
| 1 | 7413 (100 x100) | 46572 (100 x100) | ja |
| 2 | 5651 (131 x100) | 24635 (189 x100) | ja |

In Klammern: schneller als mit einer Karte, mal hundert.

# Je Karte gerechnet

| Karte | PCI | Teile | Zeilen | ausgefallen |
|---|---|---|---|---|
| cuda:0 | 0000:0b:00.0 | 849 | 759552 | false |
| cuda:1 | 0000:0c:00.0 | 462 | 456960 | false |

# Vorschlag

- 4B down_proj: Karten schneller ab 64 Eingaben
- 4B up_proj: Karten schneller ab 64 Eingaben
- 30B q_proj: Karten schneller ab 64 Eingaben
- Experte: Karten schneller ab 64 Eingaben

MYL_GPU_AB=64 waere fuer alle Formen nirgends langsamer als die CPU.

## Konformitaet

```
  cuda: 280 Buendelungen auf den Karten
=== Ergebnis: 55/55 bestanden, 0 fehlgeschlagen ===
```

## Modell ueber alle Karten

Vorbereitung: 400 Woerter; je Lauf derselbe Abdruck ueber alle Logits verlangt, und jede Karte muss gerechnet haben.

### pigeon-4b-int8

| Lauf | Karten mit Arbeit | Buendel | Abdruck | gleich | Vorbereitung ms |
|---|---|---|---|---|---|
| nur CPU | 0 | 0 | eb42a57184d1ce10 | Massstab | 13195.971 |
| alle  | 2 von 2 | 756 | eb42a57184d1ce10 | ja | 5840.814 |
| haelfte MYL_GPU_GERAETE=0 | 1 von 1 | 756 | eb42a57184d1ce10 | ja | 6599.020 |
| gewichte MYL_GPU_GEWICHTE=1,3 | 2 von 2 | 756 | eb42a57184d1ce10 | ja | 6247.199 |

<details><summary>alle: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 756 zeilen 1658880 ausgefallen false
karte cuda:1 0000:0c:00.0 teile 756 zeilen 1658880 ausgefallen false
```
</details>


<details><summary>haelfte: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 756 zeilen 3317760 ausgefallen false
```
</details>


<details><summary>gewichte: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 756 zeilen 829440 ausgefallen false
karte cuda:1 0000:0c:00.0 teile 756 zeilen 2488320 ausgefallen false
```
</details>


### magpie-30b-a3b-int8

| Lauf | Karten mit Arbeit | Buendel | Abdruck | gleich | Vorbereitung ms |
|---|---|---|---|---|---|
| nur CPU | 0 | 0 | cb5e5b8eb7f815dc | Massstab | 14696.227 |
| alle  | 2 von 2 | 37059 | cb5e5b8eb7f815dc | ja | 9332.297 |
| haelfte MYL_GPU_GERAETE=0 | 1 von 1 | 37059 | cb5e5b8eb7f815dc | ja | 12320.931 |
| gewichte MYL_GPU_GEWICHTE=1,3 | 2 von 2 | 37059 | cb5e5b8eb7f815dc | ja | 11016.623 |

<details><summary>alle: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 18844 zeilen 22138624 ausgefallen false
karte cuda:1 0000:0c:00.0 teile 18935 zeilen 22324992 ausgefallen false
```
</details>


<details><summary>haelfte: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 37059 zeilen 44463616 ausgefallen false
```
</details>


<details><summary>gewichte: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 10093 zeilen 11734784 ausgefallen false
karte cuda:1 0000:0c:00.0 teile 27542 zeilen 32728832 ausgefallen false
```
</details>


### raven-35b-a3b-int4

| Lauf | Karten mit Arbeit | Buendel | Abdruck | gleich | Vorbereitung ms |
|---|---|---|---|---|---|
| nur CPU | 0 | 0 | ea1b5b6141f27414 | Massstab | 14704.223 |
| alle  | 2 von 2 | 62148 | ea1b5b6141f27414 | ja | 10738.930 |
| haelfte MYL_GPU_GERAETE=0 | 1 von 1 | 62148 | ea1b5b6141f27414 | ja | 13561.429 |
| gewichte MYL_GPU_GEWICHTE=1,3 | 2 von 2 | 62148 | ea1b5b6141f27414 | ja | 12272.014 |

<details><summary>alle: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 31321 zeilen 32156672 ausgefallen false
karte cuda:1 0000:0c:00.0 teile 31697 zeilen 32318200 ausgefallen false
```
</details>


<details><summary>haelfte: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 62148 zeilen 64474872 ausgefallen false
```
</details>


<details><summary>gewichte: je Karte</summary>

```
karte cuda:0 0000:0b:00.0 teile 16426 zeilen 16530944 ausgefallen false
karte cuda:1 0000:0c:00.0 teile 46592 zeilen 47943928 ausgefallen false
```
</details>

