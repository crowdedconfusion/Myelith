// W8A16 im Buendel auf einer Grafikkarte von NVIDIA oder AMD.
//
// Ein Dialekt fuer zwei Uebersetzer, beide zur Laufzeit: NVRTC (CUDA) und
// hiprtc (ROCm). Gemeinsam ist ihnen alles, was hier steht: `__global__`,
// `__shared__`, `__syncthreads`, `threadIdx`, `blockIdx`. Keine Kopfdatei,
// denn NVRTC bringt keine Standardbibliothek mit; die Typen sind eigene
// Namen. Dieselbe Quelle laeuft im Nachbau auf der CPU (`nachbau.rs`), dort
// mit einer Huelle fuer genau diese Woerter.
//
// Was hier gilt, steht im Determinismus-Vertrag (`backends/cuda.rs`):
//
// 1. Nur Ganzzahlen. Kein Gleitkommatyp, kein Gleitkommaliteral.
// 2. Keine Tensor Cores, kein Warp-Shuffle, keine Annahme ueber die
//    Warp-Breite (NVIDIA 32, AMD 64): Die Kachel teilt sich ueber den
//    gemeinsamen Speicher und `__syncthreads`, sonst nichts.
// 3. Saettigung genau einmal, ganz am Ende.
//
// Die Summen sind exakt: je Stueck in int32, dann in int64. Ein Stueck von
// 64 Spalten erreicht hoechstens 64 * 128 * 32 768 = 2^28, eine Gruppe von
// 128 ternaeren Gewichten 128 * 2 * 32 768 = 2^23. Damit ist jede
// Reihenfolge erlaubt, und die Kachelung aendert keine Zahl.

typedef signed char myl_i8;
typedef unsigned char myl_u8;
typedef short myl_i16;
typedef int myl_i32;
typedef long long myl_i64;
typedef unsigned long long myl_u64;

#ifndef MYL_KERN
#define MYL_KERN extern "C" __global__
#endif
#ifndef MYL_GERAET
#define MYL_GERAET __device__ static inline
#endif
// Hoechstens `f` Faeden je Gruppe und mindestens `g` Gruppen je
// Multiprozessor (auf der CPU ohne Bedeutung).
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
#define MYL_GRENZEN(f, g) __launch_bounds__(f, g)
#else
#define MYL_GRENZEN(f, g)
#endif

// Kachelmass. Die Rust-Seite startet dieselben Masse (`treiber.rs`,
// `KACHEL_ZEILEN`, `KACHEL_EINGABEN`, `FAEDEN_X`, `FAEDEN_Y`).
#define KACHEL_ZEILEN 64
#define KACHEL_EINGABEN 16
#define FAEDEN_X 16
#define FAEDEN_Y 16
#define FAEDEN (FAEDEN_X * FAEDEN_Y)
#define ZEILEN_JE_FADEN (KACHEL_ZEILEN / FAEDEN_Y)
#define STUECK 64
#define GRUPPE 128

// Rechtsshift mit Runden zur naechsten geraden Zahl wie `rshift_round_i64`;
// ein negativer Abstand schiebt nach links wie `rescale_i64`, und zwar mit
// Umlauf der Bits wie der Linksshift in Rust (ueber `unsigned`, denn ein
// Linksshift einer negativen Zahl mit Vorzeichen ist in C++ vor 20 nicht
// festgelegt).
MYL_GERAET myl_i64 umskalieren(myl_i64 wert, int abstand) {
    if (abstand < 0) {
        return (myl_i64)((myl_u64)wert << (-abstand));
    }
    if (abstand == 0) {
        return wert;
    }
    myl_i64 maske = ((myl_i64)1 << abstand) - 1;
    myl_i64 halb = (myl_i64)1 << (abstand - 1);
    myl_i64 quotient = wert >> abstand;
    myl_i64 rest = wert & maske;
    if (rest > halb || (rest == halb && (quotient & 1) != 0)) {
        quotient += 1;
    }
    return quotient;
}

MYL_GERAET myl_i16 klemmen(myl_i64 y) {
    if (y < -32768) {
        return (myl_i16)(-32768);
    }
    if (y > 32767) {
        return (myl_i16)32767;
    }
    return (myl_i16)y;
}

// Gewichte int8, `zeilen` x `spalten`, Zeile fuer Zeile; Eingaben int16,
// `stapel` x `spalten`; Ausgabe `stapel` x `zeilen`. Je Fadengruppe eine
// Kachel aus 64 Zeilen und 16 Eingaben; jeder Faden rechnet 4 Zeilen einer
// Eingabe.
MYL_KERN void myl_w8a16(const myl_i8* w, const myl_i16* x, const myl_i8* abstaende, myl_i16* aus,
                        int zeilen, int spalten, int stapel) {
    // Die Polster (+4, +2) verschieben jede Zeile um eine Bank.
    __shared__ myl_i8 kw[KACHEL_ZEILEN][STUECK + 4];
    __shared__ myl_i16 kx[KACHEL_EINGABEN][STUECK + 2];
    const int tx = (int)threadIdx.x;
    const int ty = (int)threadIdx.y;
    const int faden = ty * FAEDEN_X + tx;
    const myl_i64 zeile0 = (myl_i64)blockIdx.x * KACHEL_ZEILEN;
    const myl_i64 eingabe0 = (myl_i64)blockIdx.y * KACHEL_EINGABEN;
    myl_i64 summe[ZEILEN_JE_FADEN];
    for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
        summe[r] = 0;
    }
    for (int k0 = 0; k0 < spalten; k0 += STUECK) {
        for (int i = faden; i < KACHEL_ZEILEN * STUECK; i += FAEDEN) {
            int r = i / STUECK;
            int k = i % STUECK;
            myl_i64 z = zeile0 + r;
            int s = k0 + k;
            kw[r][k] = (z < zeilen && s < spalten) ? w[z * spalten + s] : (myl_i8)0;
        }
        for (int i = faden; i < KACHEL_EINGABEN * STUECK; i += FAEDEN) {
            int e = i / STUECK;
            int k = i % STUECK;
            myl_i64 b = eingabe0 + e;
            int s = k0 + k;
            kx[e][k] = (b < stapel && s < spalten) ? x[b * spalten + s] : (myl_i16)0;
        }
        __syncthreads();
        myl_i32 teil[ZEILEN_JE_FADEN];
        for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
            teil[r] = 0;
        }
        for (int k = 0; k < STUECK; k++) {
            myl_i32 xv = kx[tx][k];
            for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
                teil[r] += (myl_i32)kw[ty + FAEDEN_Y * r][k] * xv;
            }
        }
        for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
            summe[r] += (myl_i64)teil[r];
        }
        // Erst wenn alle gelesen haben, darf das naechste Stueck laden.
        __syncthreads();
    }
    const myl_i64 b = eingabe0 + tx;
    for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
        myl_i64 z = zeile0 + ty + FAEDEN_Y * r;
        if (z < zeilen && b < stapel) {
            aus[b * zeilen + z] = klemmen(umskalieren(summe[r], (int)abstaende[z]));
        }
    }
}

// Ternaere Gewichte: je Zeile `spalten / 4` Musterbytes und `spalten / 128`
// Betraege. Format wie in `ternaer.rs`: Je Gruppe 32 Byte in zwei Bloecken
// zu 16 fuer je 64 Gewichte; Byte j eines Blocks traegt in den Bits 2s und
// 2s+1 den Code c des Gewichts 16s + j, und das Gewicht ist c - 1 (Code 3
// heisst +2). Je Gruppe die Summe t * x in int32, mal dem Betrag in int64:
// dieselbe ganze Zahl wie `sum_g m_g * (sum_{i in g} t_i * x_i)` der CPU.
MYL_KERN void myl_ternaer(const myl_u8* muster, const myl_i16* betraege, const myl_i16* x,
                          const myl_i8* abstaende, myl_i16* aus, int zeilen, int spalten, int stapel) {
    __shared__ myl_i8 kt[KACHEL_ZEILEN][GRUPPE + 4];
    __shared__ myl_i16 kx[KACHEL_EINGABEN][GRUPPE + 2];
    const int tx = (int)threadIdx.x;
    const int ty = (int)threadIdx.y;
    const int faden = ty * FAEDEN_X + tx;
    const myl_i64 zeile0 = (myl_i64)blockIdx.x * KACHEL_ZEILEN;
    const myl_i64 eingabe0 = (myl_i64)blockIdx.y * KACHEL_EINGABEN;
    const int gruppen = spalten / GRUPPE;
    const myl_i64 bytes_je_zeile = spalten / 4;
    myl_i64 summe[ZEILEN_JE_FADEN];
    for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
        summe[r] = 0;
    }
    for (int g = 0; g < gruppen; g++) {
        // 64 Zeilen zu 32 Musterbytes, je Byte vier Gewichte.
        for (int i = faden; i < KACHEL_ZEILEN * (GRUPPE / 4); i += FAEDEN) {
            int r = i / (GRUPPE / 4);
            int p = i % (GRUPPE / 4);
            myl_i64 z = zeile0 + r;
            int spalte = (p / 16) * 64 + (p % 16);
            if (z < zeilen) {
                unsigned int B = (unsigned int)muster[z * bytes_je_zeile + (myl_i64)g * (GRUPPE / 4) + p];
                kt[r][spalte] = (myl_i8)((int)(B & 3u) - 1);
                kt[r][spalte + 16] = (myl_i8)((int)((B >> 2) & 3u) - 1);
                kt[r][spalte + 32] = (myl_i8)((int)((B >> 4) & 3u) - 1);
                kt[r][spalte + 48] = (myl_i8)((int)((B >> 6) & 3u) - 1);
            } else {
                kt[r][spalte] = 0;
                kt[r][spalte + 16] = 0;
                kt[r][spalte + 32] = 0;
                kt[r][spalte + 48] = 0;
            }
        }
        for (int i = faden; i < KACHEL_EINGABEN * GRUPPE; i += FAEDEN) {
            int e = i / GRUPPE;
            int k = i % GRUPPE;
            myl_i64 b = eingabe0 + e;
            kx[e][k] = (b < stapel) ? x[b * spalten + (myl_i64)g * GRUPPE + k] : (myl_i16)0;
        }
        __syncthreads();
        myl_i32 teil[ZEILEN_JE_FADEN];
        for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
            teil[r] = 0;
        }
        for (int k = 0; k < GRUPPE; k++) {
            myl_i32 xv = kx[tx][k];
            for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
                teil[r] += (myl_i32)kt[ty + FAEDEN_Y * r][k] * xv;
            }
        }
        for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
            myl_i64 z = zeile0 + ty + FAEDEN_Y * r;
            if (z < zeilen) {
                summe[r] += (myl_i64)teil[r] * (myl_i64)betraege[z * gruppen + g];
            }
        }
        __syncthreads();
    }
    const myl_i64 b = eingabe0 + tx;
    for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
        myl_i64 z = zeile0 + ty + FAEDEN_Y * r;
        if (z < zeilen && b < stapel) {
            aus[b * zeilen + z] = klemmen(umskalieren(summe[r], (int)abstaende[z]));
        }
    }
}

// Vier Bit je Gewicht: je Zeile `spalten / 2` Codebytes und `spalten / 128`
// Gitter zu zwei Byte (Schritt a als u8, Versatz b als i8). Format wie in
// `vierbit.rs`: Je Gruppe 64 Byte in vier Bloecken zu 16 fuer je 32
// Gewichte; Byte j eines Blocks traegt im unteren Halbbyte den Code q des
// Gewichts j und im oberen den des Gewichts 16 + j, und das Gewicht ist
// a * q + b. Je Gruppe die Summe q * x und die Summe x in int32, zusammen
// in int64 als a * (q * x) + b * x: dieselbe ganze Zahl wie
// `sum_g sum_{i in g} (a_g q_i + b_g) x_i` der CPU, auch fuer Schritte und
// Versaetze, deren Werte nicht in int8 passen.
//
// Wertebereich: q * x je Gruppe hoechstens 128 * 15 * 32 768 < 2^26, die
// Summe x hoechstens 128 * 32 768 = 2^22, beide in int32.
MYL_KERN void myl_vierbit(const myl_u8* codes, const myl_u8* gitter, const myl_i16* x,
                          const myl_i8* abstaende, myl_i16* aus, int zeilen, int spalten, int stapel) {
    __shared__ myl_i8 kq[KACHEL_ZEILEN][GRUPPE + 4];
    __shared__ myl_i16 kx[KACHEL_EINGABEN][GRUPPE + 2];
    const int tx = (int)threadIdx.x;
    const int ty = (int)threadIdx.y;
    const int faden = ty * FAEDEN_X + tx;
    const myl_i64 zeile0 = (myl_i64)blockIdx.x * KACHEL_ZEILEN;
    const myl_i64 eingabe0 = (myl_i64)blockIdx.y * KACHEL_EINGABEN;
    const int gruppen = spalten / GRUPPE;
    const myl_i64 bytes_je_zeile = spalten / 2;
    myl_i64 summe[ZEILEN_JE_FADEN];
    for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
        summe[r] = 0;
    }
    for (int g = 0; g < gruppen; g++) {
        // 64 Zeilen zu 64 Codebytes, je Byte zwei Gewichte.
        for (int i = faden; i < KACHEL_ZEILEN * (GRUPPE / 2); i += FAEDEN) {
            int r = i / (GRUPPE / 2);
            int p = i % (GRUPPE / 2);
            myl_i64 z = zeile0 + r;
            int spalte = (p / 16) * 32 + (p % 16);
            if (z < zeilen) {
                unsigned int B = (unsigned int)codes[z * bytes_je_zeile + (myl_i64)g * (GRUPPE / 2) + p];
                kq[r][spalte] = (myl_i8)(B & 15u);
                kq[r][spalte + 16] = (myl_i8)(B >> 4);
            } else {
                kq[r][spalte] = 0;
                kq[r][spalte + 16] = 0;
            }
        }
        for (int i = faden; i < KACHEL_EINGABEN * GRUPPE; i += FAEDEN) {
            int e = i / GRUPPE;
            int k = i % GRUPPE;
            myl_i64 b = eingabe0 + e;
            kx[e][k] = (b < stapel) ? x[b * spalten + (myl_i64)g * GRUPPE + k] : (myl_i16)0;
        }
        __syncthreads();
        myl_i32 teil[ZEILEN_JE_FADEN];
        for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
            teil[r] = 0;
        }
        myl_i32 xsumme = 0;
        for (int k = 0; k < GRUPPE; k++) {
            myl_i32 xv = kx[tx][k];
            xsumme += xv;
            for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
                teil[r] += (myl_i32)kq[ty + FAEDEN_Y * r][k] * xv;
            }
        }
        for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
            myl_i64 z = zeile0 + ty + FAEDEN_Y * r;
            if (z < zeilen) {
                myl_i64 stelle = (z * gruppen + g) * 2;
                myl_i64 schritt = (myl_i64)gitter[stelle];
                // Das Byte als i8 von Hand: Die Umwandlung eines Werts ueber
                // 127 nach `signed char` ist vor C++20 nicht festgelegt.
                myl_i64 versatz = (myl_i64)gitter[stelle + 1];
                if (versatz > 127) {
                    versatz -= 256;
                }
                summe[r] += (myl_i64)teil[r] * schritt + (myl_i64)xsumme * versatz;
            }
        }
        __syncthreads();
    }
    const myl_i64 b = eingabe0 + tx;
    for (int r = 0; r < ZEILEN_JE_FADEN; r++) {
        myl_i64 z = zeile0 + ty + FAEDEN_Y * r;
        if (z < zeilen && b < stapel) {
            aus[b * zeilen + z] = klemmen(umskalieren(summe[r], (int)abstaende[z]));
        }
    }
}

// Der Kopf des Modells: Gewichte int16, `zeilen` x `spalten`, Zeile fuer
// Zeile, dauerhaft auf der Karte; eine Eingabe int16 (`spalten`); je Zeile ein
// Abstand (uint8); Ausgabe int32 je Zeile. Wie `logits_stapel_aus_normierten`
// im Laufzeitkern: exakte Summe in int64, dann `umskalieren` um
// `abstaende[z] + zusatz` (der Abstand der Zeile plus die Skala der Eingabe
// minus die Skala der Logits) und Kappen auf int32.
//
// Je Fadengruppe 8 Zeilen zu je 32 Bahnen; jede Bahn summiert jede 32. Spalte
// ihrer Zeile. Ein Produkt int16 * int16 passt in int32 (hoechstens 2^30), die
// Summe nicht, darum int64. Zusammengefuehrt wird ueber den gemeinsamen
// Speicher in einer festen Reihenfolge; da jede Addition exakt ist, aendert
// sie keine Zahl.
// Tausch im Warp: der Wert der Bahn `bahn ^ maske` (alle 32 Bahnen rufen
// gemeinsam auf). Im Nachbau steht er in `nachbau.hpp`.
#if defined(__CUDACC_RTC__)
MYL_GERAET myl_i64 myl_tausch(myl_i64 v, int maske) {
    return __shfl_xor_sync(0xffffffffu, v, maske);
}
#elif defined(__HIPCC_RTC__)
MYL_GERAET myl_i64 myl_tausch(myl_i64 v, int maske) {
    return __shfl_xor(v, maske);
}
#endif
#define KOPF_ZEILEN 8
#define KOPF_BAHNEN 32
// Vier int16 ab `p` (8 Byte ausgerichtet): auf der Karte ein Zugriff, im
// Nachbau einzeln.
MYL_GERAET void kopf_vier(const myl_i16* p, myl_i32* aus) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    const uint2 v = *(const uint2*)p;
    aus[0] = (myl_i32)(myl_i16)(v.x & 0xffffu);
    aus[1] = (myl_i32)(myl_i16)(v.x >> 16);
    aus[2] = (myl_i32)(myl_i16)(v.y & 0xffffu);
    aus[3] = (myl_i32)(myl_i16)(v.y >> 16);
#else
    for (int t = 0; t < 4; t++) {
        aus[t] = (myl_i32)p[t];
    }
#endif
}

// ⚑ Vier Werte je Zugriff (2026-12-13), wenn die Spaltenzahl durch vier
// teilbar ist: vorher lud jede Bahn 2 Byte je Schritt. Jedes Produkt in int64
// (zwei Produkte zu je 2^30 passen nicht mehr in int32).
MYL_KERN void myl_kopf(const myl_i16* w, const myl_i16* x, const myl_u8* abstaende, myl_i32* aus,
                       int zeilen, int spalten, int zusatz) {
    const int bahn = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    const myl_i64 z = (myl_i64)blockIdx.x * KOPF_ZEILEN + r;
    myl_i64 summe = 0;
    if (z < zeilen) {
        const myl_i16* zeile = w + z * (myl_i64)spalten;
        if ((spalten & 3) == 0) {
            for (int q = bahn; q < spalten / 4; q += KOPF_BAHNEN) {
                myl_i32 wv[4];
                myl_i32 xv[4];
                kopf_vier(zeile + 4 * q, wv);
                kopf_vier(x + 4 * q, xv);
                summe += (myl_i64)(wv[0] * xv[0]) + (myl_i64)(wv[1] * xv[1]) + (myl_i64)(wv[2] * xv[2]) +
                         (myl_i64)(wv[3] * xv[3]);
            }
        } else {
            for (int k = bahn; k < spalten; k += KOPF_BAHNEN) {
                summe += (myl_i64)((myl_i32)zeile[k] * (myl_i32)x[k]);
            }
        }
    }
    // Im Warp zusammengefuehrt (2026-12-13), wie im Sammelkern.
    for (int weite = KOPF_BAHNEN / 2; weite > 0; weite /= 2) {
        summe += myl_tausch(summe, weite);
    }
    if (bahn == 0 && z < zeilen) {
        myl_i64 y = umskalieren(summe, (int)abstaende[z] + zusatz);
        if (y < -2147483648LL) {
            y = -2147483648LL;
        }
        if (y > 2147483647LL) {
            y = 2147483647LL;
        }
        aus[z] = (myl_i32)y;
    }
}

// ⚑ **Der Kopf in 12 Bit** (2026-12-13): Jeder Wert eines int16-Kopfs,
// der hoechstens 8 signifikante Bits hat, ist genau +-m * 2^e mit m < 256
// und e < 8. Abgelegt in zwei Ebenen: `m` ein Byte je Wert, dazu je Wert
// ein Halbbyte (Vorzeichen oben, e unten; Wert k im Byte k / 2, gerade k
// unten). Entpackt ist es dieselbe ganze Zahl, die Summe also dieselbe wie
// in `myl_kopf`; gelesen werden 1,5 statt 2 Byte je Wert. `spalten` ist
// durch 8 teilbar (das prueft der Aufrufer).
MYL_GERAET unsigned int mv_wort(const myl_u8* p) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    return *(const unsigned int*)p;
#else
    unsigned int w;
    __builtin_memcpy(&w, p, 4);
    return w;
#endif
}

MYL_GERAET unsigned int kopf_halb(const myl_u8* p) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    return (unsigned int)*(const unsigned short*)p;
#else
    unsigned short u;
    __builtin_memcpy(&u, p, 2);
    return u;
#endif
}

MYL_KERN void myl_kopf12(const myl_u8* m, const myl_u8* se, const myl_i16* x, const myl_u8* abstaende,
                         myl_i32* aus, int zeilen, int spalten, int zusatz) {
    const int bahn = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    const myl_i64 z = (myl_i64)blockIdx.x * KOPF_ZEILEN + r;
    myl_i64 summe = 0;
    if (z < zeilen) {
        const myl_u8* mz = m + z * (myl_i64)spalten;
        const myl_u8* sz = se + z * (myl_i64)(spalten / 2);
        for (int q = bahn; q < spalten / 4; q += KOPF_BAHNEN) {
            const unsigned int mw = mv_wort(mz + 4 * q);
            const unsigned int sw = kopf_halb(sz + 2 * q);
            myl_i32 xv[4];
            kopf_vier(x + 4 * q, xv);
            for (int j = 0; j < 4; j++) {
                const unsigned int nib = (sw >> (4 * j)) & 15u;
                const myl_i32 b = (myl_i32)(((mw >> (8 * j)) & 255u) << (nib & 7u));
                const myl_i32 w = (nib & 8u) ? -b : b;
                // |w| <= 255 * 2^7, |x| <= 2^15: das Produkt passt in int32.
                summe += (myl_i64)(w * xv[j]);
            }
        }
    }
    for (int weite = KOPF_BAHNEN / 2; weite > 0; weite /= 2) {
        summe += myl_tausch(summe, weite);
    }
    if (bahn == 0 && z < zeilen) {
        myl_i64 y = umskalieren(summe, (int)abstaende[z] + zusatz);
        if (y < -2147483648LL) {
            y = -2147483648LL;
        }
        if (y > 2147483647LL) {
            y = 2147483647LL;
        }
        aus[z] = (myl_i32)y;
    }
}

// ── Matrix mal Vektor (Stapel 1, 12.99i Stufe 2a, 2026-12-13) ─────────
//
// Dieselben drei Formate und dieselbe Zeilenformel wie `myl_w8a16`,
// `myl_ternaer` und `myl_vierbit`, mit derselben Signatur, aber fuer genau
// eine Eingabe (`stapel` muss 1 sein). Die Kachelkerne oben rechnen bei
// Stapel 1 in 15 von 16 Fadenspalten nur Nullen; hier rechnet je Zeile ein
// Verbund aus 32 Bahnen, jede Bahn liest vier Gewichtsbytes am Stueck.
//
// Bitgleich, weil jede Zeile eine exakte ganze Summe ist: Teilsummen in
// int32 ueber hoechstens ein Wort (Grenzen je Kern unten), dann in int64,
// zusammengefuehrt wie in `myl_kopf` ueber den gemeinsamen Speicher. Die
// Reihenfolge der Additionen aendert keine Zahl.
// Kleine Schleifen abrollen, damit ihre Felder in Registern liegen (auf der
// CPU leer: GCC kennt das Pragma nicht und wuerde warnen).
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
#define MYL_ABROLLEN _Pragma("unroll")
#else
#define MYL_ABROLLEN
#endif
#define MV_ZEILEN 8
#define MV_BAHNEN 32
#define MV_GRUPPE_Y MV_ZEILEN
// Warps je Fadengruppe des Sammelkerns; dieselbe Zahl steht in `treiber.rs`
// (`SAMMEL_Y`).
#define SAMMEL_Y 4
// 📌 Gemessen am 2026-12-13 (35B, je Matrix im Dauerbetrieb): 16 Byte je Bahn
// am Stueck, vier Zeilen je Faden, dauerhafte Fadengruppen und erst alle
// Woerter laden, dann rechnen waren jedes fuer sich langsamer als diese Form.

// Vier Bytes ab `p` als ein Wort, das erste Byte unten. Auf der Karte ein
// Wortzugriff (die Adresse ist durch vier teilbar); im Nachbau auf der CPU
// ueber `__builtin_memcpy`, denn ein `unsigned int*` auf Bytes verletzte dort
// die Aliasregel von C++.

// Das Byte `b` (0 bis 3) eines Worts als int8, von Hand wie beim Gitter.
MYL_GERAET int mv_i8(unsigned int wort, int b) {
    int v = (int)((wort >> (8 * b)) & 255u);
    return v > 127 ? v - 256 : v;
}

// Fuehrt die Teilsummen der Zeile `r` zusammen und schreibt das Ergebnis.
MYL_GERAET void mv_abschluss(myl_i64 (*teil)[MV_BAHNEN], int r, int bahn, myl_i64 summe, myl_i64 z,
                             int zeilen, const myl_i8* abstaende, myl_i16* aus) {
    teil[r][bahn] = summe;
    __syncthreads();
    for (int weite = MV_BAHNEN / 2; weite > 0; weite /= 2) {
        if (bahn < weite) {
            teil[r][bahn] += teil[r][bahn + weite];
        }
        __syncthreads();
    }
    if (bahn == 0 && z < zeilen) {
        aus[z] = klemmen(umskalieren(teil[r][0], (int)abstaende[z]));
    }
}

// Vier Eingaben ab `x + i` (`i` durch vier teilbar, also 8 Byte
// ausgerichtet): auf der Karte ein Zugriff (2026-12-13, vorher vier), im
// Nachbau einzeln.
MYL_GERAET void mv_x4(const myl_i16* x, int i, myl_i32* aus) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    const uint2 v = *(const uint2*)(x + i);
    aus[0] = (myl_i32)(myl_i16)(v.x & 0xffffu);
    aus[1] = (myl_i32)(myl_i16)(v.x >> 16);
    aus[2] = (myl_i32)(myl_i16)(v.y & 0xffffu);
    aus[3] = (myl_i32)(myl_i16)(v.y >> 16);
#else
    for (int t = 0; t < 4; t++) {
        aus[t] = (myl_i32)x[i + t];
    }
#endif
}

// Die Beitraege eines Worts i einer Zeile, je Format (Grenzen bei den Kernen).
MYL_GERAET myl_i64 mv8_wort(unsigned int wort, int i, const myl_i16* x) {
    myl_i32 xv[4];
    mv_x4(x, 4 * i, xv);
    myl_i32 t = 0;
    for (int b = 0; b < 4; b++) {
        t += mv_i8(wort, b) * xv[b];
    }
    return (myl_i64)t;
}

MYL_GERAET myl_i64 mv3_wort(unsigned int wort, int i, const myl_i16* betraege_z, const myl_i16* x) {
    const int g = i / (GRUPPE / 16);
    const int p = (i % (GRUPPE / 16)) * 4;
    const int basis = g * GRUPPE + (p / 16) * 64 + (p % 16);
    myl_i32 t = 0;
    for (int s = 0; s < 4; s++) {
        myl_i32 xv[4];
        mv_x4(x, basis + 16 * s, xv);
        for (int b = 0; b < 4; b++) {
            const unsigned int B = (wort >> (8 * b)) & 255u;
            t += ((int)((B >> (2 * s)) & 3u) - 1) * xv[b];
        }
    }
    return (myl_i64)t * (myl_i64)betraege_z[g];
}

MYL_GERAET myl_i64 mv4_wort(unsigned int wort, int i, const myl_u8* gitter_z, const myl_i16* x) {
    const int g = i / (GRUPPE / 8);
    const int p = (i % (GRUPPE / 8)) * 4;
    const int basis = g * GRUPPE + (p / 16) * 32 + (p % 16);
    myl_i32 qx = 0;
    myl_i32 xs = 0;
    myl_i32 x0[4];
    myl_i32 x1[4];
    mv_x4(x, basis, x0);
    mv_x4(x, basis + 16, x1);
    for (int b = 0; b < 4; b++) {
        const unsigned int B = (wort >> (8 * b)) & 255u;
        qx += (myl_i32)(B & 15u) * x0[b] + (myl_i32)(B >> 4) * x1[b];
        xs += x0[b] + x1[b];
    }
    myl_i32 versatz = (myl_i32)gitter_z[2 * g + 1];
    if (versatz > 127) {
        versatz -= 256;
    }
    // In int32 (2026-12-13): |qx| < 2^22 mal Schritt <= 255 bleibt unter
    // 2^30, |xs| <= 2^18 mal |Versatz| <= 128 unter 2^25, die Summe unter
    // 2^31. Die 64-Bit-Multiplikationen kosteten auf der Karte am meisten.
    return (myl_i64)(qx * (myl_i32)gitter_z[2 * g] + xs * versatz);
}

// Die Summe einer Bahn ueber ihre Woerter einer Zeile, je Format: Bahn b
// liest die Woerter b, b + 32, ... (benachbarte Bahnen benachbarte Woerter,
// also auch benachbarte Eingaben), je Durchlauf vier unabhaengige
// (2026-12-13; 16 Byte je Bahn am Stueck waren langsamer, die Eingaben
// lagen dann verstreut). Jede Summe ist exakt.
#define MV_VIER (4 * MV_BAHNEN)
MYL_GERAET myl_i64 mv8_bahn(const myl_i8* w, const myl_i16* x, myl_i64 z, int spalten, int bahn, int nb) {
    myl_i64 summe = 0;
    const myl_u8* zeile = (const myl_u8*)(w + z * (myl_i64)spalten);
    if ((spalten & 3) == 0) {
        const int worte = spalten / 4;
        int i = bahn;
        for (; i + 3 * nb < worte; i += (4 * nb)) {
            const unsigned int a0 = mv_wort(zeile + 4 * i);
            const unsigned int a1 = mv_wort(zeile + 4 * (i + nb));
            const unsigned int a2 = mv_wort(zeile + 4 * (i + 2 * nb));
            const unsigned int a3 = mv_wort(zeile + 4 * (i + 3 * nb));
            summe += mv8_wort(a0, i, x) + mv8_wort(a1, i + nb, x) + mv8_wort(a2, i + 2 * nb, x) +
                     mv8_wort(a3, i + 3 * nb, x);
        }
        for (; i < worte; i += nb) {
            summe += mv8_wort(mv_wort(zeile + 4 * i), i, x);
        }
    } else {
        for (int k = bahn; k < spalten; k += nb) {
            summe += (myl_i64)((myl_i32)((const myl_i8*)zeile)[k] * (myl_i32)x[k]);
        }
    }
    return summe;
}

MYL_GERAET myl_i64 mv3_bahn(const myl_u8* muster, const myl_i16* betraege, const myl_i16* x, myl_i64 z,
                            int spalten, int bahn, int nb) {
    const int gruppen = spalten / GRUPPE;
    myl_i64 summe = 0;
    const myl_u8* zeile = muster + z * (myl_i64)(spalten / 4);
    const myl_i16* bz = betraege + z * gruppen;
    const int worte = gruppen * (GRUPPE / 16);
    int i = bahn;
    for (; i + 3 * nb < worte; i += (4 * nb)) {
        const unsigned int a0 = mv_wort(zeile + 4 * i);
        const unsigned int a1 = mv_wort(zeile + 4 * (i + nb));
        const unsigned int a2 = mv_wort(zeile + 4 * (i + 2 * nb));
        const unsigned int a3 = mv_wort(zeile + 4 * (i + 3 * nb));
        summe += mv3_wort(a0, i, bz, x) + mv3_wort(a1, i + nb, bz, x) + mv3_wort(a2, i + 2 * nb, bz, x) +
                 mv3_wort(a3, i + 3 * nb, bz, x);
    }
    for (; i < worte; i += nb) {
        summe += mv3_wort(mv_wort(zeile + 4 * i), i, bz, x);
    }
    return summe;
}

MYL_GERAET myl_i64 mv4_bahn(const myl_u8* codes, const myl_u8* gitter, const myl_i16* x, myl_i64 z, int spalten,
                            int bahn, int nb) {
    const int gruppen = spalten / GRUPPE;
    myl_i64 summe = 0;
    const myl_u8* zeile = codes + z * (myl_i64)(spalten / 2);
    const myl_u8* gz = gitter + z * gruppen * 2;
    const int worte = gruppen * (GRUPPE / 8);
    int i = bahn;
    for (; i + 3 * nb < worte; i += (4 * nb)) {
        const unsigned int a0 = mv_wort(zeile + 4 * i);
        const unsigned int a1 = mv_wort(zeile + 4 * (i + nb));
        const unsigned int a2 = mv_wort(zeile + 4 * (i + 2 * nb));
        const unsigned int a3 = mv_wort(zeile + 4 * (i + 3 * nb));
        summe += mv4_wort(a0, i, gz, x) + mv4_wort(a1, i + nb, gz, x) + mv4_wort(a2, i + 2 * nb, gz, x) +
                 mv4_wort(a3, i + 3 * nb, gz, x);
    }
    for (; i < worte; i += nb) {
        summe += mv4_wort(mv_wort(zeile + 4 * i), i, gz, x);
    }
    return summe;
}

// int8: je Wort vier Gewichte, |w * x| <= 2^22, vier davon in int32.
MYL_KERN void myl_mv8(const myl_i8* w, const myl_i16* x, const myl_i8* abstaende, myl_i16* aus,
                      int zeilen, int spalten, int stapel) {
    __shared__ myl_i64 teil[MV_ZEILEN][MV_BAHNEN];
    (void)stapel;
    const int bahn = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    const myl_i64 z = (myl_i64)blockIdx.x * MV_ZEILEN + r;
    const myl_i64 summe = z < zeilen ? mv8_bahn(w, x, z, spalten, bahn, MV_BAHNEN) : 0;
    mv_abschluss(teil, r, bahn, summe, z, zeilen, abstaende, aus);
}

// Ternaer, Format wie `myl_ternaer`: je Gruppe acht Worte. Wort i einer
// Gruppe traegt die Bytes 4i bis 4i+3, also Block (4i) / 16 und dort die
// Stellen j = (4i) % 16 bis j + 3; Bitpaar s eines Bytes ist das Gewicht
// 64 * Block + 16 s + j. Je Wort 16 Gewichte zu |t| <= 2, also |t * x| <= 2^16
// und die Summe des Worts unter 2^20; mal dem Betrag der Gruppe in int64.
MYL_KERN void myl_mv3(const myl_u8* muster, const myl_i16* betraege, const myl_i16* x,
                      const myl_i8* abstaende, myl_i16* aus, int zeilen, int spalten, int stapel) {
    __shared__ myl_i64 teil[MV_ZEILEN][MV_BAHNEN];
    (void)stapel;
    const int bahn = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    const myl_i64 z = (myl_i64)blockIdx.x * MV_ZEILEN + r;
    const myl_i64 summe = z < zeilen ? mv3_bahn(muster, betraege, x, z, spalten, bahn, MV_BAHNEN) : 0;
    mv_abschluss(teil, r, bahn, summe, z, zeilen, abstaende, aus);
}

// Vier Bit, Format wie `myl_vierbit`: je Gruppe 16 Worte. Wort i einer Gruppe
// traegt die Bytes 4i bis 4i+3, also Block (4i) / 16 und dort die Stellen
// j = (4i) % 16 bis j + 3; das untere Halbbyte ist das Gewicht 32 * Block + j,
// das obere 32 * Block + 16 + j. Je Wort wie die CPU a * (sum q x) + b * (sum
// x): |sum q x| <= 8 * 15 * 2^15 < 2^22, |sum x| <= 2^18, beide in int32, das
// Produkt mit Schritt und Versatz in int64.
MYL_KERN void myl_mv4(const myl_u8* codes, const myl_u8* gitter, const myl_i16* x,
                      const myl_i8* abstaende, myl_i16* aus, int zeilen, int spalten, int stapel) {
    __shared__ myl_i64 teil[MV_ZEILEN][MV_BAHNEN];
    (void)stapel;
    const int bahn = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    const myl_i64 z = (myl_i64)blockIdx.x * MV_ZEILEN + r;
    const myl_i64 summe = z < zeilen ? mv4_bahn(codes, gitter, x, z, spalten, bahn, MV_BAHNEN) : 0;
    mv_abschluss(teil, r, bahn, summe, z, zeilen, abstaende, aus);
}

// ── Viele Matrizen in einem Start (2026-12-13) ─────────────────────────
//
// Ein Auftrag je Matrix, als Tabelle auf der Karte; Adressen sind Adressen
// auf der Karte (im Nachbau auf der CPU Adressen im Prozess). `art` 0 int8,
// 1 ternaer, 2 vier Bit; `hilf` sind Betraege bzw. Gitter. `block0` ist die
// erste Fadengruppe des Auftrags; die Auftraege liegen nach `block0`
// aufsteigend und luekenlos, jeder mit `ceil(zeilen / sammel_zeilen(art, spalten))` Gruppen.
// Jede Fadengruppe rechnet genau wie im Einzelkern, also bitgleich zu ihm.
struct MylAuftrag {
    myl_u64 w;
    myl_u64 hilf;
    myl_u64 x;
    myl_u64 abstaende;
    myl_u64 aus;
    myl_i32 zeilen;
    myl_i32 spalten;
    myl_i32 art;
    myl_i32 block0;
};

// ⚑ **Vier Bit mit vorbereiteten Eingaben** (2026-12-13): Alle Zeilen einer
// Fadengruppe gehoeren zu einem Auftrag, also zu einem x. Die Gruppe legt je
// Wort die acht Eingaben (als zwei Vektoren zu vier) und ihre Summe einmal in
// den gemeinsamen Speicher; je Wort und Zeile bleiben dann das Auspacken der
// acht Gewichte und acht Multiplikationen. Vorher je Wort und Zeile rund 75
// Befehle, die Rechnung lag neben dem Speicher als zweite Grenze.
#define VB_WORTE 256
// Zeilen je Warp nacheinander (2026-12-13): lange Zeilen (ab 512 Woertern)
// eine, sonst zwei; lange Zeilen fuellten sonst zu wenige Fadengruppen
// (out_proj: 2048 Zeilen, 128 Gruppen auf 82 Multiprozessoren). Dieselbe
// Regel steht in `treiber.rs` (`sammel_je`).
MYL_GERAET int sammel_je(int art, int spalten) {
    // Ein Paar (Merkbit 0x400): zwei Zeilen je Warp, je zwei Matrizen.
    if (art & 0x400) {
        return 2;
    }
    art &= 0xff;
    const int bytes = art == 0 ? spalten : (art == 1 ? spalten / 4 : spalten / 2);
    return bytes / 4 >= 512 ? 1 : 2;
}
// Bahnen je Zeile im Sammelkern nach den Woertern einer Zeile; dieselbe
// Regel steht in `treiber.rs` (`sammel_bahnen`).
MYL_GERAET int sammel_bahnen(int art, int spalten) {
    art &= 0xff;
    const int bytes = art == 0 ? spalten : (art == 1 ? spalten / 4 : spalten / 2);
    const int worte = bytes / 4;
    return worte >= 256 ? 32 : (worte >= 128 ? 16 : 8);
}

// Zeilen je Fadengruppe des Sammelkerns (mit Spaltenteilung, Merkbit
// 0x1000, eine; dieser Zweig in `sammel_gruppe` braucht die Zahl nicht).
MYL_GERAET int sammel_zeilen(int art, int spalten) {
    return sammel_je(art, spalten) * SAMMEL_Y * (MV_BAHNEN / sammel_bahnen(art, spalten));
}

MYL_GERAET void aus_schreiben(myl_i64 summe, myl_i64 z, const myl_i8* abstaende, myl_i16* aus) {
    aus[z] = klemmen(umskalieren(summe, (int)abstaende[z]));
}
struct alignas(16) MylVier {
    myl_i32 a;
    myl_i32 b;
    myl_i32 c;
    myl_i32 d;
};

// Schritt (unteres Byte) und Versatz (oberes, mit Vorzeichen) der Gruppe g
// aus einem 16-Bit-Zugriff (die Gitter liegen zu zwei Byte je Gruppe).
MYL_GERAET void gitter_lesen(const myl_u8* gz, int g, myl_i32* schritt, myl_i32* versatz) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    const unsigned int v = (unsigned int)*(const unsigned short*)(gz + 2 * g);
#else
    unsigned short u;
    __builtin_memcpy(&u, gz + 2 * g, 2);
    const unsigned int v = u;
#endif
    *schritt = (myl_i32)(v & 255u);
    const myl_i32 o = (myl_i32)(v >> 8);
    *versatz = o > 127 ? o - 256 : o;
}

MYL_GERAET myl_i64 mv4_vb_wort(unsigned int w, int i, const MylVier* X0, const MylVier* X1, const myl_i32* XS,
                               const myl_u8* gz) {
    const MylVier v0 = X0[i];
    const MylVier v1 = X1[i];
    myl_i32 schritt;
    myl_i32 versatz;
    gitter_lesen(gz, i / (GRUPPE / 8), &schritt, &versatz);
    const myl_i32 qx = (myl_i32)(w & 15u) * v0.a + (myl_i32)((w >> 4) & 15u) * v1.a +
                       (myl_i32)((w >> 8) & 15u) * v0.b + (myl_i32)((w >> 12) & 15u) * v1.b +
                       (myl_i32)((w >> 16) & 15u) * v0.c + (myl_i32)((w >> 20) & 15u) * v1.c +
                       (myl_i32)((w >> 24) & 15u) * v0.d + (myl_i32)(w >> 28) * v1.d;
    // In int32 wie in `mv4_wort` (Grenzen dort).
    return (myl_i64)(qx * schritt + XS[i] * versatz);
}

// Zwei Woerter je Durchlauf (2026-12-13): beide Ladevorgaenge zuerst, dann
// die Rechnung; das Gitter mit einem 16-Bit-Zugriff statt zwei Bytes.
MYL_GERAET myl_i64 mv4_vorbereitet(const MylVier* X0, const MylVier* X1, const myl_i32* XS, const myl_u8* codes,
                                   const myl_u8* gitter, myl_i64 z, int spalten, int bahn, int nb) {
    const int gruppen = spalten / GRUPPE;
    const int worte = gruppen * (GRUPPE / 8);
    const myl_u8* zeile = codes + z * (myl_i64)(spalten / 2);
    const myl_u8* gz = gitter + z * gruppen * 2;
    myl_i64 summe = 0;
    int i = bahn;
    for (; i + nb < worte; i += 2 * nb) {
        const unsigned int w0 = mv_wort(zeile + 4 * i);
        const unsigned int w1 = mv_wort(zeile + 4 * (i + nb));
        summe += mv4_vb_wort(w0, i, X0, X1, XS, gz) + mv4_vb_wort(w1, i + nb, X0, X1, XS, gz);
    }
    for (; i < worte; i += nb) {
        summe += mv4_vb_wort(mv_wort(zeile + 4 * i), i, X0, X1, XS, gz);
    }
    return summe;
}

// ⚑ **Ein Paar aus gate und up** (2026-12-14): Zeile z zweier Matrizen mit
// derselben Eingabe, wie zwei Aufrufe von `mv4_vorbereitet`; jeder Faden
// liest die vorbereiteten Eingaben einmal fuer beide.
MYL_GERAET void mv4_paar(const MylVier* X0, const MylVier* X1, const myl_i32* XS, const myl_u8* codes0,
                         const myl_u8* gitter0, const myl_u8* codes1, const myl_u8* gitter1, myl_i64 z, int spalten,
                         int bahn, int nb, myl_i64* s0, myl_i64* s1) {
    const int gruppen = spalten / GRUPPE;
    const int worte = gruppen * (GRUPPE / 8);
    const myl_u8* zeile0 = codes0 + z * (myl_i64)(spalten / 2);
    const myl_u8* zeile1 = codes1 + z * (myl_i64)(spalten / 2);
    const myl_u8* gz0 = gitter0 + z * gruppen * 2;
    const myl_u8* gz1 = gitter1 + z * gruppen * 2;
    myl_i64 a0 = 0;
    myl_i64 a1 = 0;
    for (int i = bahn; i < worte; i += nb) {
        const unsigned int w0 = mv_wort(zeile0 + 4 * i);
        const unsigned int w1 = mv_wort(zeile1 + 4 * i);
        const MylVier v0 = X0[i];
        const MylVier v1 = X1[i];
        const myl_i32 xs = XS[i];
        const int g = i / (GRUPPE / 8);
        myl_i32 schritt0;
        myl_i32 versatz0;
        myl_i32 schritt1;
        myl_i32 versatz1;
        gitter_lesen(gz0, g, &schritt0, &versatz0);
        gitter_lesen(gz1, g, &schritt1, &versatz1);
        const myl_i32 q0 = (myl_i32)(w0 & 15u) * v0.a + (myl_i32)((w0 >> 4) & 15u) * v1.a +
                           (myl_i32)((w0 >> 8) & 15u) * v0.b + (myl_i32)((w0 >> 12) & 15u) * v1.b +
                           (myl_i32)((w0 >> 16) & 15u) * v0.c + (myl_i32)((w0 >> 20) & 15u) * v1.c +
                           (myl_i32)((w0 >> 24) & 15u) * v0.d + (myl_i32)(w0 >> 28) * v1.d;
        const myl_i32 q1 = (myl_i32)(w1 & 15u) * v0.a + (myl_i32)((w1 >> 4) & 15u) * v1.a +
                           (myl_i32)((w1 >> 8) & 15u) * v0.b + (myl_i32)((w1 >> 12) & 15u) * v1.b +
                           (myl_i32)((w1 >> 16) & 15u) * v0.c + (myl_i32)((w1 >> 20) & 15u) * v1.c +
                           (myl_i32)((w1 >> 24) & 15u) * v0.d + (myl_i32)(w1 >> 28) * v1.d;
        // In int32 wie in `mv4_wort` (Grenzen dort).
        a0 += (myl_i64)(q0 * schritt0 + xs * versatz0);
        a1 += (myl_i64)(q1 * schritt1 + xs * versatz1);
    }
    *s0 = a0;
    *s1 = a1;
}

MYL_GERAET myl_i64 rescale64(myl_i64 wert, int ein, int aus);
MYL_GERAET myl_i32 rescale32(myl_i32 wert, int ein, int aus);
MYL_GERAET myl_i16 klemmen16(myl_i64 y);
MYL_GERAET myl_i64 sigmoid_nach(int x, const myl_i16* lut, int laenge, int versatz, int aus_frac);
MYL_GERAET myl_i64 silu_nach(int x, const myl_i16* lut, int laenge, int versatz, int ein_frac, int aus_frac);
MYL_GERAET myl_i64 silu_zerlegt_k(myl_i64 x, int x_frac, const myl_i16* lut, int laenge, int versatz, int sig_ein,
                                  int sig_aus, int aus_frac);

// ⚑ **SiLU nach dem Schreiben** (Merkbit 0x2000, nur int8, 2026-12-17): die
// Zeile wie `aus_schreiben` auf int16, dann `silu_zerlegt` wie
// `myl_strom_silu` (das Ab der Torbloecke im Stromweg; ein Start weniger je
// Torblock). `hilf` zeigt auf die Tafel der Sigmoid (u64), dann sechs int32:
// ein_frac, laenge, versatz, sig_ein, sig_aus, aus_frac.
MYL_GERAET void sammel_schreiben(int art_voll, myl_u64 hilf, myl_i64 summe, myl_i64 z, const myl_i8* abstaende,
                                 myl_i16* aus) {
    if ((art_voll & 0x2000) != 0) {
        const myl_u64* pp = (const myl_u64*)hilf;
        const myl_i32* pz = (const myl_i32*)(pp + 1);
        const myl_i16 d = klemmen(umskalieren(summe, (int)abstaende[z]));
        aus[z] = klemmen16(silu_zerlegt_k((myl_i64)d, pz[0], (const myl_i16*)pp[0], pz[1], pz[2], pz[3], pz[4], pz[5]));
    } else {
        aus_schreiben(summe, z, abstaende, aus);
    }
}

// ⚑ **Der Auftrag einer Fadengruppe, binaer gesucht** (2026-12-25): der
// letzte Auftrag, der hoechstens bei `block` beginnt (sonst der erste). Die
// Auftraege liegen nach `block0` aufsteigend (ein up eines Paars ohne eigene
// Gruppen teilt `block0` mit dem folgenden), die Bedingung gilt also fuer
// einen Anfang der Liste, und der groesste Index darin ist derselbe wie in
// der linearen Suche. Vorher lief jede Gruppe alle Auftraege ab: Beim
// gebuendelten Vorlauf eines Gemischs (gut 200 Experten, rund 200 000
// Gruppen, die meisten ohne Token) kostete das je Gruppe einige
// Mikrosekunden. Fuer alle Faeden der Gruppe derselbe Weg.
MYL_GERAET int auftrag_suchen(const MylAuftrag* auftraege, int anzahl, int block) {
    int lo = 0;
    int hi = anzahl - 1;
    while (lo < hi) {
        const int mitte = (lo + hi + 1) / 2;
        if (auftraege[mitte].block0 <= block) {
            lo = mitte;
        } else {
            hi = mitte - 1;
        }
    }
    return lo;
}

// Je Fadengruppe eine Zeilengruppe; `gesamt` ist die Zahl der Gruppen.
// 📌 Gemessen am 2026-12-13: dauerhafte Fadengruppen (die Tabelle einmal in
// den gemeinsamen Speicher, dann Zeilengruppe um Zeilengruppe) waren
// langsamer, es liefen weniger Gruppen zugleich.
// Der Rumpf des Sammelkerns fuer die Fadengruppe `block`.
//
// `x_neu` und `aus_neu` (nicht null): Eingabe und Ziel des gefundenen
// Auftrags ersetzt (der gebuendelte Vorlauf, `myl_mv_stapel`); beim Paar nur
// das Ziel des gate, das up behaelt die Werte der SiLU.
MYL_GERAET void sammel_gruppe(const MylAuftrag* auftraege, int anzahl, int block, myl_u64 x_neu, myl_u64 aus_neu) {
    __shared__ MylVier X0[VB_WORTE];
    __shared__ MylVier X1[VB_WORTE];
    __shared__ myl_i32 XS[VB_WORTE];
    const int bahn = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    // Der letzte Auftrag, der hoechstens bei dieser Gruppe beginnt; fuer alle
    // Faeden der Gruppe derselbe, also kein Auseinanderlaufen vor den
    // Schranken.
    const int a = auftrag_suchen(auftraege, anzahl, block);
    MylAuftrag t = auftraege[a];
    if (x_neu != 0) {
        // ⚑ Teilsummen im Stapel (2026-12-16, zwei Karten): Das zweite Ziel
        // (auf der anderen Karte) rueckt um denselben Abstand wie das eigene;
        // den festen Unterschied der beiden Stapelbereiche traegt die Tabelle.
        if ((t.art & 0x100) != 0) {
            t.abstaende += aus_neu - t.aus;
        }
        t.x = x_neu;
        t.aus = aus_neu;
    }
    // ⚑ Teilsummen (Merkbit 0x100 in `art`, 2026-12-13): die rohe Summe je
    // Zeile in int64, ohne Umskalieren, nach `aus` und nach `abstaende` (dort
    // steht dann das zweite Ziel, auch auf einer anderen Karte). Zwei Karten
    // rechnen so je die Haelfte der Spalten; die Summe beider ist exakt.
    const bool roh = (t.art & 0x100) != 0;
    // ⚑ Paar (Merkbits 0x400 am gate, 0x800 am folgenden up, 2026-12-14):
    // Die Gruppen des gate rechnen Zeile z beider Matrizen und schreiben
    // gleich `silu_produkt(gate, up)`; das up hat keine eigenen Gruppen, sein
    // `aus` zeigt auf die Werte der SiLU (Tafel, dann sieben int32).
    const int art_voll = t.art;
    const bool paar = (t.art & 0x400) != 0;
    t.art &= 0xff;
    const myl_i16* x = (const myl_i16*)t.x;
    // ⚑ **Spaltenteilung** (Merkbit 0x1000, nur int8, 2026-12-17): alle
    // Warps der Fadengruppe an einer Zeile, jeder Faden jedes
    // `MV_BAHNEN * SAMMEL_Y`-te Wort, die Summe im Warp und dann ueber die
    // Warps im gemeinsamen Speicher; exakte ganze Summen, also dieselbe Zahl.
    // Fuer wenige lange Zeilen (der Router, das Ab der Torbloecke mit 4 mal
    // 2048 Spalten): sonst lief eine Zeile je Warp, 65 Fadengruppen auf 84
    // Multiprozessoren.
    if ((art_voll & 0x1000) != 0 && t.art == 0) {
        __shared__ myl_i64 warp_summe[SAMMEL_Y];
        const myl_i64 z = (myl_i64)(block - t.block0);
        myl_i64 summe = 0;
        if (z < t.zeilen) {
            summe = mv8_bahn((const myl_i8*)t.w, x, z, t.spalten, r * MV_BAHNEN + bahn, MV_BAHNEN * SAMMEL_Y);
        }
        for (int weite = MV_BAHNEN / 2; weite > 0; weite /= 2) {
            summe += myl_tausch(summe, weite);
        }
        if (bahn == 0) {
            warp_summe[r] = summe;
        }
        __syncthreads();
        if (r == 0 && bahn == 0 && z < t.zeilen) {
            myl_i64 s = 0;
            for (int i = 0; i < SAMMEL_Y; i++) {
                s += warp_summe[i];
            }
            if (roh) {
                ((myl_i64*)t.aus)[z] = s;
                ((myl_i64*)t.abstaende)[z] = s;
            } else {
                sammel_schreiben(art_voll, t.hilf, s, z, (const myl_i8*)t.abstaende, (myl_i16*)t.aus);
            }
        }
        // Der gemeinsame Speicher gehoert danach dem naechsten Aufruf
        // (`myl_mv_stapel` ruft diesen Rumpf je Token).
        __syncthreads();
        return;
    }
    const int worte4 = t.spalten / 8;
    if (t.art == 2 && t.spalten % GRUPPE == 0 && worte4 <= VB_WORTE) {
        // Die Eingaben je Wort vorbereiten (Lage wie in `mv4_wort`); die
        // Zeilen kommen danach.
        for (int i = r * MV_BAHNEN + bahn; i < worte4; i += MV_BAHNEN * SAMMEL_Y) {
            const int g = i / (GRUPPE / 8);
            const int p = (i % (GRUPPE / 8)) * 4;
            const int basis = g * GRUPPE + (p / 16) * 32 + (p % 16);
            myl_i32 x0[4];
            myl_i32 x1[4];
            mv_x4(x, basis, x0);
            mv_x4(x, basis + 16, x1);
            X0[i] = MylVier{x0[0], x0[1], x0[2], x0[3]};
            X1[i] = MylVier{x1[0], x1[1], x1[2], x1[3]};
            XS[i] = x0[0] + x0[1] + x0[2] + x0[3] + x1[0] + x1[1] + x1[2] + x1[3];
        }
        __syncthreads();
    }
    const bool vorbereitet = t.art == 2 && t.spalten % GRUPPE == 0 && worte4 <= VB_WORTE;
    // ⚑ Bahngruppen (2026-12-13): L Bahnen je Zeile nach der Zeilenlaenge
    // (`sammel_bahnen`), also 32 / L Zeilen je Warp zugleich; die
    // Fadengruppe deckt `sammel_zeilen` Zeilen. Kurze Zeilen (die
    // down-Projektionen, 64 Woerter) liessen sonst je Bahn zwei Woerter.
    const int L = sammel_bahnen(t.art, t.spalten);
    const int gi = bahn / L;
    const int li = bahn % L;
    const int je_warp = MV_BAHNEN / L;
    const int je = sammel_je(art_voll, t.spalten);
    if (paar) {
        const MylAuftrag t2 = auftraege[a + 1];
        for (int zi = 0; zi < je; zi++) {
        const myl_i64 z = (myl_i64)(block - t.block0) * sammel_zeilen(art_voll, t.spalten) +
                          (myl_i64)(zi * SAMMEL_Y + r) * je_warp + gi;
        myl_i64 s0 = 0;
        myl_i64 s1 = 0;
        if (z < t.zeilen) {
            if (vorbereitet) {
                mv4_paar(X0, X1, XS, (const myl_u8*)t.w, (const myl_u8*)t.hilf, (const myl_u8*)t2.w,
                         (const myl_u8*)t2.hilf, z, t.spalten, li, L, &s0, &s1);
            } else {
                s0 = mv4_bahn((const myl_u8*)t.w, (const myl_u8*)t.hilf, x, z, t.spalten, li, L);
                s1 = mv4_bahn((const myl_u8*)t2.w, (const myl_u8*)t2.hilf, x, z, t.spalten, li, L);
            }
        }
        for (int weite = L / 2; weite > 0; weite /= 2) {
            s0 += myl_tausch(s0, weite);
            s1 += myl_tausch(s1, weite);
        }
        if (li == 0 && z < t.zeilen) {
            const myl_i16 g = klemmen(umskalieren(s0, (int)((const myl_i8*)t.abstaende)[z]));
            const myl_i16 u = klemmen(umskalieren(s1, (int)((const myl_i8*)t2.abstaende)[z]));
            const myl_u64* pp = (const myl_u64*)t2.aus;
            const myl_i16* lut = (const myl_i16*)pp[0];
            // lut_laenge, silu_ein, versatz, silu_aus, gate_frac, up_frac, down_in_frac
            const myl_i32* pz = (const myl_i32*)(pp + 1);
            const myl_i32 dom = rescale32((myl_i32)g, pz[4], pz[1]);
            const myl_i64 akt = silu_nach(dom, lut, pz[0], pz[2], pz[1], pz[3]);
            ((myl_i16*)t.aus)[z] = klemmen16(rescale64(akt * (myl_i64)u, pz[3] + pz[5], pz[6]));
        }
        }
        return;
    }
    // ⚑ **Das Tor gleich nach dem Auf** (Merkbit 0x4000, 2026-12-25,
    // Stromweg beim Dekodieren): `myl_strom_tor` in derselben Fadengruppe.
    // Ihre Zeilen sind dafuer die Kanaele ch einer Gruppe von JB Kanaelen in
    // allen Stroemen (Platz rho: Strom rho / JB, Kanal rho % JB), nicht
    // aufeinander folgende Zeilen; jede Zeile rechnet wie sonst und landet
    // wie sonst in `aus`, dazu im gemeinsamen Speicher. Danach je Kanal die
    // Summe ueber die Stroeme wie `myl_strom_tor_rumpf`. Ein Start weniger je
    // Torblock. `hilf`: Tafel der Sigmoid, xn, Ziel (u64), dann h, stroeme,
    // u_frac, laenge, versatz, sig_ein, sig_aus, summe_frac, aus_frac (int32).
    const bool tor = (art_voll & 0x4000) != 0;
    __shared__ myl_i64 tor_g[2 * SAMMEL_Y * MV_BAHNEN / 8];
    const myl_u64* tor_p = (const myl_u64*)t.hilf;
    const myl_i32* tor_z = (const myl_i32*)(tor_p + 3);
    const int zeilen_gruppe = sammel_zeilen(art_voll, t.spalten);
    const int tor_jb = tor ? zeilen_gruppe / tor_z[1] : 1;
    for (int u = 0; u < je; u++) {
        const int rho = (u * SAMMEL_Y + r) * je_warp + gi;
        myl_i64 z = (myl_i64)(block - t.block0) * zeilen_gruppe + (myl_i64)rho;
        // Beim Tor liest die schreibende Bahn ihr xn vorab (es haengt nicht an
        // der Zeile), die Ladezeit laeuft neben der Zeile.
        myl_i32 tor_xn = 0;
        if (tor) {
            const myl_i64 ch = (myl_i64)(block - t.block0) * tor_jb + rho % tor_jb;
            z = ch < tor_z[0] ? (myl_i64)(rho / tor_jb) * tor_z[0] + ch : (myl_i64)t.zeilen;
            if (li == 0 && z < t.zeilen) {
                tor_xn = (myl_i32)((const myl_i16*)tor_p[1])[z];
            }
        }
        myl_i64 summe = 0;
        if (z < t.zeilen) {
            if (vorbereitet) {
                summe = mv4_vorbereitet(X0, X1, XS, (const myl_u8*)t.w, (const myl_u8*)t.hilf, z, t.spalten, li, L);
            } else if (t.art == 0) {
                summe = mv8_bahn((const myl_i8*)t.w, x, z, t.spalten, li, L);
            } else if (t.art == 1) {
                summe = mv3_bahn((const myl_u8*)t.w, (const myl_i16*)t.hilf, x, z, t.spalten, li, L);
            } else {
                summe = mv4_bahn((const myl_u8*)t.w, (const myl_u8*)t.hilf, x, z, t.spalten, li, L);
            }
        }
        // ⚑ Zusammengefuehrt im Warp (2026-12-13, vorher ueber den
        // gemeinsamen Speicher mit einer Schranke je Stufe): die L Bahnen
        // einer Zeile liegen beieinander, `weite < L` bleibt in der Zeile.
        // Ganze Summen, jede Reihenfolge gibt dieselbe Zahl.
        for (int weite = L / 2; weite > 0; weite /= 2) {
            summe += myl_tausch(summe, weite);
        }
        if (li == 0 && z < t.zeilen) {
            if (roh) {
                ((myl_i64*)t.aus)[z] = summe;
                ((myl_i64*)t.abstaende)[z] = summe;
            } else if (tor) {
                // Der Faktor dieser Zeile wie in `myl_strom_tor_rumpf`, gleich
                // mal xn; summiert wird danach je Kanal.
                const myl_i16 wert = klemmen(umskalieren(summe, (int)((const myl_i8*)t.abstaende)[z]));
                ((myl_i16*)t.aus)[z] = wert;
                const myl_i64 g = sigmoid_nach(rescale32((myl_i32)wert, tor_z[2], tor_z[5]), (const myl_i16*)tor_p[0],
                                               tor_z[3], tor_z[4], tor_z[6]);
                tor_g[rho] = g * (myl_i64)tor_xn;
            } else {
                sammel_schreiben(art_voll, t.hilf, summe, z, (const myl_i8*)t.abstaende, (myl_i16*)t.aus);
            }
        }
    }
    if (tor) {
        __syncthreads();
        const int f = r * MV_BAHNEN + bahn;
        const myl_i64 ch = (myl_i64)(block - t.block0) * tor_jb + f;
        if (f < tor_jb && ch < tor_z[0]) {
            // Ganze Summe in int64 wie in `myl_strom_tor_rumpf`: jede
            // Reihenfolge gibt dieselbe Zahl.
            myl_i64 s = 0;
            for (int st = 0; st < tor_z[1]; st++) {
                s += tor_g[st * tor_jb + f];
            }
            ((myl_i16*)tor_p[2])[ch] = klemmen16(rescale64(s, tor_z[7], tor_z[8]));
        }
        __syncthreads();
    }
}

MYL_KERN void myl_mv_sammel(const MylAuftrag* auftraege, int anzahl, int gesamt) {
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    sammel_gruppe(auftraege, anzahl, block, 0, 0);
}

// ⚑ **Der Sammelkern im Stapel** (gebuendelter Vorlauf, 2026-12-14): Wie
// `myl_mv_sammel`, aber je Auftrag eine Liste von Token, jedes mit eigener
// Eingabe und eigenem Ziel (`listen`: je Auftrag Anfang und Zahl in `xs` und
// `auss`). Die Fadengruppe (`blockIdx.x` wie dort) rechnet ihre Zeilen fuer
// die Token `blockIdx.y * je_gruppe` bis vor `(blockIdx.y + 1) * je_gruppe`
// nacheinander, mit genau dem Rumpf des Sammelkerns; die Zeilen kommen beim
// ersten Token aus dem Speicher und danach aus dem Zwischenspeicher. Jede
// Zahl ist dieselbe wie bei einem Start je Token. Teilsummen (0x100): das
// zweite Ziel rueckt mit dem eigenen (`sammel_gruppe`).
MYL_KERN void myl_mv_stapel(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                            const myl_u64* auss, int anzahl, int gesamt, int je_gruppe) {
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    const int a = auftrag_suchen(auftraege, anzahl, block);
    const int anfang = listen[2 * a];
    const int n = listen[2 * a + 1];
    const int t0 = (int)blockIdx.y * je_gruppe;
    const int t1 = n < t0 + je_gruppe ? n : t0 + je_gruppe;
    for (int i = t0; i < t1; i++) {
        sammel_gruppe(auftraege, anzahl, block, xs[anfang + i], auss[anfang + i]);
        // Der gemeinsame Speicher der Eingaben gehoert danach dem naechsten.
        __syncthreads();
    }
}

// ⚑ **Vier Produkte in einem Befehl** (`dp4a`, NVIDIA ab sm_61): die Summe
// der vier Produkte der Bytes von `a` und `b` (beide mit Vorzeichen) plus
// `c`, exakt in int32. Ohne den Befehl (AMD, aeltere Karten, der Nachbau)
// dieselbe Summe von Hand.
MYL_GERAET myl_i32 myl_dp4a(unsigned int a, unsigned int b, myl_i32 c) {
#if defined(__CUDACC_RTC__) && defined(__CUDA_ARCH__) && __CUDA_ARCH__ >= 610
    return __dp4a((int)a, (int)b, c);
#else
    for (int k = 0; k < 4; k++) {
        c += mv_i8(a, k) * mv_i8(b, k);
    }
    return c;
#endif
}

// ⚑ **Ganzzahlige Matrixmultiplikation auf den Tensor Cores** (2026-12-14,
// auf Wunsch des Projektinhabers): `mma.sync m16n8k32` mit int8 mal int8 und
// Summen in int32, also exakt und in jeder Reihenfolge dieselbe ganze Zahl,
// solange keine Summe ueberlaeuft (die Aufrufer halten die Grenzen ein).
// Der Determinismus-Vertrag schloss Tensor Cores aus, weil sie in Gleitkomma
// die Reihenfolge der Additionen offen lassen; ganzzahlig gibt es diese
// Freiheit nicht.
//
// Lage der Fragmente (PTX, m16n8k32, .s8): Bahn l, Gruppe g = l / 4, t = l % 4.
// A (16 x 32, Zeilen): a[0] Zeile g, Spalten 4t..4t+3; a[1] Zeile g + 8,
// dieselben Spalten; a[2] Zeile g, Spalten 16 + 4t..; a[3] Zeile g + 8, ebenso.
// B (32 x 8, Spalten): b[0] Spalte g, Zeilen 4t..4t+3; b[1] Spalte g, Zeilen
// 16 + 4t... C (16 x 8): c[0], c[1] Zeile g, Spalten 2t, 2t + 1; c[2], c[3]
// Zeile g + 8, ebenso. Ohne die Befehle (vor sm_80, AMD, der Nachbau) holt sich
// jede Bahn die Teile aus ihren Nachbarn und rechnet mit `myl_dp4a`, dieselben
// Zahlen; alle 32 Bahnen eines Warps rufen gemeinsam auf.
#if defined(__CUDACC_RTC__)
MYL_GERAET unsigned int myl_holen(unsigned int v, int bahn) {
    return __shfl_sync(0xffffffffu, v, bahn);
}
#elif defined(__HIPCC_RTC__)
MYL_GERAET unsigned int myl_holen(unsigned int v, int bahn) {
    return (unsigned int)__shfl((int)v, bahn);
}
#endif

MYL_GERAET void myl_mma_s8(myl_i32* c, const unsigned int* a, const unsigned int* b) {
#if defined(__CUDACC_RTC__) && defined(__CUDA_ARCH__) && __CUDA_ARCH__ >= 800
    asm volatile(
        "mma.sync.aligned.m16n8k32.row.col.s32.s8.s8.s32 {%0, %1, %2, %3}, {%4, %5, %6, %7}, {%8, %9}, "
        "{%0, %1, %2, %3};\n"
        : "+r"(c[0]), "+r"(c[1]), "+r"(c[2]), "+r"(c[3])
        : "r"(a[0]), "r"(a[1]), "r"(a[2]), "r"(a[3]), "r"(b[0]), "r"(b[1]));
#else
    const int l = (int)((threadIdx.x + blockDim.x * threadIdx.y) % 32);
    const int g = l / 4;
    const int t = l % 4;
    for (int tt = 0; tt < 4; tt++) {
        const unsigned int a0 = myl_holen(a[0], g * 4 + tt);
        const unsigned int a1 = myl_holen(a[1], g * 4 + tt);
        const unsigned int a2 = myl_holen(a[2], g * 4 + tt);
        const unsigned int a3 = myl_holen(a[3], g * 4 + tt);
        const unsigned int b00 = myl_holen(b[0], (2 * t) * 4 + tt);
        const unsigned int b10 = myl_holen(b[1], (2 * t) * 4 + tt);
        const unsigned int b01 = myl_holen(b[0], (2 * t + 1) * 4 + tt);
        const unsigned int b11 = myl_holen(b[1], (2 * t + 1) * 4 + tt);
        c[0] = myl_dp4a(a2, b10, myl_dp4a(a0, b00, c[0]));
        c[1] = myl_dp4a(a2, b11, myl_dp4a(a0, b01, c[1]));
        c[2] = myl_dp4a(a3, b10, myl_dp4a(a1, b00, c[2]));
        c[3] = myl_dp4a(a3, b11, myl_dp4a(a1, b01, c[3]));
    }
#endif
}

// ⚑ **Dieselben Bausteine mit vorzeichenlosen Bytes** (2026-12-14): `AU`
// (`BU`): die Bytes von A (B) ohne Vorzeichen, 0 bis 255. PTX kennt alle vier
// Arten (`dp4a.u32.s32` usw., `mma ... .u8.s8` usw.); ohne die Befehle
// dieselbe Summe von Hand.
template <bool AU, bool BU>
MYL_GERAET myl_i32 myl_dp4a_vz(unsigned int a, unsigned int b, myl_i32 c) {
#if defined(__CUDACC_RTC__) && defined(__CUDA_ARCH__) && __CUDA_ARCH__ >= 610
    myl_i32 r;
    if constexpr (!AU && !BU) {
        r = __dp4a((int)a, (int)b, c);
    } else if constexpr (AU && BU) {
        asm("dp4a.u32.u32 %0, %1, %2, %3;" : "=r"(r) : "r"(a), "r"(b), "r"(c));
    } else if constexpr (AU) {
        asm("dp4a.u32.s32 %0, %1, %2, %3;" : "=r"(r) : "r"(a), "r"(b), "r"(c));
    } else {
        asm("dp4a.s32.u32 %0, %1, %2, %3;" : "=r"(r) : "r"(a), "r"(b), "r"(c));
    }
    return r;
#else
    for (int k = 0; k < 4; k++) {
        const myl_i32 x = AU ? (myl_i32)((a >> (8 * k)) & 0xffu) : mv_i8(a, k);
        const myl_i32 y = BU ? (myl_i32)((b >> (8 * k)) & 0xffu) : mv_i8(b, k);
        c += x * y;
    }
    return c;
#endif
}

#define MYL_MMA_ASM(TA, TB)                                                                                   \
    asm volatile("mma.sync.aligned.m16n8k32.row.col.s32." TA "." TB ".s32 {%0, %1, %2, %3}, {%4, %5, %6, %7}, " \
                 "{%8, %9}, {%0, %1, %2, %3};\n"                                                              \
                 : "+r"(c[0]), "+r"(c[1]), "+r"(c[2]), "+r"(c[3])                                             \
                 : "r"(a[0]), "r"(a[1]), "r"(a[2]), "r"(a[3]), "r"(b[0]), "r"(b[1]))

template <bool AU, bool BU>
MYL_GERAET void myl_mma_vz(myl_i32* c, const unsigned int* a, const unsigned int* b) {
#if defined(__CUDACC_RTC__) && defined(__CUDA_ARCH__) && __CUDA_ARCH__ >= 800
    if constexpr (!AU && !BU) {
        MYL_MMA_ASM("s8", "s8");
    } else if constexpr (AU && BU) {
        MYL_MMA_ASM("u8", "u8");
    } else if constexpr (AU) {
        MYL_MMA_ASM("u8", "s8");
    } else {
        MYL_MMA_ASM("s8", "u8");
    }
#else
    const int l = (int)((threadIdx.x + blockDim.x * threadIdx.y) % 32);
    const int g = l / 4;
    const int t = l % 4;
    for (int tt = 0; tt < 4; tt++) {
        const unsigned int a0 = myl_holen(a[0], g * 4 + tt);
        const unsigned int a1 = myl_holen(a[1], g * 4 + tt);
        const unsigned int a2 = myl_holen(a[2], g * 4 + tt);
        const unsigned int a3 = myl_holen(a[3], g * 4 + tt);
        const unsigned int b00 = myl_holen(b[0], (2 * t) * 4 + tt);
        const unsigned int b10 = myl_holen(b[1], (2 * t) * 4 + tt);
        const unsigned int b01 = myl_holen(b[0], (2 * t + 1) * 4 + tt);
        const unsigned int b11 = myl_holen(b[1], (2 * t + 1) * 4 + tt);
        c[0] = myl_dp4a_vz<AU, BU>(a2, b10, myl_dp4a_vz<AU, BU>(a0, b00, c[0]));
        c[1] = myl_dp4a_vz<AU, BU>(a2, b11, myl_dp4a_vz<AU, BU>(a0, b01, c[1]));
        c[2] = myl_dp4a_vz<AU, BU>(a3, b10, myl_dp4a_vz<AU, BU>(a1, b00, c[2]));
        c[3] = myl_dp4a_vz<AU, BU>(a3, b11, myl_dp4a_vz<AU, BU>(a1, b01, c[3]));
    }
#endif
}

// Hat irgendeine Bahn des Warps `x`? (Alle Faeden rufen gemeinsam auf.)
#if defined(__CUDACC_RTC__)
MYL_GERAET bool myl_irgendein(bool x) {
    return __any_sync(0xffffffffu, x) != 0;
}
#elif defined(__HIPCC_RTC__)
MYL_GERAET bool myl_irgendein(bool x) {
    return __any(x) != 0;
}
#endif
// Im Nachbau ueber den ganzen Block (`nachbau.hpp`): dort laufen Tausch und
// der Ersatz der Tensor Cores ueber Schranken des Blocks, also muessen alle
// Warps gleich entscheiden. Fuer `myl_tc_pv` gleich exakt (eine Nullkachel
// traegt so oder so 0 bei).

// Probe des Bausteins: C (m x n, int32) = A (m x k, int8, Zeilen) mal B
// (k x n, int8, je Spalte die k Werte hintereinander); je Warp eine Kachel
// 16 x 8, m, n, k Vielfache von 16, 8 und 32. Gitter (n / 8, m / 16), 32 Faeden.
// `art`: Bit 0 die Bytes von A ohne Vorzeichen, Bit 1 die von B.
MYL_KERN void myl_mma_probe(const myl_i8* A, const myl_i8* B, myl_i32* C, int m, int n, int k, int art) {
    (void)m;
    const int l = (int)threadIdx.x;
    const int g = l / 4;
    const int t = l % 4;
    const int z0 = (int)blockIdx.y * 16;
    const int s0 = (int)blockIdx.x * 8;
    myl_i32 c[4] = {0, 0, 0, 0};
    for (int k0 = 0; k0 < k; k0 += 32) {
        unsigned int a[4];
        unsigned int b[2];
        a[0] = mv_wort((const myl_u8*)(A + (myl_i64)(z0 + g) * k + k0 + 4 * t));
        a[1] = mv_wort((const myl_u8*)(A + (myl_i64)(z0 + g + 8) * k + k0 + 4 * t));
        a[2] = mv_wort((const myl_u8*)(A + (myl_i64)(z0 + g) * k + k0 + 16 + 4 * t));
        a[3] = mv_wort((const myl_u8*)(A + (myl_i64)(z0 + g + 8) * k + k0 + 16 + 4 * t));
        b[0] = mv_wort((const myl_u8*)(B + (myl_i64)(s0 + g) * k + k0 + 4 * t));
        b[1] = mv_wort((const myl_u8*)(B + (myl_i64)(s0 + g) * k + k0 + 16 + 4 * t));
        if (art == 0) {
            myl_mma_s8(c, a, b);
        } else if (art == 1) {
            myl_mma_vz<true, false>(c, a, b);
        } else if (art == 2) {
            myl_mma_vz<false, true>(c, a, b);
        } else {
            myl_mma_vz<true, true>(c, a, b);
        }
    }
    C[(myl_i64)(z0 + g) * n + s0 + 2 * t] = c[0];
    C[(myl_i64)(z0 + g) * n + s0 + 2 * t + 1] = c[1];
    C[(myl_i64)(z0 + g + 8) * n + s0 + 2 * t] = c[2];
    C[(myl_i64)(z0 + g + 8) * n + s0 + 2 * t + 1] = c[3];
}

// Vier int16 als zwei Woerter aus Bytes mit Vorzeichen: `hoch` die oberen
// Bytes (x >> 8), `tief` die unteren minus 128. Dann ist
// x = 256 * hoch + tief + 128, und fuer Bytes w mit Vorzeichen
// sum w * x = 256 * dp4a(w, hoch) + dp4a(w, tief) + 128 * sum w, dieselbe
// ganze Zahl (|sum w * x| < 2^31, siehe die Aufrufer).
MYL_GERAET void zerlegen4(const myl_i32* x, unsigned int* hoch, unsigned int* tief) {
    unsigned int h = 0;
    unsigned int t = 0;
    for (int k = 0; k < 4; k++) {
        h |= ((unsigned int)(x[k] >> 8) & 255u) << (8 * k);
        t |= ((unsigned int)((x[k] & 255) - 128) & 255u) << (8 * k);
    }
    *hoch = h;
    *tief = t;
}

// Der Auftrag der Fadengruppe `block` (wie in `sammel_gruppe`).
MYL_GERAET int stapel_auftrag(const MylAuftrag* auftraege, int anzahl, int block) {
    const int a = auftrag_suchen(auftraege, anzahl, block);
    return a;
}

// Vorbereitete Eingabe eines Worts fuer ein Token: die Bytes zerlegt
// (`zerlegen4`); bei vier Bit x0 und x1 wie in `mv4_wort`, bei int8 nur die
// ersten beiden Felder.
struct MylStapelX {
    unsigned int h0;
    unsigned int t0;
    unsigned int h1;
    unsigned int t1;
};

// ⚑ **Der Kachelkern des Stapels** (`myl_mm_stapel`, 2026-12-14): je
// Fadengruppe `MM_ZEILEN` Zeilen eines Auftrags mal `MM_TOKEN` seiner Token
// (`blockIdx.y`), 128 Faeden zu je 4 Zeilen mal 2 Token. In Schritten von
// `MM_WORTE` Woertern (int8: 64 Spalten, vier Bit: genau eine Gruppe zu 128)
// kommen Gewichte und Eingaben in den gemeinsamen Speicher, die Eingaben
// zerlegt wie bei `myl_dp4a`.
//
// Dieselbe ganze Zahl je Zeile und Token wie `mv8_bahn` bzw.
// `mv4_vorbereitet`: int8 als 256 * sum dp4a(w, hoch) + sum dp4a(w, tief) +
// 128 * sum w (jedes Produkt unter 128 * 255 < 2^15, jede Teilsumme bei
// hoechstens 16384 Spalten also unter 2^29, in
// int64 zusammengesetzt); vier Bit je Gruppe, wo Schritt und Versatz fest
// sind: q * Schritt + (Summe der Eingaben) * Versatz, und q ist die Summe der
// `qx` der 16 Woerter (unter 2^27). Danach umskaliert und gekappt wie dort,
// ein Paar mit `silu_produkt` wie in `sammel_gruppe`. Voraussetzungen
// (prueft der Aufrufer): int8 mit durch vier teilbaren und hoechstens 16384
// Spalten, vier Bit mit ganzen Gruppen; keine Teilsummen.
#define MM_ZEILEN 64
#define MM_TOKEN 16
#define MM_WORTE 16
#define MM_FAEDEN 128

// `MODUS`: 0 int8, 1 vier Bit, 2 vier Bit als Paar, 3 nach der Art des
// Auftrags (gemischte Tabellen). Je Fall ein eigener Kern, damit jeder nur die
// Register seines Falls braucht (Nsight Compute: mit allen drei 168 Register,
// drei Fadengruppen je Multiprozessor).
template <int MODUS>
MYL_GERAET void mm_stapel_rumpf(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                                const myl_u64* auss, int anzahl, int gesamt) {
    __shared__ unsigned int W0[MM_ZEILEN][MM_WORTE + 1];
    __shared__ unsigned int W1[MM_ZEILEN][MM_WORTE + 1];
    __shared__ MylStapelX X[MM_TOKEN][MM_WORTE];
    __shared__ myl_i32 XS[MM_TOKEN][MM_WORTE];
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    const int a = stapel_auftrag(auftraege, anzahl, block);
    const int anfang = listen[2 * a];
    const int n = listen[2 * a + 1];
    const int tok0 = (int)blockIdx.y * MM_TOKEN;
    if (tok0 >= n) {
        return;
    }
    MylAuftrag t = auftraege[a];
    const bool paar = MODUS == 3 ? (t.art & 0x400) != 0 : MODUS == 2;
    t.art &= 0xff;
    const MylAuftrag t2 = paar ? auftraege[a + 1] : t;
    const bool vier = MODUS == 3 ? t.art == 2 : MODUS >= 1;
    const int bytes_zeile = vier ? t.spalten / 2 : t.spalten;
    const int worte = bytes_zeile / 4;
    const myl_i64 zeile0 = (myl_i64)(block - t.block0) * MM_ZEILEN;
    const int f = (int)threadIdx.x;
    const int ri = f % 16;
    const int tc = f / 16;
    const unsigned int eins = 0x01010101u;
    myl_i64 s0[4][2];
    myl_i64 s1[4][2];
    myl_i32 h0[4][2];
    myl_i32 l0[4][2];
    myl_i32 h1[4][2];
    myl_i32 l1[4][2];
    myl_i32 su0[4];
    myl_i32 su1[4];
    MYL_ABROLLEN
    for (int j = 0; j < 4; j++) {
        su0[j] = 0;
        su1[j] = 0;
        MYL_ABROLLEN
        for (int c = 0; c < 2; c++) {
            s0[j][c] = 0;
            s1[j][c] = 0;
            h0[j][c] = 0;
            l0[j][c] = 0;
            h1[j][c] = 0;
            l1[j][c] = 0;
        }
    }
    // ⚑ Doppelt gepuffert ueber Register (2026-12-14): Die Gewichte und
    // Eingaben des naechsten Schritts werden geladen, bevor der laufende
    // rechnet; vorher wartete jeder Schritt auf seine Ladevorgaenge. Je Faden
    // `MM_ZEILEN * MM_WORTE / MM_FAEDEN` Woerter, `MM_TOKEN * MM_WORTE /
    // MM_FAEDEN` Eingaben.
    unsigned int rw0[MM_ZEILEN * MM_WORTE / MM_FAEDEN];
    unsigned int rw1[MM_ZEILEN * MM_WORTE / MM_FAEDEN];
    myl_i32 rx0[MM_TOKEN * MM_WORTE / MM_FAEDEN][4];
    myl_i32 rx1[MM_TOKEN * MM_WORTE / MM_FAEDEN][4];
    bool rda[MM_TOKEN * MM_WORTE / MM_FAEDEN];
    auto laden = [&](int k0) {
        MYL_ABROLLEN
        for (int m = 0; m < MM_ZEILEN * MM_WORTE / MM_FAEDEN; m++) {
            const int q = f + m * MM_FAEDEN;
            const myl_i64 z = zeile0 + q / MM_WORTE;
            const int k = k0 + q % MM_WORTE;
            const bool da = z < t.zeilen && k < worte;
            rw0[m] = da ? mv_wort((const myl_u8*)t.w + z * bytes_zeile + 4 * k) : 0u;
            rw1[m] = (da && paar) ? mv_wort((const myl_u8*)t2.w + z * bytes_zeile + 4 * k) : 0u;
        }
        MYL_ABROLLEN
        for (int m = 0; m < MM_TOKEN * MM_WORTE / MM_FAEDEN; m++) {
            const int q = f + m * MM_FAEDEN;
            const int u = q / MM_WORTE;
            const int k = k0 + q % MM_WORTE;
            rda[m] = tok0 + u < n && k < worte;
            if (rda[m]) {
                const myl_i16* x = (const myl_i16*)xs[anfang + tok0 + u];
                if (vier) {
                    const int g = k / (GRUPPE / 8);
                    const int p = (k % (GRUPPE / 8)) * 4;
                    const int basis = g * GRUPPE + (p / 16) * 32 + (p % 16);
                    mv_x4(x, basis, rx0[m]);
                    mv_x4(x, basis + 16, rx1[m]);
                } else {
                    mv_x4(x, 4 * k, rx0[m]);
                }
            }
        }
    };
    auto ablegen = [&]() {
        MYL_ABROLLEN
        for (int m = 0; m < MM_ZEILEN * MM_WORTE / MM_FAEDEN; m++) {
            const int q = f + m * MM_FAEDEN;
            W0[q / MM_WORTE][q % MM_WORTE] = rw0[m];
            if (paar) {
                W1[q / MM_WORTE][q % MM_WORTE] = rw1[m];
            }
        }
        MYL_ABROLLEN
        for (int m = 0; m < MM_TOKEN * MM_WORTE / MM_FAEDEN; m++) {
            const int q = f + m * MM_FAEDEN;
            MylStapelX v;
            v.h0 = 0;
            v.t0 = 0;
            v.h1 = 0;
            v.t1 = 0;
            myl_i32 summe = 0;
            if (rda[m]) {
                if (vier) {
                    zerlegen4(rx1[m], &v.h1, &v.t1);
                    summe = rx0[m][0] + rx0[m][1] + rx0[m][2] + rx0[m][3] + rx1[m][0] + rx1[m][1] + rx1[m][2] +
                            rx1[m][3];
                }
                zerlegen4(rx0[m], &v.h0, &v.t0);
            }
            X[q / MM_WORTE][q % MM_WORTE] = v;
            XS[q / MM_WORTE][q % MM_WORTE] = summe;
        }
    };
    laden(0);
    for (int k0 = 0; k0 < worte; k0 += MM_WORTE) {
        ablegen();
        __syncthreads();
        if (k0 + MM_WORTE < worte) {
            laden(k0 + MM_WORTE);
        }
        for (int kw = 0; kw < MM_WORTE; kw++) {
            MYL_ABROLLEN
            for (int j = 0; j < 4; j++) {
                const unsigned int w = W0[ri * 4 + j][kw];
                const unsigned int lo = vier ? (w & 0x0f0f0f0fu) : w;
                const unsigned int hi = (w >> 4) & 0x0f0f0f0fu;
                unsigned int lo2 = 0;
                unsigned int hi2 = 0;
                if (paar) {
                    const unsigned int w2 = W1[ri * 4 + j][kw];
                    lo2 = w2 & 0x0f0f0f0fu;
                    hi2 = (w2 >> 4) & 0x0f0f0f0fu;
                }
                if (vier) {
                    su0[j] = myl_dp4a(lo, eins, myl_dp4a(hi, eins, su0[j]));
                    if (paar) {
                        su1[j] = myl_dp4a(lo2, eins, myl_dp4a(hi2, eins, su1[j]));
                    }
                } else {
                    su0[j] = myl_dp4a(lo, eins, su0[j]);
                }
                MYL_ABROLLEN
                for (int c = 0; c < 2; c++) {
                    const MylStapelX v = X[tc * 2 + c][kw];
                    if (vier) {
                        h0[j][c] = myl_dp4a(lo, v.h0, myl_dp4a(hi, v.h1, h0[j][c]));
                        l0[j][c] = myl_dp4a(lo, v.t0, myl_dp4a(hi, v.t1, l0[j][c]));
                        if (paar) {
                            h1[j][c] = myl_dp4a(lo2, v.h0, myl_dp4a(hi2, v.h1, h1[j][c]));
                            l1[j][c] = myl_dp4a(lo2, v.t0, myl_dp4a(hi2, v.t1, l1[j][c]));
                        }
                    } else {
                        h0[j][c] = myl_dp4a(lo, v.h0, h0[j][c]);
                        l0[j][c] = myl_dp4a(lo, v.t0, l0[j][c]);
                    }
                }
            }
        }
        if (vier) {
            // Ende einer Gruppe: mit Schritt und Versatz der Zeile in int64.
            const int g = k0 / MM_WORTE;
            const int gruppen = t.spalten / GRUPPE;
            myl_i32 xg[2];
            MYL_ABROLLEN
            for (int c = 0; c < 2; c++) {
                xg[c] = 0;
                for (int kw = 0; kw < MM_WORTE; kw++) {
                    xg[c] += XS[tc * 2 + c][kw];
                }
            }
            MYL_ABROLLEN
            for (int j = 0; j < 4; j++) {
                const myl_i64 z = zeile0 + ri * 4 + j;
                myl_i32 schritt0 = 0;
                myl_i32 versatz0 = 0;
                myl_i32 schritt1 = 0;
                myl_i32 versatz1 = 0;
                if (z < t.zeilen) {
                    gitter_lesen((const myl_u8*)t.hilf + z * gruppen * 2, g, &schritt0, &versatz0);
                    if (paar) {
                        gitter_lesen((const myl_u8*)t2.hilf + z * gruppen * 2, g, &schritt1, &versatz1);
                    }
                }
                MYL_ABROLLEN
                for (int c = 0; c < 2; c++) {
                    const myl_i32 q0 = 256 * h0[j][c] + l0[j][c] + 128 * su0[j];
                    s0[j][c] += (myl_i64)q0 * schritt0 + (myl_i64)xg[c] * versatz0;
                    h0[j][c] = 0;
                    l0[j][c] = 0;
                    if (paar) {
                        const myl_i32 q1 = 256 * h1[j][c] + l1[j][c] + 128 * su1[j];
                        s1[j][c] += (myl_i64)q1 * schritt1 + (myl_i64)xg[c] * versatz1;
                        h1[j][c] = 0;
                        l1[j][c] = 0;
                    }
                }
                su0[j] = 0;
                su1[j] = 0;
            }
        }
        __syncthreads();
    }
    MYL_ABROLLEN
    for (int j = 0; j < 4; j++) {
        const myl_i64 z = zeile0 + ri * 4 + j;
        MYL_ABROLLEN
        for (int c = 0; c < 2; c++) {
            const int tok = tok0 + tc * 2 + c;
            if (z >= t.zeilen || tok >= n) {
                continue;
            }
            myl_i16* aus = (myl_i16*)auss[anfang + tok];
            if (!vier) {
                aus_schreiben(256 * (myl_i64)h0[j][c] + (myl_i64)l0[j][c] + 128 * (myl_i64)su0[j], z,
                              (const myl_i8*)t.abstaende, aus);
            } else if (paar) {
                const myl_i16 g = klemmen(umskalieren(s0[j][c], (int)((const myl_i8*)t.abstaende)[z]));
                const myl_i16 uu = klemmen(umskalieren(s1[j][c], (int)((const myl_i8*)t2.abstaende)[z]));
                const myl_u64* pp = (const myl_u64*)t2.aus;
                const myl_i16* lut = (const myl_i16*)pp[0];
                const myl_i32* pz = (const myl_i32*)(pp + 1);
                const myl_i32 dom = rescale32((myl_i32)g, pz[4], pz[1]);
                const myl_i64 akt = silu_nach(dom, lut, pz[0], pz[2], pz[1], pz[3]);
                aus[z] = klemmen16(rescale64(akt * (myl_i64)uu, pz[3] + pz[5], pz[6]));
            } else {
                aus_schreiben(s0[j][c], z, (const myl_i8*)t.abstaende, aus);
            }
        }
    }
}

MYL_KERN void myl_mm_stapel(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                            const myl_u64* auss, int anzahl, int gesamt) {
    mm_stapel_rumpf<3>(auftraege, listen, xs, auss, anzahl, gesamt);
}

MYL_KERN void myl_mm_stapel8(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                             const myl_u64* auss, int anzahl, int gesamt) {
    mm_stapel_rumpf<0>(auftraege, listen, xs, auss, anzahl, gesamt);
}

MYL_KERN void myl_mm_stapel4(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                             const myl_u64* auss, int anzahl, int gesamt) {
    mm_stapel_rumpf<1>(auftraege, listen, xs, auss, anzahl, gesamt);
}

MYL_KERN void myl_mm_stapel4p(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                              const myl_u64* auss, int anzahl, int gesamt) {
    mm_stapel_rumpf<2>(auftraege, listen, xs, auss, anzahl, gesamt);
}

// ── Ein Schritt der Zustandsschicht (Gated DeltaNet, 2026-12-13) ──────
//
// Wie `zustandsschicht::spalten_schritt` ueber alle Spalten und danach
// `ausgabe_skalieren`, fuer ein Token. Je Kopf eine Fadengruppe zu `wd`
// Faeden, je Spalte b ein Faden; jede Spalte ist bis auf die Skala des
// Kopfes unabhaengig. Der Zustand `werte` liegt dauerhaft auf der Karte,
// Kopf fuer Kopf `sd * wd` Werte in int64, Zeile fuer Zeile.
//
// Bitgleich: Zerfall `rshift_round(S * g, zerfall)` in 128 Bit (die CPU
// rechnet fuer 0 <= g <= 2^zerfall schmaler, dieselbe Zahl); beide
// Kontraktionen exakt in 128 Bit; die Umwandlungen nach int32 schneiden ab
// wie `as i32`; die Fortschreibung laeuft in int64 um wie in Rust (hier
// ueber `unsigned`, ein Ueberlauf mit Vorzeichen waere in C++ nicht
// festgelegt). Die Schiebungen kommen aus Rust (eine Quelle).
typedef __int128 myl_i128;
typedef unsigned __int128 myl_u128;

MYL_GERAET myl_i128 rr128(myl_i128 wert, int schieb) {
    if (schieb == 0) {
        return wert;
    }
    const myl_i128 maske = (((myl_i128)1) << schieb) - 1;
    const myl_i128 halb = ((myl_i128)1) << (schieb - 1);
    const myl_i128 quotient = wert >> schieb;
    const myl_i128 rest = wert & maske;
    return quotient + ((rest > halb || (rest == halb && (quotient & 1) != 0)) ? 1 : 0);
}

// Die Zahl der Bits von `v` (0 fuer 0).
MYL_GERAET int bits128(myl_u128 v) {
    const myl_u64 hoch = (myl_u64)(v >> 64);
    const myl_u64 tief = (myl_u64)v;
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    if (hoch != 0) {
        return 128 - __clzll((long long)hoch);
    }
    return tief != 0 ? 64 - __clzll((long long)tief) : 0;
#else
    if (hoch != 0) {
        return 128 - __builtin_clzll(hoch);
    }
    return tief != 0 ? 64 - __builtin_clzll(tief) : 0;
#endif
}

// ⚑ **Die Stufe der Wurzeltafel** (2026-12-17): das kleinste gerade q mit
// (m >> q) <= groesst, wie die Schleife `while ((m >> q) > groesst) q += 2`.
// Aus `m >> q <= groesst` folgt bits(m) - q <= bits(groesst), also beginnt
// die Suche bei der kleinsten geraden Zahl ab bits(m) - bits(groesst) (nie
// ueber der Antwort, die Bedingung waechst in q) und braucht hoechstens
// einen Schritt. Vorher bis zu rund 30 Schritte in 128 Bit, in jedem Faden:
// Der Normkern lag daran (ncu: rund 400 Befehle je Element).
MYL_GERAET int rms_stufe(myl_i128 m, myl_i128 groesst) {
    if (m <= groesst) {
        return 0;
    }
    int q = bits128((myl_u128)m) - bits128((myl_u128)groesst);
    q = q < 0 ? 0 : (q + 1) & ~1;
    while ((m >> q) > groesst) {
        q += 2;
    }
    return q;
}

// ⚑ **`rr128(a * b, schieb)` als int64 ohne 128-Bit-Rechnung** (2026-12-14):
// das Produkt aus dem oberen (`__mul64hi`) und dem unteren Wort; fuer
// 0 < schieb < 64 sind die Bits schieb..schieb+63 des Produkts die unteren 64
// Bit des abgerundeten Quotienten, der Rest liegt ganz im unteren Wort. Also
// dieselben unteren 64 Bit wie `(myl_i64)rr128((myl_i128)a * b, schieb)`,
// auch wenn der Quotient nicht in int64 passt. Sonst der allgemeine Weg.
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
MYL_GERAET myl_i64 myl_mal_hoch64(myl_i64 a, myl_i64 b) {
    return (myl_i64)__mul64hi((long long)a, (long long)b);
}
#else
MYL_GERAET myl_i64 myl_mal_hoch64(myl_i64 a, myl_i64 b) {
    return (myl_i64)(((myl_i128)a * (myl_i128)b) >> 64);
}
#endif

// Aufrunden (1) oder nicht (0) wie `rr128`, fuer 0 < schieb < 64: der Rest
// sind die unteren `schieb` Bit von `tief`, gerade/ungerade das unterste Bit
// des Quotienten. rest > halb oder (rest == halb und ungerade) genau dann,
// wenn rest + halb - 1 + ungerade den Bereich von `schieb` Bit verlaesst
// (die Summe bleibt unter 2^64).
MYL_GERAET myl_u64 rr_auf(myl_u64 tief, myl_u64 quotient, int schieb) {
    const myl_u64 rest = tief & ((1ull << schieb) - 1);
    return (rest + (1ull << (schieb - 1)) - 1 + (quotient & 1)) >> schieb;
}

MYL_GERAET myl_i64 rr_mal64(myl_i64 a, myl_i64 b, int schieb) {
    if (schieb <= 0 || schieb >= 64) {
        return (myl_i64)rr128((myl_i128)a * (myl_i128)b, schieb);
    }
    const myl_u64 tief = (myl_u64)a * (myl_u64)b;
    const myl_u64 hoch = (myl_u64)myl_mal_hoch64(a, b);
    const myl_u64 quotient = (hoch << (64 - schieb)) | (tief >> schieb);
    return (myl_i64)(quotient + rr_auf(tief, quotient, schieb));
}

// Ebenso fuer 0 <= g < 2^31 (der Zerfall des Zustandsschritts) mit zwei
// Produkten 32 mal 32 Bit: a = H 2^32 + L, a g = (H g) 2^32 + L g.
MYL_GERAET myl_i64 rr_mal_klein64(myl_i64 a, myl_i64 g, int schieb) {
    const myl_u64 lg = (myl_u64)(unsigned int)(myl_u64)a * (myl_u64)(unsigned int)g;
    const myl_i64 hg = (myl_i64)(myl_i32)(a >> 32) * (myl_i64)(myl_i32)g;
    const myl_u64 tief = lg + ((myl_u64)hg << 32);
    const myl_u64 hoch = (myl_u64)(hg >> 32) + (tief < lg ? 1ull : 0ull);
    const myl_u64 quotient = (hoch << (64 - schieb)) | (tief >> schieb);
    return (myl_i64)(quotient + rr_auf(tief, quotient, schieb));
}

// Ebenso fuer `rr128(hi * 2^32 + lo, schieb)` (die Summen in zwei Haelften
// des Zustandsschritts): erst die beiden Woerter der 128-Bit-Zahl, dann
// dieselbe Rundung; die unteren 64 Bit des Ergebnisses.
MYL_GERAET myl_i64 rr_haelften64(myl_i64 hi, myl_i64 lo, int schieb) {
    if (schieb <= 0 || schieb >= 64) {
        return (myl_i64)rr128((myl_i128)hi * ((myl_i128)1 << 32) + (myl_i128)lo, schieb);
    }
    const myl_u64 a = (myl_u64)hi << 32;
    const myl_u64 tief = a + (myl_u64)lo;
    const myl_u64 uebertrag = tief < a ? 1ull : 0ull;
    const myl_u64 hoch = (myl_u64)(hi >> 32) + (myl_u64)(lo >> 63) + uebertrag;
    const myl_u64 quotient = (hoch << (64 - schieb)) | (tief >> schieb);
    return (myl_i64)(quotient + rr_auf(tief, quotient, schieb));
}

// Die unteren 32 Bit als int32, wie `as i32` in Rust.
MYL_GERAET myl_i32 abschneiden32(myl_i128 wert) {
    const myl_i64 u = (myl_i64)(unsigned int)(myl_u64)(myl_u128)wert;
    return (myl_i32)(u > 2147483647LL ? u - 4294967296LL : u);
}

MYL_GERAET myl_i64 umlauf_plus(myl_i64 a, myl_i64 b) {
    const myl_u64 s = (myl_u64)a + (myl_u64)b;
    return s > (myl_u64)9223372036854775807ULL ? -(myl_i64)(~s) - 1 : (myl_i64)s;
}

MYL_GERAET myl_i64 umlauf_links(myl_i64 a, int schieb) {
    const myl_u64 s = (myl_u64)a << schieb;
    return s > (myl_u64)9223372036854775807ULL ? -(myl_i64)(~s) - 1 : (myl_i64)s;
}

// Schiebungen: `zerfall` (ZERFALL_FRAC), `kv_schieb` (ZUSTAND + NORM -
// INTERN), `intern_wert` (INTERN - WERT), `wert_frac`, `links` (ZUSTAND -
// NORM - INTERN), `max_schieb` (ZUSTAND + NORM). Kopf h liest q und k des
// Schluesselkopfs h / faecher. Ausgabe je Kopf `wd` Werte und seine Skala.
MYL_KERN void myl_zustand_schritt(myl_i64* werte, const myl_i16* q, const myl_i16* k, const myl_i16* v,
                                  const myl_i64* g, const myl_i16* beta, myl_i16* aus, myl_i32* fracs, int sd,
                                  int wd, int faecher, int zerfall, int kv_schieb, int intern_wert, int wert_frac,
                                  int links, int max_schieb) {
    // Faden (b, r): Spalte b, die Zeilen r, r + R, ... (R = blockDim.y; mit
    // R = 1 rechnet ein Faden die ganze Spalte). Die Teilsummen der Zeilen
    // gehen ueber den gemeinsamen Speicher; die Summe ist exakt, also gleich
    // in jeder Reihenfolge (2026-12-13, vier Zeilengruppen statt einer).
    __shared__ myl_u64 hoch[1024];
    __shared__ myl_u64 tief[1024];
    __shared__ myl_i32 delta[1024];
    __shared__ int schiebung_kopf;
    const int h = (int)blockIdx.x;
    const int b = (int)threadIdx.x;
    const int r = (int)threadIdx.y;
    const int R = (int)blockDim.y;
    const int f = r * wd + b;
    myl_i64* S = werte + (myl_i64)h * sd * wd;
    const int s_kopf = h / faecher;
    const myl_i16* qh = q + (myl_i64)s_kopf * sd;
    const myl_i16* kh = k + (myl_i64)s_kopf * sd;
    const myl_i64 gh = g[h];

    // 1. und 2.: verblassen, mit dem Schluessel lesen (Teilsumme).
    myl_i128 kv = 0;
    for (int a = r; a < sd; a += R) {
        const myl_i64 s = (myl_i64)rr128((myl_i128)S[(myl_i64)a * wd + b] * (myl_i128)gh, zerfall);
        S[(myl_i64)a * wd + b] = s;
        kv += (myl_i128)s * (myl_i128)kh[a];
    }
    hoch[f] = (myl_u64)((myl_u128)kv >> 64);
    tief[f] = (myl_u64)(myl_u128)kv;
    __syncthreads();
    // 3.: die Korrektur dieser Spalte, aus allen Teilsummen.
    if (r == 0) {
        myl_u128 summe = 0;
        for (int t = 0; t < R; t++) {
            summe += ((myl_u128)hoch[t * wd + b] << 64) | (myl_u128)tief[t * wd + b];
        }
        const myl_i32 kv_mem = abschneiden32(rr128((myl_i128)summe, kv_schieb));
        const myl_i64 v_intern = umlauf_links((myl_i64)v[(myl_i64)h * wd + b], intern_wert);
        const myl_i64 roh = v_intern - (myl_i64)kv_mem;
        delta[b] = abschneiden32(rr128((myl_i128)(roh * (myl_i64)beta[h]), wert_frac));
    }
    __syncthreads();
    const myl_i32 d = delta[b];
    // 4. und 5.: fortschreiben, mit der Abfrage lesen (Teilsumme).
    myl_i128 akku = 0;
    for (int a = r; a < sd; a += R) {
        myl_i64 s = S[(myl_i64)a * wd + b];
        if (kh[a] != 0) {
            s = umlauf_plus(s, umlauf_links((myl_i64)kh[a] * (myl_i64)d, links));
            S[(myl_i64)a * wd + b] = s;
        }
        akku += (myl_i128)s * (myl_i128)qh[a];
    }
    hoch[f] = (myl_u64)((myl_u128)akku >> 64);
    tief[f] = (myl_u64)(myl_u128)akku;
    __syncthreads();
    if (r == 0) {
        myl_u128 summe = 0;
        for (int t = 0; t < R; t++) {
            summe += ((myl_u128)hoch[t * wd + b] << 64) | (myl_u128)tief[t * wd + b];
        }
        akku = (myl_i128)summe;
    }
    __syncthreads();
    // Die Skala des Kopfes aus seinem groessten Betrag (`ausgabe_skalieren`).
    if (r == 0) {
        const myl_u128 betrag = akku < 0 ? (myl_u128)0 - (myl_u128)akku : (myl_u128)akku;
        hoch[b] = (myl_u64)(betrag >> 64);
        tief[b] = (myl_u64)betrag;
    }
    __syncthreads();
    if (b == 0 && r == 0) {
        myl_u128 groesst = 0;
        for (int j = 0; j < wd; j++) {
            const myl_u128 w = ((myl_u128)hoch[j] << 64) | (myl_u128)tief[j];
            if (w > groesst) {
                groesst = w;
            }
        }
        int bits = 0;
        for (myl_u128 w = groesst; w != 0; w >>= 1) {
            bits++;
        }
        int schieb = bits > 15 ? bits - 15 : 0;
        if (schieb > max_schieb) {
            schieb = max_schieb;
        }
        if (schieb < max_schieb && rr128((myl_i128)groesst, schieb) > (myl_i128)32767) {
            schieb += 1;
        }
        schiebung_kopf = schieb;
        fracs[h] = max_schieb - schieb;
    }
    __syncthreads();
    if (r == 0) {
        myl_i128 y = rr128(akku, schiebung_kopf);
        if (y < -32768) {
            y = -32768;
        }
        if (y > 32767) {
            y = 32767;
        }
        aus[(myl_i64)h * wd + b] = (myl_i16)y;
    }
}

// ── Der Kartenweg: die uebrigen Schritte einer Ebene (2026-12-13) ──────
//
// Je Kern genau eine Funktion der CPU, Bit fuer Bit; die Proben stehen in
// `kartenweg_proben.rs` (Selbstpruefung je Karte und C++-Nachbau).

// rshift_round und rescale wie in `fixed_point.rs`.
MYL_GERAET myl_i64 rr64(myl_i64 wert, int schieb) {
    if (schieb <= 0) {
        return wert;
    }
    const myl_i64 maske = ((myl_i64)1 << schieb) - 1;
    const myl_i64 halb = (myl_i64)1 << (schieb - 1);
    const myl_i64 quotient = wert >> schieb;
    const myl_i64 rest = wert & maske;
    return quotient + ((rest > halb || (rest == halb && (quotient & 1) != 0)) ? 1 : 0);
}

// `rescale_i64`: rechts gerundet oder links (in Rust mit Umlauf).
MYL_GERAET myl_i64 rescale64(myl_i64 wert, int ein, int aus) {
    const int s = ein - aus;
    return s >= 0 ? rr64(wert, s) : umlauf_links(wert, -s);
}

// `rescale` (int32): rechts gerundet oder links mit Umlauf in 32 Bit.
MYL_GERAET myl_i32 rescale32(myl_i32 wert, int ein, int aus) {
    const int s = ein - aus;
    if (s >= 0) {
        return (myl_i32)rr64((myl_i64)wert, s);
    }
    const unsigned int u = (unsigned int)wert << (-s);
    return (myl_i32)(u > 2147483647u ? (myl_i64)u - 4294967296LL : (myl_i64)u);
}

MYL_GERAET myl_i16 klemmen16(myl_i64 y) {
    return y < -32768 ? (myl_i16)-32768 : (y > 32767 ? (myl_i16)32767 : (myl_i16)y);
}

// `lut_lookup(x, lut, 0, versatz)` mit geklemmtem Index.
MYL_GERAET myl_i64 tafel(const myl_i16* lut, int laenge, int x, int versatz) {
    int i = x + versatz;
    i = i < 0 ? 0 : (i > laenge - 1 ? laenge - 1 : i);
    return (myl_i64)lut[i];
}

// `sigmoid_nachschlagen`.
MYL_GERAET myl_i64 sigmoid_nach(int x, const myl_i16* lut, int laenge, int versatz, int aus_frac) {
    const int oben = laenge - 1 - versatz;
    const int unten = -versatz;
    if (x > oben) {
        return (myl_i64)1 << aus_frac;
    }
    if (x < unten) {
        return 0;
    }
    return tafel(lut, laenge, (int)(myl_i16)x, versatz);
}

// `nachschlagen_identitaet_oben` (SiLU, GELU).
MYL_GERAET myl_i64 silu_nach(int x, const myl_i16* lut, int laenge, int versatz, int ein_frac, int aus_frac) {
    const int oben = laenge - 1 - versatz;
    const int unten = -versatz;
    if (x > oben) {
        return rescale64((myl_i64)x, ein_frac, aus_frac);
    }
    if (x < unten) {
        return 0;
    }
    return tafel(lut, laenge, (int)(myl_i16)x, versatz);
}

// Gemeinsame Summen einer Fadengruppe: int128 und Maximum ueber int32.
#define KW_FAEDEN 256
// Als Baum ueber den gemeinsamen Speicher; `blockDim.x` ist eine
// Zweierpotenz. Die Summe ist exakt (128 Bit mit Umlauf, wie die CPU sie
// nicht ueberschreitet), also gleich in jeder Reihenfolge.
MYL_GERAET myl_i128 summe128(myl_i128 wert, myl_u64* hoch, myl_u64* tief) {
    const int f = (int)threadIdx.x;
    myl_u128 u = (myl_u128)wert;
    hoch[f] = (myl_u64)(u >> 64);
    tief[f] = (myl_u64)u;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            u = (((myl_u128)hoch[f] << 64) | (myl_u128)tief[f]) +
                (((myl_u128)hoch[f + weite] << 64) | (myl_u128)tief[f + weite]);
            hoch[f] = (myl_u64)(u >> 64);
            tief[f] = (myl_u64)u;
        }
        __syncthreads();
    }
    const myl_u128 s = ((myl_u128)hoch[0] << 64) | (myl_u128)tief[0];
    __syncthreads();
    return (myl_i128)s;
}

MYL_GERAET int groesstes32(int wert, int* ablage) {
    const int f = (int)threadIdx.x;
    ablage[f] = wert;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite && ablage[f + weite] > ablage[f]) {
            ablage[f] = ablage[f + weite];
        }
        __syncthreads();
    }
    const int m = ablage[0];
    __syncthreads();
    return m;
}

// Der Rumpf von `rmsnorm_kern` fuer eine Zeile, von allen Faeden einer
// Fadengruppe (Zweierpotenz, hoechstens 1024): die Eingangsskala des Werts i
// bei sr[i * xs_elem] (int32 oder uint8).
#define KW_HOECHSTENS 1024
// ⚑ **Ein Durchgang** (2026-12-13): Jeder Faden haelt seine Werte (hoechstens
// RMS_JE) in Registern; groesste Skala und Quadratsumme gehen in **einer**
// Baumreduktion zusammen. Die Summe steht dabei auf der festen Skala RMS_R0:
// S' = sum w^2 * 4^(R0 - s), und S = S' >> 2(R0 - Bezug) ist exakt, denn jeder
// Summand ist durch 4^(R0 - Bezug) teilbar (Bezug >= s). Grenzen: w^2 < 2^30,
// 4^(R0 - s) <= 2^80, n <= 2^13 Werte, zusammen unter 2^127. Liegt eine Skala
// ueber RMS_R0 oder ist die Zeile laenger, rechnet der Weg darunter.
#define RMS_JE 8
#define RMS_R0 40
template <typename S, int J>
MYL_GERAET bool rmsnorm_schnell_je(const myl_i16* xr, const S* sr, int xs_elem, const myl_i8* gr, const myl_u8* gsr,
                                const myl_i16* lut, myl_i16* ar, int n, int lut_laenge, int lut_ein, int lut_aus,
                                int inv_n, int eps, int aus_frac, myl_u64* hoch, myl_u64* tief, int* ablage) {
    const int f = (int)threadIdx.x;
    const int nb = (int)blockDim.x;
    if (n > J * nb) {
        return false;
    }
    myl_i32 xv[J];
    int sv[J];
    int bezug = -2147483647;
    myl_u128 teil = 0;
    MYL_ABROLLEN
    for (int j = 0; j < J; j++) {
        const int i = f + j * nb;
        xv[j] = 0;
        sv[j] = 0;
        if (i < n) {
            xv[j] = (myl_i32)xr[i];
            sv[j] = (int)sr[(myl_i64)i * xs_elem];
            // Eine Skala unter null zaehlt wie eine ueber RMS_R0: Sie hebt das
            // Groesste ueber RMS_R0 und schickt die Zeile auf den Weg darunter.
            const int marke = sv[j] < 0 ? RMS_R0 + 1 : sv[j];
            bezug = marke > bezug ? marke : bezug;
            const myl_u64 q = (myl_u64)((myl_i64)xv[j] * (myl_i64)xv[j]);
            const int s_eng = sv[j] > RMS_R0 ? RMS_R0 : (sv[j] < 0 ? 0 : sv[j]);
            teil += (myl_u128)q << (2 * (RMS_R0 - s_eng));
        }
    }
    // Eine Reduktion: Summe (128 Bit) und groesste Skala.
    hoch[f] = (myl_u64)(teil >> 64);
    tief[f] = (myl_u64)teil;
    ablage[f] = bezug;
    __syncthreads();
    for (int weite = nb / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            const myl_u128 u = (((myl_u128)hoch[f] << 64) | (myl_u128)tief[f]) +
                               (((myl_u128)hoch[f + weite] << 64) | (myl_u128)tief[f + weite]);
            hoch[f] = (myl_u64)(u >> 64);
            tief[f] = (myl_u64)u;
            ablage[f] = ablage[f + weite] > ablage[f] ? ablage[f + weite] : ablage[f];
        }
        __syncthreads();
    }
    // ⚑ **Der skalare Schwanz einmal je Gruppe** (2026-12-17): Summe,
    // Kehrwert, Epsilon, Stufe und Tafel rechnet Faden 0 und legt Wert,
    // Basis und Art (0 normal, 1 Nullzeile, 2 Weg darunter) in freie Plaetze
    // der Felder; vorher rechnete jeder Warp sie in 128 Bit mit (der Kern war
    // an der Zahl der Befehle gebunden, ncu). Dieselben Zahlen.
    if (f == 0) {
        const myl_u128 summe = ((myl_u128)hoch[0] << 64) | (myl_u128)tief[0];
        const int b0 = ablage[0];
        int art = 0;
        myl_i64 wert = 0;
        int basis = 0;
        if (b0 > RMS_R0) {
            art = 2;
        } else {
            const myl_i128 akku = (myl_i128)(summe >> (2 * (RMS_R0 - b0)));
            if (akku == 0) {
                art = 1;
            } else {
                myl_i128 m = (akku * (myl_i128)inv_n) >> 20;
                if (eps != 0) {
                    m += ((myl_i128)eps << (2 * b0)) >> 40;
                }
                const myl_i128 groesst = (myl_i128)(lut_laenge - 1);
                const int q = rms_stufe(m, groesst);
                myl_i128 idx = rr128(m, q);
                idx = idx > groesst ? groesst : (idx < 0 ? 0 : idx);
                wert = (myl_i64)lut[(int)idx];
                basis = lut_aus + lut_ein / 2 + q / 2 - b0 - aus_frac;
            }
        }
        hoch[1] = (myl_u64)wert;
        ablage[1] = basis;
        ablage[2] = art;
    }
    __syncthreads();
    const int art = ablage[2];
    const myl_i64 wert = (myl_i64)hoch[1];
    const int basis = ablage[1];
    // Die Felder gehoeren danach dem naechsten Aufruf.
    __syncthreads();
    if (art == 2) {
        return false;
    }
    if (art == 1) {
        MYL_ABROLLEN
        for (int j = 0; j < J; j++) {
            const int i = f + j * nb;
            if (i < n) {
                ar[i] = 0;
            }
        }
        return true;
    }
    MYL_ABROLLEN
    for (int j = 0; j < J; j++) {
        const int i = f + j * nb;
        if (i < n) {
            const int schieb = basis + (int)gsr[i] + sv[j];
            const myl_i64 prod = (myl_i64)xv[j] * wert * (myl_i64)gr[i];
            myl_i64 y;
            if (schieb > 0 && schieb <= 62) {
                y = rr64(prod, schieb);
            } else if (schieb <= 0 && schieb > -25) {
                y = umlauf_links(prod, -schieb);
            } else {
                const myl_i128 v = schieb >= 0 ? rr128((myl_i128)prod, schieb) : ((myl_i128)prod << (-schieb));
                y = v < -32768 ? -32768 : (v > 32767 ? 32767 : (myl_i64)v);
            }
            ar[i] = klemmen16(y);
        }
    }
    return true;
}

// ⚑ **So viele Werte je Faden, wie die Zeile braucht** (2026-12-17): Die
// Schleifen ueber `J` sind abgerollt, und abgeschaltete Durchlaeufe laufen
// trotzdem durch. Mit 1024 Faeden und 2048 Werten (die Norm je Strom) waren
// 6 von 8 Durchlaeufen leer, und 82 % der Befehle des Kerns gerader Code
// (ncu). Dieselbe Rechnung, nur ohne die leeren Durchlaeufe.
template <typename S>
MYL_GERAET bool rmsnorm_schnell(const myl_i16* xr, const S* sr, int xs_elem, const myl_i8* gr, const myl_u8* gsr,
                                const myl_i16* lut, myl_i16* ar, int n, int lut_laenge, int lut_ein, int lut_aus,
                                int inv_n, int eps, int aus_frac, myl_u64* hoch, myl_u64* tief, int* ablage) {
    const int nb = (int)blockDim.x;
    if (n <= 2 * nb) {
        return rmsnorm_schnell_je<S, 2>(xr, sr, xs_elem, gr, gsr, lut, ar, n, lut_laenge, lut_ein, lut_aus, inv_n, eps,
                                        aus_frac, hoch, tief, ablage);
    }
    if (n <= 4 * nb) {
        return rmsnorm_schnell_je<S, 4>(xr, sr, xs_elem, gr, gsr, lut, ar, n, lut_laenge, lut_ein, lut_aus, inv_n, eps,
                                        aus_frac, hoch, tief, ablage);
    }
    return rmsnorm_schnell_je<S, RMS_JE>(xr, sr, xs_elem, gr, gsr, lut, ar, n, lut_laenge, lut_ein, lut_aus, inv_n,
                                         eps, aus_frac, hoch, tief, ablage);
}

template <typename S>
MYL_GERAET void rmsnorm_zeile(const myl_i16* xr, const S* sr, int xs_elem, const myl_i8* gr, const myl_u8* gsr,
                              const myl_i16* lut, myl_i16* ar, int n, int lut_laenge, int lut_ein, int lut_aus,
                              int inv_n, int eps, int aus_frac, myl_u64* hoch, myl_u64* tief, int* ablage) {
    if (rmsnorm_schnell(xr, sr, xs_elem, gr, gsr, lut, ar, n, lut_laenge, lut_ein, lut_aus, inv_n, eps, aus_frac, hoch,
                        tief, ablage)) {
        return;
    }
    const int f = (int)threadIdx.x;
    int bezug = -2147483647;
    for (int i = f; i < n; i += (int)blockDim.x) {
        const int s = (int)sr[(myl_i64)i * xs_elem];
        bezug = s > bezug ? s : bezug;
    }
    bezug = groesstes32(bezug, ablage);
    myl_i128 teil = 0;
    for (int i = f; i < n; i += (int)blockDim.x) {
        const myl_i64 w = (myl_i64)xr[i];
        teil += (myl_i128)(w * w) << (2 * (bezug - (int)sr[(myl_i64)i * xs_elem]));
    }
    const myl_i128 akku = summe128(teil, hoch, tief);
    if (akku == 0) {
        for (int i = f; i < n; i += (int)blockDim.x) {
            ar[i] = 0;
        }
        return;
    }
    myl_i128 m = (akku * (myl_i128)inv_n) >> 20;
    if (eps != 0) {
        m += ((myl_i128)eps << (2 * bezug)) >> 40;
    }
    const myl_i128 groesst = (myl_i128)(lut_laenge - 1);
    const int q = rms_stufe(m, groesst);
    myl_i128 idx = rr128(m, q);
    idx = idx > groesst ? groesst : (idx < 0 ? 0 : idx);
    const myl_i64 wert = (myl_i64)lut[(int)idx];
    const int norm_frac = lut_aus + lut_ein / 2 + q / 2;
    const int basis = norm_frac - bezug - aus_frac;
    for (int i = f; i < n; i += (int)blockDim.x) {
        const int schieb = basis + (int)gsr[i] + (int)sr[(myl_i64)i * xs_elem];
        const myl_i64 prod = (myl_i64)xr[i] * wert * (myl_i64)gr[i];
        myl_i128 y = schieb >= 0 ? rr128((myl_i128)prod, schieb) : ((myl_i128)prod << (-schieb));
        ar[i] = y < -32768 ? (myl_i16)-32768 : (y > 32767 ? (myl_i16)32767 : (myl_i16)y);
    }
}

// `rmsnorm_kern` fuer eine Zeile je Fadengruppe. Zeile r liest
// x[r * x_zeile + i], die Eingangsskala xs[r * xs_zeile + i * xs_elem]
// (int32), gamma und seine Schiebung bei [r * gamma_zeile + i], und schreibt
// aus[r * aus_zeile + i]. `inv_n` ist `inv_n_q20` (oder der Faktor der
// Einheitslaenge), `eps` ist `eps_q40` (null ohne).
MYL_GERAET void myl_rmsnorm_rumpf(const myl_i16* x, const myl_i32* xs, const myl_i8* gamma, const myl_u8* gs,
                          const myl_i16* lut, myl_i16* aus, int n, int x_zeile, int xs_zeile, int xs_elem,
                          int gamma_zeile, int aus_zeile, int lut_laenge, int lut_ein, int lut_aus, int inv_n,
                          int eps, int aus_frac) {
    __shared__ myl_u64 hoch[KW_HOECHSTENS];
    __shared__ myl_u64 tief[KW_HOECHSTENS];
    __shared__ int ablage[KW_HOECHSTENS];
    const int r = (int)blockIdx.x;
    rmsnorm_zeile(x + (myl_i64)r * x_zeile, xs + (myl_i64)r * xs_zeile, xs_elem, gamma + (myl_i64)r * gamma_zeile,
                  gs + (myl_i64)r * gamma_zeile, lut, aus + (myl_i64)r * aus_zeile, n, lut_laenge, lut_ein, lut_aus,
                  inv_n, eps, aus_frac, hoch, tief, ablage);
}

MYL_KERN void myl_rmsnorm(const myl_i16* x, const myl_i32* xs, const myl_i8* gamma, const myl_u8* gs,
                          const myl_i16* lut, myl_i16* aus, int n, int x_zeile, int xs_zeile, int xs_elem,
                          int gamma_zeile, int aus_zeile, int lut_laenge, int lut_ein, int lut_aus, int inv_n,
                          int eps, int aus_frac) {
    myl_rmsnorm_rumpf(x, xs, gamma, gs, lut, aus, n, x_zeile, xs_zeile, xs_elem, gamma_zeile, aus_zeile, lut_laenge,
                      lut_ein, lut_aus, inv_n, eps, aus_frac);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_rmsnorm_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_rmsnorm_rumpf((const myl_i16*)e[0], (const myl_i32*)e[1], (const myl_i8*)e[2], (const myl_u8*)e[3],
                      (const myl_i16*)e[4], (myl_i16*)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10],
                      (int)e[11], (int)e[12], (int)e[13], (int)e[14], (int)e[15], (int)e[16], (int)e[17]);
}

// Die Residualaddition: aus = klemmen(rescale(rescale(a, fa, facc) + b,
// facc, fo)), je Kanal mit eigenen Skalen (uint8).
MYL_KERN void myl_residual(const myl_i16* a, const myl_u8* fa, const myl_u8* facc, const myl_i16* b,
                           const myl_u8* fo, myl_i16* aus, int n) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    const myl_i64 h = rescale64((myl_i64)a[i], (int)fa[i], (int)facc[i]);
    aus[i] = klemmen16(rescale64(h + (myl_i64)b[i], (int)facc[i], (int)fo[i]));
}

// `silu_produkt` in Abschnitten zu `abschnitt` Werten, je Abschnitt eigene
// Skalen: skalen[3 * s] gate_out, [3 * s + 1] up_out, [3 * s + 2] down_in.
MYL_GERAET void myl_silu_produkt_rumpf(const myl_i16* g, const myl_i16* u, const myl_i32* skalen, const myl_i16* lut,
                               myl_i16* aus, int n, int abschnitt, int lut_laenge, int silu_ein, int versatz,
                               int silu_aus) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    const myl_i32* s = skalen + 3 * (i / abschnitt);
    const myl_i32 dom = rescale32((myl_i32)g[i], s[0], silu_ein);
    const myl_i64 akt = silu_nach(dom, lut, lut_laenge, versatz, silu_ein, silu_aus);
    aus[i] = klemmen16(rescale64(akt * (myl_i64)u[i], silu_aus + s[1], s[2]));
}

MYL_KERN void myl_silu_produkt(const myl_i16* g, const myl_i16* u, const myl_i32* skalen, const myl_i16* lut,
                               myl_i16* aus, int n, int abschnitt, int lut_laenge, int silu_ein, int versatz,
                               int silu_aus) {
    myl_silu_produkt_rumpf(g, u, skalen, lut, aus, n, abschnitt, lut_laenge, silu_ein, versatz, silu_aus);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_silu_produkt_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_silu_produkt_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i32*)e[2], (const myl_i16*)e[3],
                           (myl_i16*)e[4], (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10]);
}

// `tor_anwenden`: aus[i] = klemmen(rshift_round(a[i] * sigmoid(tor), aus_frac));
// das Tor des Werts i liegt bei tor[(i / d) * tor_zeile + i % d].
MYL_GERAET void myl_tor_rumpf(const myl_i16* a, const myl_i16* tor, const myl_i16* lut, myl_i16* aus, int n, int d,
                      int tor_zeile, int lut_laenge, int tor_frac, int versatz, int ein_frac, int aus_frac) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    const myl_i32 dom = rescale32((myl_i32)tor[(myl_i64)(i / d) * tor_zeile + i % d], tor_frac, ein_frac);
    const myl_i64 s = sigmoid_nach(dom, lut, lut_laenge, versatz, aus_frac);
    aus[i] = klemmen16(rr64((myl_i64)a[i] * s, aus_frac));
}

MYL_KERN void myl_tor(const myl_i16* a, const myl_i16* tor, const myl_i16* lut, myl_i16* aus, int n, int d,
                      int tor_zeile, int lut_laenge, int tor_frac, int versatz, int ein_frac, int aus_frac) {
    myl_tor_rumpf(a, tor, lut, aus, n, d, tor_zeile, lut_laenge, tor_frac, versatz, ein_frac, aus_frac);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_tor_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_tor_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i16*)e[2], (myl_i16*)e[3], (int)e[4],
                  (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10], (int)e[11]);
}

// `silu_zerlegt` wie in `integer_math.rs`.
MYL_GERAET myl_i64 silu_zerlegt_k(myl_i64 x, int x_frac, const myl_i16* lut, int laenge, int versatz, int sig_ein,
                                  int sig_aus, int aus_frac) {
    myl_i64 arg = rescale64(x, x_frac, sig_ein);
    arg = arg < -2147483648LL ? -2147483648LL : (arg > 2147483647LL ? 2147483647LL : arg);
    const myl_i64 s = sigmoid_nach((int)arg, lut, laenge, versatz, sig_aus);
    const int schieb = x_frac + sig_aus - aus_frac;
    const myl_i128 prod = (myl_i128)x * (myl_i128)s;
    myl_i128 wert = schieb >= 0 ? rr128(prod, schieb) : (prod << (-schieb));
    const myl_i128 lo = -(((myl_i128)1) << 63);
    const myl_i128 hi = (((myl_i128)1) << 63) - 1;
    wert = wert < lo ? lo : (wert > hi ? hi : wert);
    return (myl_i64)wert;
}

// ⚑ **Die Kerne der Bauart mit vier Stroemen** (2026-12-15, Stromweg). Jeder
// bildet eine Funktion aus `integer_llm_kernels::vierstrom` (bzw. den Teil des
// Torblocks, der sie aufruft) nach und ist an ihr gemessen
// (`kartenweg_proben.rs`).

// `silu(ab / S)` im Torblock: aus[i] = klemmen(silu_zerlegt(d[i], ein_frac) auf
// aus_frac).
MYL_GERAET void myl_strom_silu_rumpf(const myl_i16* d, const myl_i16* lut, myl_i16* aus, int n, int ein_frac, int laenge,
                             int versatz, int sig_ein, int sig_aus, int aus_frac) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    aus[i] = klemmen16(silu_zerlegt_k((myl_i64)d[i], ein_frac, lut, laenge, versatz, sig_ein, sig_aus, aus_frac));
}

MYL_KERN void myl_strom_silu(const myl_i16* d, const myl_i16* lut, myl_i16* aus, int n, int ein_frac, int laenge,
                             int versatz, int sig_ein, int sig_aus, int aus_frac) {
    myl_strom_silu_rumpf(d, lut, aus, n, ein_frac, laenge, versatz, sig_ein, sig_aus, aus_frac);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel` (gebuendelter
// Vorlauf im Stromweg, 2026-12-16).
MYL_KERN void myl_strom_silu_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_strom_silu_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (myl_i16*)e[2], (int)e[3], (int)e[4], (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9]);
}

// `vierstrom::tor_mischen`: je Kanal j die Summe ueber die Stroeme von
// `torfaktor(u[s h + j]) * xn[s h + j]` in int64, einmal von summe_frac auf
// aus_frac gerundet.
MYL_GERAET void myl_strom_tor_rumpf(const myl_i16* u, const myl_i16* xn, const myl_i16* lut, myl_i16* ein, int h, int stroeme,
                            int u_frac, int laenge, int versatz, int sig_ein, int sig_aus, int summe_frac,
                            int aus_frac) {
    const int j = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (j >= h) {
        return;
    }
    myl_i64 summe = 0;
    for (int s = 0; s < stroeme; s++) {
        const myl_i64 c = (myl_i64)s * h + j;
        const myl_i64 g = sigmoid_nach(rescale32((myl_i32)u[c], u_frac, sig_ein), lut, laenge, versatz, sig_aus);
        summe += g * (myl_i64)xn[c];
    }
    ein[j] = klemmen16(rescale64(summe, summe_frac, aus_frac));
}

MYL_KERN void myl_strom_tor(const myl_i16* u, const myl_i16* xn, const myl_i16* lut, myl_i16* ein, int h, int stroeme,
                            int u_frac, int laenge, int versatz, int sig_ein, int sig_aus, int summe_frac,
                            int aus_frac) {
    myl_strom_tor_rumpf(u, xn, lut, ein, h, stroeme, u_frac, laenge, versatz, sig_ein, sig_aus, summe_frac, aus_frac);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel` (gebuendelter
// Vorlauf im Stromweg, 2026-12-16).
MYL_KERN void myl_strom_tor_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_strom_tor_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i16*)e[2], (myl_i16*)e[3], (int)e[4], (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10], (int)e[11], (int)e[12]);
}

// `vierstrom::einspeisung_faktoren` und `vierstrom::einspeisen` in einem: die
// Faktoren t[s] = sigmoid(t_roh[s]) (gelesen auf sig_aus - 1), dann je Kanal c
// = s h + j beide Summanden exakt auf die feinste Skala gehoben, addiert und
// einmal auf ziel[c] gerundet. Die Linksschiebungen wie in Rust mit Umlauf.
MYL_GERAET void myl_strom_einspeisen_rumpf(const myl_i16* x, const myl_u8* x_fracs, const myl_i16* t_roh, const myl_i16* aus,
                                   const myl_u8* aus_fracs, const myl_u8* ziel, const myl_i16* lut, myl_i16* neu,
                                   int h, int stroeme, int t_roh_frac, int laenge, int versatz, int sig_ein,
                                   int sig_aus) {
    const int c = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (c >= h * stroeme) {
        return;
    }
    const int s = c / h;
    const int j = c - s * h;
    const myl_i64 t = sigmoid_nach(rescale32((myl_i32)t_roh[s], t_roh_frac, sig_ein), lut, laenge, versatz, sig_aus);
    const int a_frac = sig_aus - 1 + (int)aus_fracs[j];
    int f = (int)x_fracs[c];
    f = a_frac > f ? a_frac : f;
    f = (int)ziel[c] > f ? (int)ziel[c] : f;
    const myl_i64 a = (myl_i64)((myl_u64)(myl_i64)x[c] << (f - (int)x_fracs[c]));
    const myl_i64 b = (myl_i64)((myl_u64)(t * (myl_i64)aus[j]) << (f - a_frac));
    neu[c] = klemmen16(rescale64(a + b, f, (int)ziel[c]));
}

MYL_KERN void myl_strom_einspeisen(const myl_i16* x, const myl_u8* x_fracs, const myl_i16* t_roh, const myl_i16* aus,
                                   const myl_u8* aus_fracs, const myl_u8* ziel, const myl_i16* lut, myl_i16* neu,
                                   int h, int stroeme, int t_roh_frac, int laenge, int versatz, int sig_ein,
                                   int sig_aus) {
    myl_strom_einspeisen_rumpf(x, x_fracs, t_roh, aus, aus_fracs, ziel, lut, neu, h, stroeme, t_roh_frac, laenge, versatz, sig_ein, sig_aus);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel` (gebuendelter
// Vorlauf im Stromweg, 2026-12-16).
MYL_KERN void myl_strom_einspeisen_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_strom_einspeisen_rumpf((const myl_i16*)e[0], (const myl_u8*)e[1], (const myl_i16*)e[2], (const myl_i16*)e[3], (const myl_u8*)e[4], (const myl_u8*)e[5], (const myl_i16*)e[6], (myl_i16*)e[7], (int)e[8], (int)e[9], (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14]);
}

// ⚑ **Die N-Gramm-Ebene der Bauart mit vier Stroemen auf der Karte**
// (2026-12-17, Stromweg). Vorher rechnete die CPU die ganze Einbettung, und
// die Karte stand je Token rund 350 µs still. Die Tabellenzeilen (sie liegen
// im Arbeitsspeicher) bleiben auf der CPU; Projektionen und Normen rechnen
// Sammel- und Normkern, hier der Rest, Zahl fuer Zahl wie
// `IntegerModel::ngramm_addieren`.

// `isqrt_u128`: Newton ab einer Zweierpotenz ueber der Wurzel, dann die
// beiden Nachbarn pruefen; die ganzzahlige Wurzel (abgerundet).
MYL_GERAET myl_u128 ng_isqrt(myl_u128 n) {
    if (n < 2) {
        return n;
    }
    int bits = 0;
    for (myl_u128 t = n; t != 0; t >>= 1) {
        bits++;
    }
    myl_u128 x = (myl_u128)1 << ((bits + 1) / 2);
    for (;;) {
        const myl_u128 y = (x + n / x) / 2;
        if (y >= x) {
            break;
        }
        x = y;
    }
    while (x * x > n) {
        x--;
    }
    while ((x + 1) * (x + 1) <= n) {
        x++;
    }
    return x;
}

// `vierstrom::vorzeichenwurzel`: sign(g) * sqrt(|g| / sqrt(H)) auf aus_frac,
// mit `wurzel_q` (auf aus_frac + 16 Bit) mal c_q16, ein Shift um 32.
MYL_GERAET myl_i32 ng_vorzeichenwurzel(myl_i128 g, int g_frac, myl_i64 c_q16, int aus_frac) {
    const myl_u128 betrag = g < 0 ? (myl_u128)(-g) : (myl_u128)g;
    const int ziel = aus_frac + 16;
    int extra = 0;
    while (2 * (ziel + extra) < g_frac) {
        extra++;
    }
    const int e = 2 * (ziel + extra) - g_frac;
    const myl_u128 n = betrag << e;
    myl_u128 r = ng_isqrt(n);
    myl_i64 w;
    if (extra == 0) {
        const myl_u128 unten = n - r * r;
        const myl_u128 oben = (r + 1) * (r + 1) - n;
        w = (myl_i64)(oben < unten ? r + 1 : r);
    } else {
        w = rr64((myl_i64)r, extra);
    }
    myl_i128 p = rr128((myl_i128)w * (myl_i128)c_q16, 32);
    p = p < 0 ? 0 : (p > 2147483647 ? 2147483647 : p);
    return g < 0 ? -(myl_i32)p : (myl_i32)p;
}

// Das Tor je Strom (eine Fadengruppe je Strom `s`): g = sum kn * qn ueber
// den Strom (exakt in int64, jedes Produkt unter 2^30), dom =
// Vorzeichenwurzel auf sig_ein, sig = Sigmoid, dann
// gv[s h + j] = klemmen(rr(sig * v[j], sig_aus)). c_q16 passt in int32.
MYL_GERAET void ngramm_tor_rumpf(const myl_i16* kn, const myl_i16* qn, const myl_i16* v, const myl_i16* lut, myl_i16* gv,
                                 int h, int g_frac, int c_q16, int laenge, int versatz, int sig_ein, int sig_aus) {
    __shared__ myl_i64 teil[KW_HOECHSTENS];
    __shared__ myl_i64 sig_s;
    const int s = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    const myl_i16* k = kn + (myl_i64)s * h;
    const myl_i16* q = qn + (myl_i64)s * h;
    myl_i64 a = 0;
    for (int j = f; j < h; j += (int)blockDim.x) {
        a += (myl_i64)((myl_i32)k[j] * (myl_i32)q[j]);
    }
    teil[f] = a;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            teil[f] += teil[f + weite];
        }
        __syncthreads();
    }
    if (f == 0) {
        const myl_i32 dom = ng_vorzeichenwurzel((myl_i128)teil[0], g_frac, (myl_i64)c_q16, sig_ein);
        sig_s = sigmoid_nach(dom, lut, laenge, versatz, sig_aus);
    }
    __syncthreads();
    const myl_i64 sig = sig_s;
    for (int j = f; j < h; j += (int)blockDim.x) {
        gv[(myl_i64)s * h + j] = klemmen16(rr64(sig * (myl_i64)v[j], sig_aus));
    }
}

MYL_KERN void myl_ngramm_tor(const myl_i16* kn, const myl_i16* qn, const myl_i16* v, const myl_i16* lut, myl_i16* gv,
                             int h, int g_frac, int c_q16, int laenge, int versatz, int sig_ein, int sig_aus) {
    ngramm_tor_rumpf(kn, qn, v, lut, gv, h, g_frac, c_q16, laenge, versatz, sig_ein, sig_aus);
}

// Je Token (`blockIdx.z`) eine Zeile mit den Argumenten des Einzelstarts
// (gebuendelter Vorlauf).
MYL_KERN void myl_ngramm_tor_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    ngramm_tor_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i16*)e[2], (const myl_i16*)e[3],
                     (myl_i16*)e[4], (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10], (int)e[11]);
}

// Die Faltung mit Abstand und die Summe, je Kanal c ein Faden: Kernstelle k
// liest die Position t - (kern - 1 - k) abstand (die letzte das Token selbst,
// die frueheren aus `verlauf[p * c_n + c]`, p = 0 die aelteste, dieselbe Lage
// wie `Abstandsfaltung`); danach rueckt der Puffer des Kanals um eins, und
// `n[c]` kommt hinten hinein. Jeder Faden fasst nur seinen Kanal an.
// neu[c] = klemmen(rescale(X << .. + gv << .. + silu_zerlegt(gefaltet), f,
// ziel[c])) mit f = max(ein_frac[c], wert_frac, faltung_frac, ziel[c]).
MYL_GERAET void ngramm_faltung_kanal(int c, const myl_i16* n, const myl_i8* gewichte, const myl_u8* shifts,
                                     myl_i16* verlauf, const myl_i16* x, const myl_u8* ein_fracs, const myl_i16* gv,
                                     const myl_u8* ziel, const myl_i16* lut, myl_i16* neu, int c_n, int kern,
                                     int abstand, int n_frac, int faltung_frac, int wert_frac, int laenge, int versatz,
                                     int sig_ein, int sig_aus) {
    const int tiefe = (kern - 1) * abstand;
    myl_i64 acc = 0;
    for (int k = 0; k < kern; k++) {
        const int zurueck = (kern - 1 - k) * abstand;
        const myl_i16 wert = zurueck == 0 ? n[c] : verlauf[(myl_i64)(tiefe - zurueck) * c_n + c];
        acc += (myl_i64)gewichte[(myl_i64)c * kern + k] * (myl_i64)wert;
    }
    const myl_i64 gefaltet = rescale64(acc, n_frac + (int)shifts[c], faltung_frac);
    for (int p = 0; p + 1 < tiefe; p++) {
        verlauf[(myl_i64)p * c_n + c] = verlauf[(myl_i64)(p + 1) * c_n + c];
    }
    if (tiefe > 0) {
        verlauf[(myl_i64)(tiefe - 1) * c_n + c] = n[c];
    }
    int fz = (int)ein_fracs[c];
    fz = wert_frac > fz ? wert_frac : fz;
    fz = faltung_frac > fz ? faltung_frac : fz;
    fz = (int)ziel[c] > fz ? (int)ziel[c] : fz;
    const myl_i64 a = silu_zerlegt_k(gefaltet, faltung_frac, lut, laenge, versatz, sig_ein, sig_aus, fz);
    const myl_i64 summe = ((myl_i64)x[c] << (fz - (int)ein_fracs[c])) + ((myl_i64)gv[c] << (fz - wert_frac)) + a;
    neu[c] = klemmen16(rescale64(summe, fz, (int)ziel[c]));
}

MYL_KERN void myl_ngramm_faltung(const myl_i16* n, const myl_i8* gewichte, const myl_u8* shifts, myl_i16* verlauf,
                                 const myl_i16* x, const myl_u8* ein_fracs, const myl_i16* gv, const myl_u8* ziel,
                                 const myl_i16* lut, myl_i16* neu, int c_n, int kern, int abstand, int n_frac,
                                 int faltung_frac, int wert_frac, int laenge, int versatz, int sig_ein, int sig_aus) {
    const int c = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (c >= c_n) {
        return;
    }
    ngramm_faltung_kanal(c, n, gewichte, shifts, verlauf, x, ein_fracs, gv, ziel, lut, neu, c_n, kern, abstand, n_frac,
                         faltung_frac, wert_frac, laenge, versatz, sig_ein, sig_aus);
}

// ⚑ **Die Faltung fuer eine Folge von Token** (gebuendelter Vorlauf,
// 2026-12-17): je Kanal ein Faden, der die Token der Reihe nach rechnet (der
// Puffer seines Kanals rueckt dazwischen), Zeile t der Tafel die Argumente des
// Einzelstarts von Token t; dieselben Zahlen wie Start fuer Start.
MYL_KERN void myl_ngramm_faltung_folge(const myl_u64* tafel, int zeile, int token) {
    const int c = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    for (int t = 0; t < token; t++) {
        const myl_u64* e = tafel + (myl_i64)t * zeile;
        const int c_n = (int)e[10];
        if (c >= c_n) {
            return;
        }
        ngramm_faltung_kanal(c, (const myl_i16*)e[0], (const myl_i8*)e[1], (const myl_u8*)e[2], (myl_i16*)e[3],
                             (const myl_i16*)e[4], (const myl_u8*)e[5], (const myl_i16*)e[6], (const myl_u8*)e[7],
                             (const myl_i16*)e[8], (myl_i16*)e[9], c_n, (int)e[11], (int)e[12], (int)e[13],
                             (int)e[14], (int)e[15], (int)e[16], (int)e[17], (int)e[18], (int)e[19]);
    }
}

// Ein Schritt der Faltung je Kanal (`faltung::kanal_schritt`): Fenster mit
// drei Werten je Kanal auf der Karte, Gewichte vier je Kanal.
// Ein Kanal der Faltung: rechnet den Ausgang und schiebt das Fenster.
// Der Ausgang aus den drei Fensterwerten f0..f2 und der Eingabe xc.
MYL_GERAET myl_i16 faltung_rechnen(int c, const myl_i8* gewicht, const myl_u8* w_schieb, const myl_u8* aus_fracs,
                                   const myl_i16* lut, myl_i16 f0, myl_i16 f1, myl_i16 f2, myl_i16 xc, int ein_frac,
                                   int laenge, int versatz, int sig_ein, int sig_aus) {
    const myl_i8* w = gewicht + (myl_i64)c * 4;
    const myl_i64 akku = (myl_i64)w[0] * f0 + (myl_i64)w[1] * f1 + (myl_i64)w[2] * f2 + (myl_i64)w[3] * xc;
    const int x_frac = (int)w_schieb[c] + ein_frac;
    return klemmen16(silu_zerlegt_k(akku, x_frac, lut, laenge, versatz, sig_ein, sig_aus, (int)aus_fracs[c]));
}

MYL_GERAET myl_i16 faltung_kanal(int c, const myl_i8* gewicht, const myl_u8* w_schieb, const myl_u8* aus_fracs,
                                 const myl_i16* lut, myl_i16* fenster, const myl_i16* x, int ein_frac, int laenge,
                                 int versatz, int sig_ein, int sig_aus) {
    myl_i16* f = fenster + (myl_i64)c * 3;
    const myl_i16 y = faltung_rechnen(c, gewicht, w_schieb, aus_fracs, lut, f[0], f[1], f[2], x[c], ein_frac, laenge,
                                      versatz, sig_ein, sig_aus);
    f[0] = f[1];
    f[1] = f[2];
    f[2] = x[c];
    return y;
}

// ⚑ **Die Faltung eines Tokens t einer Folge ohne Schieben** (2026-12-14):
// das Fenster sind die Eingaben der Token t - 3 .. t - 1 (Feld 5 ihrer
// Zeilen in der Tafel `e - k zeile`), vor dem ersten Token die alten Werte
// des Fensters. Dieselben drei Werte, die das Schieben Token fuer Token
// haette; das Fenster selbst zieht danach `myl_fenster_nachziehen` nach.
MYL_GERAET myl_i16 fenster_wert(int c, const myl_i16* fenster, const myl_u64* e, int zeile, int t, int j) {
    const int s = t - 3 + j;
    return s >= 0 ? ((const myl_i16*)e[(myl_i64)(s - t) * zeile + 5])[c] : fenster[(myl_i64)c * 3 + t + j];
}

MYL_GERAET myl_i16 faltung_kanal_folge(int c, const myl_i8* gewicht, const myl_u8* w_schieb,
                                       const myl_u8* aus_fracs, const myl_i16* lut, const myl_i16* fenster,
                                       const myl_i16* x, int ein_frac, int laenge, int versatz, int sig_ein,
                                       int sig_aus, const myl_u64* e, int zeile, int t) {
    return faltung_rechnen(c, gewicht, w_schieb, aus_fracs, lut, fenster_wert(c, fenster, e, zeile, t, 0),
                           fenster_wert(c, fenster, e, zeile, t, 1), fenster_wert(c, fenster, e, zeile, t, 2), x[c],
                           ein_frac, laenge, versatz, sig_ein, sig_aus);
}

MYL_KERN void myl_faltung(const myl_i8* gewicht, const myl_u8* w_schieb, const myl_u8* aus_fracs, const myl_i16* lut,
                          myl_i16* fenster, const myl_i16* x, myl_i16* aus, int kanaele, int ein_frac, int laenge,
                          int versatz, int sig_ein, int sig_aus) {
    const int c = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (c >= kanaele) {
        return;
    }
    aus[c] = faltung_kanal(c, gewicht, w_schieb, aus_fracs, lut, fenster, x, ein_frac, laenge, versatz, sig_ein,
                           sig_aus);
}

// Die Tore eines Wertkopfes (`Zustandstore::werte`): beta und der Zerfall g.
// Die Tore des Wertkopfs h (`Zustandstore::werte`): beta und der Zerfall g.
MYL_GERAET void tore_kopf(int h, const myl_i16* b_roh, const myl_i16* a_roh, const myl_i16* sig_lut,
                          const myl_i32* softplus_rest, const myl_i32* zerfall_exp, const myl_i16* dt_bias,
                          const myl_u8* dt_s, const myl_i16* exp_a, const myl_u8* exp_s, myl_i16* beta, myl_i64* g,
                          int sig_laenge, int sig_versatz, int sig_ein, int sig_aus, int b_frac, int a_frac,
                          int sp_laenge, int sp_ein, int sp_aus, int zf_laenge, int zf_raster, int zf_aus,
                          int wert_frac) {
    const myl_i32 b_dom = rescale32((myl_i32)b_roh[h], b_frac, sig_ein);
    const myl_i64 s_b = sigmoid_nach(b_dom, sig_lut, sig_laenge, sig_versatz, sig_aus);
    beta[h] = klemmen16(rescale64(s_b, sig_aus, wert_frac));
    const myl_i32 a_dom = rescale32((myl_i32)a_roh[h], a_frac, sp_ein);
    const myl_i32 dt = rescale32((myl_i32)dt_bias[h], (int)dt_s[h], sp_ein);
    const myl_i32 x = (myl_i32)((unsigned int)a_dom + (unsigned int)dt);
    const myl_i64 betrag = x < 0 ? -(myl_i64)x : (myl_i64)x;
    const myl_i64 feiner = betrag < sp_laenge ? (myl_i64)softplus_rest[betrag] : 0;
    const myl_i64 sp = umlauf_links((myl_i64)(x > 0 ? x : 0), sp_aus - sp_ein) + feiner;
    const myl_i64 d = (myl_i64)rr128((myl_i128)exp_a[h] * (myl_i128)sp, (int)exp_s[h]);
    const int schieb = sp_aus - zf_raster;
    const myl_i64 grob = d >> schieb;
    if (grob >= zf_laenge) {
        g[h] = 0;
        return;
    }
    const myl_i64 e_grob = (myl_i64)zerfall_exp[grob];
    const myl_i64 fein = d - (grob << schieb);
    const myl_i64 eins = (myl_i64)1 << zf_aus;
    const myl_i64 x1 = rr64(fein, sp_aus - zf_aus);
    const myl_i64 x2 = (myl_i64)rr128((myl_i128)fein * (myl_i128)fein, 2 * sp_aus - zf_aus + 1);
    const myl_i64 reihe = eins - x1 + x2;
    g[h] = (myl_i64)rr128((myl_i128)e_grob * (myl_i128)reihe, zf_aus);
}

// Die Tore eines Wertkopfes (`Zustandstore::werte`): beta und der Zerfall g.
MYL_KERN void myl_zustand_vor(const myl_i16* b_roh, const myl_i16* a_roh, const myl_i16* sig_lut,
                              const myl_i32* softplus_rest, const myl_i32* zerfall_exp, const myl_i16* dt_bias,
                              const myl_u8* dt_s, const myl_i16* exp_a, const myl_u8* exp_s, myl_i16* beta,
                              myl_i64* g, int koepfe, int sig_laenge, int sig_versatz, int sig_ein, int sig_aus,
                              int b_frac, int a_frac, int sp_laenge, int sp_ein, int sp_aus, int zf_laenge,
                              int zf_raster, int zf_aus, int wert_frac) {
    const int h = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (h >= koepfe) {
        return;
    }
    tore_kopf(h, b_roh, a_roh, sig_lut, softplus_rest, zerfall_exp, dt_bias, dt_s, exp_a, exp_s, beta, g, sig_laenge,
              sig_versatz, sig_ein, sig_aus, b_frac, a_frac, sp_laenge, sp_ein, sp_aus, zf_laenge, zf_raster, zf_aus,
              wert_frac);
}

// Umskalieren je Wert auf `aus_frac`: Eingangsskala je Wert (`je_wert` 1)
// oder `ein_fest`; `breit` 1 wie `rescale_i64`, 0 wie `rescale` (int32).
MYL_GERAET void myl_umskalieren_rumpf(const myl_i16* x, const myl_u8* ein_frac, myl_i16* aus, int n, int je_wert,
                              int ein_fest, int aus_frac, int breit) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    const int ein = je_wert ? (int)ein_frac[i] : ein_fest;
    aus[i] = breit ? klemmen16(rescale64((myl_i64)x[i], ein, aus_frac))
                   : klemmen16((myl_i64)rescale32((myl_i32)x[i], ein, aus_frac));
}

MYL_KERN void myl_umskalieren(const myl_i16* x, const myl_u8* ein_frac, myl_i16* aus, int n, int je_wert,
                              int ein_fest, int aus_frac, int breit) {
    myl_umskalieren_rumpf(x, ein_frac, aus, n, je_wert, ein_fest, aus_frac, breit);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_umskalieren_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_umskalieren_rumpf((const myl_i16*)e[0], (const myl_u8*)e[1], (myl_i16*)e[2], (int)e[3], (int)e[4],
                          (int)e[5], (int)e[6], (int)e[7]);
}

// `exp_lut_lookup`.
MYL_GERAET myl_i32 exp_nach(myl_i32 x, const myl_i16* lut, int laenge, int schieb, myl_i32 eins) {
    if (x <= 0) {
        return eins;
    }
    const unsigned int idx = (unsigned int)x >> schieb;
    return idx >= (unsigned int)laenge ? 0 : (myl_i32)lut[idx];
}

MYL_GERAET myl_i32 plus32(myl_i32 a, myl_i32 b) {
    const unsigned int s = (unsigned int)a + (unsigned int)b;
    return (myl_i32)(s > 2147483647u ? (myl_i64)s - 4294967296LL : (myl_i64)s);
}

MYL_GERAET myl_i32 minus32(myl_i32 a, myl_i32 b) {
    const unsigned int s = (unsigned int)a - (unsigned int)b;
    return (myl_i32)(s > 2147483647u ? (myl_i64)s - 4294967296LL : (myl_i64)s);
}

MYL_GERAET myl_i32 mal32(myl_i32 a, myl_i32 b) {
    const unsigned int s = (unsigned int)a * (unsigned int)b;
    return (myl_i32)(s > 2147483647u ? (myl_i64)s - 4294967296LL : (myl_i64)s);
}

MYL_GERAET myl_i32 saett_minus32(myl_i32 a, myl_i32 b) {
    const myl_i64 d = (myl_i64)a - (myl_i64)b;
    return (myl_i32)(d > 2147483647LL ? 2147483647LL : (d < -2147483648LL ? -2147483648LL : d));
}

// `softmax_int` ueber n Werte, von einem Faden. `w` wird ueberschrieben.
MYL_GERAET void softmax_ein_faden(const myl_i32* z, myl_i32* w, int n, const myl_i16* lut, int laenge, int schieb,
                                  int frac) {
    const myl_i32 eins = (myl_i32)1 << frac;
    const myl_i32 lut_eins = laenge > 0 ? (myl_i32)lut[0] : 1;
    myl_i32 m = z[0];
    for (int i = 1; i < n; i++) {
        m = z[i] > m ? z[i] : m;
    }
    myl_i32 s = 0;
    for (int i = 0; i < n; i++) {
        w[i] = exp_nach(saett_minus32(m, z[i]), lut, laenge, schieb, lut_eins);
        s = plus32(s, w[i]);
    }
    if (s == 0) {
        const myl_i32 basis = eins / n;
        const myl_i32 rest = eins - basis * n;
        for (int i = 0; i < n; i++) {
            w[i] = basis + (i < rest ? 1 : 0);
        }
        return;
    }
    for (int i = 0; i < n; i++) {
        const myl_i32 num = mal32(w[i], eins);
        const myl_i32 q = num / s;
        const myl_i32 r = num % s;
        const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
        const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
        if (doppelt > nenner || (doppelt == nenner && (q & 1) != 0)) {
            w[i] = ((num > 0) == (s > 0)) ? q + 1 : q - 1;
        } else {
            w[i] = q;
        }
    }
}

// `route_top_k` fuer ein Token, von einem Faden: die k besten Logits (bei
// Gleichstand der kleinere Index), ihre Gewichte (mit `normieren` ueber die
// gewaehlten, mit Boden eins und Summenkorrektur; sonst ueber alle). Dazu die
// Auftraege der Experten: Fuer Platz j kopiert er aus den Vorlagen des
// gewaehlten Experten e (drei je Experte: gate, up, down) Gewichte, Hilfe,
// Abstaende, Masse und Art in runde1[2j], runde1[2j + 1] und runde2[j]; x, aus
// und block0 dieser Eintraege bleiben, wie die Laufzeit sie gelegt hat.
#define ROUTER_HOECHSTENS 1024
// Parallel (2026-12-13): Jeder Faden bestimmt fuer seine Logits den Rang,
// also wie viele davor liegen (groesser, oder gleich mit kleinerem Index).
// Die schrittweise Auswahl der CPU waehlt genau in dieser Reihenfolge, also
// ist Platz j der mit Rang j.
MYL_GERAET unsigned int myl_atomar_plus(unsigned int* p, unsigned int v);

MYL_GERAET void router_rumpf(const myl_i16* logits16, const myl_i16* lut, myl_i32* experten, myl_i32* gewichte,
                         const MylAuftrag* vorlagen, MylAuftrag* runde1, MylAuftrag* runde2, int n, int k,
                         int laenge, int schieb, int frac, int normieren, int teil, int teile) {
    __shared__ myl_i32 z[ROUTER_HOECHSTENS];
    __shared__ myl_i32 w[ROUTER_HOECHSTENS];
    __shared__ int wahl[64];
    __shared__ myl_i32 gew[64];
    __shared__ int rang_teil[ROUTER_HOECHSTENS];
    // Lineare Fadennummer: der Rumpf laeuft in Gruppen beliebiger Form.
    const int f = (int)(threadIdx.y * blockDim.x + threadIdx.x);
    const int nb = (int)(blockDim.x * blockDim.y);
    if (n > ROUTER_HOECHSTENS) {
        return;
    }
    const int kk = k < n ? k : n;
    for (int i = f; i < n; i += nb) {
        z[i] = (myl_i32)logits16[i];
    }
    __syncthreads();
    // ⚑ Der Rang in Teilen (2026-12-14): Mit mehr Faeden als Logits
    // vergleichen `teile_r` Faeden je Logit je einen Abschnitt, die Teilraenge
    // werden addiert (dieselbe ganze Zahl). Vorher verglich ein Faden alle n
    // allein; bei 256 Experten waren das rund 10 us je Start.
    const int teile_r = nb >= 2 * n ? (nb / n < 8 ? nb / n : 8) : 1;
    for (int i = f; i < n; i += nb) {
        rang_teil[i] = 0;
    }
    __syncthreads();
    if (teile_r > 1) {
        if (f < n * teile_r) {
            const int i = f % n;
            const int t = f / n;
            const int von = (n * t) / teile_r;
            const int bis = (n * (t + 1)) / teile_r;
            const myl_i32 zi = z[i];
            int r = 0;
            for (int j = von; j < bis; j++) {
                r += (z[j] > zi || (z[j] == zi && j < i)) ? 1 : 0;
            }
            myl_atomar_plus((unsigned int*)&rang_teil[i], (unsigned int)r);
        }
    } else {
        for (int i = f; i < n; i += nb) {
            int r = 0;
            for (int j = 0; j < n; j++) {
                r += (z[j] > z[i] || (z[j] == z[i] && j < i)) ? 1 : 0;
            }
            rang_teil[i] = r;
        }
    }
    __syncthreads();
    for (int i = f; i < n; i += nb) {
        if (rang_teil[i] < kk) {
            wahl[rang_teil[i]] = i;
        }
    }
    __syncthreads();
    // ⚑ Mit `normieren` und hoechstens 32 Plaetzen im ersten Warp
    // (2026-12-14): Bahn j rechnet das Gewicht von Platz j, genau wie
    // `softmax_ein_faden` mit Boden eins und Summenkorrektur; vorher rechnete
    // ein Faden alle nacheinander (gemessen rund die Haelfte des Starts).
    // Alle Faeden rufen den Tausch (der Nachbau braucht die Schranke).
    const bool im_warp = normieren && kk <= 32 && nb >= 32;
    if (im_warp) {
        const int j = f % 32;
        const bool da = f < 32 && j < kk;
        const myl_i32 zj = da ? z[wahl[j]] : -2147483647 - 1;
        myl_i64 m = zj;
        for (int weite = 16; weite > 0; weite /= 2) {
            const myl_i64 o = myl_tausch(m, weite);
            m = o > m ? o : m;
        }
        const myl_i32 eins = (myl_i32)1 << frac;
        const myl_i32 lut_eins = laenge > 0 ? (myl_i32)lut[0] : 1;
        const myl_i32 e = da ? exp_nach(saett_minus32((myl_i32)m, zj), lut, laenge, schieb, lut_eins) : 0;
        // Summe mit Umlauf modulo 2^32: jede Reihenfolge gibt dieselbe Zahl.
        myl_i64 su = (myl_i64)(unsigned int)e;
        for (int weite = 16; weite > 0; weite /= 2) {
            su = (myl_i64)(unsigned int)((unsigned int)su + (unsigned int)myl_tausch(su, weite));
        }
        const myl_i32 s = plus32((myl_i32)(unsigned int)su, 0);
        myl_i32 g = 0;
        if (s == 0) {
            const myl_i32 basis = eins / kk;
            const myl_i32 rest = eins - basis * kk;
            g = basis + (j < rest ? 1 : 0);
        } else {
            const myl_i32 num = mal32(e, eins);
            const myl_i32 q = num / s;
            const myl_i32 r = num % s;
            const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
            const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
            if (doppelt > nenner || (doppelt == nenner && (q & 1) != 0)) {
                g = ((num > 0) == (s > 0)) ? q + 1 : q - 1;
            } else {
                g = q;
            }
        }
        g = g < 1 ? 1 : g;
        // Summe exakt, dann der groesste (bei Gleichstand der kleinste Platz).
        myl_i64 ist = da ? (myl_i64)g : 0;
        for (int weite = 16; weite > 0; weite /= 2) {
            ist += myl_tausch(ist, weite);
        }
        // Schluessel: Gewicht oben, (63 - Platz) unten; der groesste gewinnt.
        myl_i64 best = da ? (((myl_i64)g << 8) | (myl_i64)(63 - j)) : -((myl_i64)1 << 62);
        for (int weite = 16; weite > 0; weite /= 2) {
            const myl_i64 o = myl_tausch(best, weite);
            best = o > best ? o : best;
        }
        const int groesster = 63 - (int)(best & 255);
        const myl_i64 rest = ((myl_i64)1 << frac) - ist;
        if (da) {
            gew[j] = (rest != 0 && j == groesster) ? (myl_i32)((myl_i64)g + rest) : g;
        }
    }
    if (f == 0 && !im_warp) {
        if (normieren) {
            myl_i32 gz[64];
            for (int j = 0; j < kk; j++) {
                gz[j] = z[wahl[j]];
            }
            softmax_ein_faden(gz, gew, kk, lut, laenge, schieb, frac);
            for (int j = 0; j < kk; j++) {
                gew[j] = gew[j] < 1 ? 1 : gew[j];
            }
            myl_i64 ist = 0;
            for (int j = 0; j < kk; j++) {
                ist += gew[j];
            }
            const myl_i64 rest = ((myl_i64)1 << frac) - ist;
            if (rest != 0) {
                int groesster = 0;
                for (int j = 0; j < kk; j++) {
                    if (gew[j] > gew[groesster]) {
                        groesster = j;
                    }
                }
                gew[groesster] = (myl_i32)((myl_i64)gew[groesster] + rest);
            }
        } else {
            softmax_ein_faden(z, w, n, lut, laenge, schieb, frac);
            for (int j = 0; j < kk; j++) {
                gew[j] = w[wahl[j]];
            }
        }
    }
    __syncthreads();
    for (int t = f; t < 3 * kk; t += nb) {
        const int j = t / 3;
        const int r = t % 3;
        if (r == 0) {
            experten[j] = wahl[j];
            gewichte[j] = gew[j];
        }
        // Nur die Plaetze dieses Anteils (j % teile == teil), dicht gelegt.
        if (j % teile != teil) {
            continue;
        }
        const int jj = j / teile;
        const MylAuftrag* v = vorlagen + 3 * (myl_i64)wahl[j] + r;
        MylAuftrag* ziel = r == 2 ? runde2 + jj : runde1 + 2 * jj + r;
        ziel->w = v->w;
        ziel->hilf = v->hilf;
        ziel->abstaende = v->abstaende;
        ziel->zeilen = v->zeilen;
        ziel->spalten = v->spalten;
        ziel->art = v->art;
    }
}

// `teil` und `teile`: zwei Karten rechnen je die Haelfte der gewaehlten
// Experten; der Router schreibt nur die Auftraege der eigenen Plaetze.
MYL_GERAET void myl_router_rumpf(const myl_i16* logits16, const myl_i16* lut, myl_i32* experten, myl_i32* gewichte,
                         const MylAuftrag* vorlagen, MylAuftrag* runde1, MylAuftrag* runde2, int n, int k,
                         int laenge, int schieb, int frac, int normieren, int teil, int teile) {
    router_rumpf(logits16, lut, experten, gewichte, vorlagen, runde1, runde2, n, k, laenge, schieb, frac, normieren,
                 teil, teile);
}

MYL_KERN void myl_router(const myl_i16* logits16, const myl_i16* lut, myl_i32* experten, myl_i32* gewichte,
                         const MylAuftrag* vorlagen, MylAuftrag* runde1, MylAuftrag* runde2, int n, int k,
                         int laenge, int schieb, int frac, int normieren, int teil, int teile) {
    myl_router_rumpf(logits16, lut, experten, gewichte, vorlagen, runde1, runde2, n, k, laenge, schieb, frac,
                     normieren, teil, teile);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_router_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_router_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (myl_i32*)e[2], (myl_i32*)e[3],
                     (const MylAuftrag*)e[4], (MylAuftrag*)e[5], (MylAuftrag*)e[6], (int)e[7], (int)e[8], (int)e[9],
                     (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14]);
}

// `mische_experten` und `geteilten_experten_addieren` fuer ein Token: k
// Ausgaben (je n Werte hintereinander) mit ihren Gewichten, dann, falls
// `mit_geteilt`, der geteilte Experte mal sigmoid seines Tors.
MYL_GERAET void myl_mischen_rumpf(const myl_i16* ausgaben, const myl_i32* gewichte, const myl_i16* geteilt,
                          const myl_i16* tor_roh, const myl_i16* sig_lut, myl_i16* aus, int n, int k, int frac,
                          int mit_geteilt, int tor_frac, int sig_laenge, int sig_versatz, int sig_ein, int sig_aus) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    myl_i64 akku = 0;
    for (int j = 0; j < k; j++) {
        akku += (myl_i64)ausgaben[(myl_i64)j * n + i] * (myl_i64)gewichte[j];
    }
    const myl_i16 gemischt = klemmen16(rr64(akku, frac));
    if (!mit_geteilt) {
        aus[i] = gemischt;
        return;
    }
    const myl_i32 dom = rescale32((myl_i32)tor_roh[0], tor_frac, sig_ein);
    const myl_i64 tor = sigmoid_nach(dom, sig_lut, sig_laenge, sig_versatz, sig_aus);
    const myl_i64 beitrag = rr64((myl_i64)geteilt[i] * tor, sig_aus);
    aus[i] = klemmen16((myl_i64)gemischt + beitrag);
}

MYL_KERN void myl_mischen(const myl_i16* ausgaben, const myl_i32* gewichte, const myl_i16* geteilt,
                          const myl_i16* tor_roh, const myl_i16* sig_lut, myl_i16* aus, int n, int k, int frac,
                          int mit_geteilt, int tor_frac, int sig_laenge, int sig_versatz, int sig_ein, int sig_aus) {
    myl_mischen_rumpf(ausgaben, gewichte, geteilt, tor_roh, sig_lut, aus, n, k, frac, mit_geteilt, tor_frac, sig_laenge, sig_versatz, sig_ein, sig_aus);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel` (gebuendelter
// Vorlauf im Stromweg, 2026-12-16).
MYL_KERN void myl_mischen_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_mischen_rumpf((const myl_i16*)e[0], (const myl_i32*)e[1], (const myl_i16*)e[2], (const myl_i16*)e[3], (const myl_i16*)e[4], (myl_i16*)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14]);
}

// `rotate_half_split_i16` in place fuer `koepfe` Koepfe im Abstand
// `kopf_zeile`, an der Position `pos` der Tafeln (je Zeile `halb` Werte).
MYL_KERN void myl_rope(myl_i16* v, const myl_i16* cos_lut, const myl_i16* sin_lut, int koepfe, int kopf_zeile,
                       int halb, int pos, int frac) {
    const int t = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (t >= koepfe * halb) {
        return;
    }
    const int h = t / halb;
    const int j = t % halb;
    myl_i16* kopf = v + (myl_i64)h * kopf_zeile;
    const myl_i32 c = (myl_i32)cos_lut[(myl_i64)pos * halb + j];
    const myl_i32 s = (myl_i32)sin_lut[(myl_i64)pos * halb + j];
    const myl_i32 x0 = (myl_i32)kopf[j];
    const myl_i32 x1 = (myl_i32)kopf[j + halb];
    const myl_i32 a = minus32(mal32(x0, c), mal32(x1, s));
    const myl_i32 b = plus32(mal32(x1, c), mal32(x0, s));
    kopf[j] = klemmen16((myl_i64)(myl_i32)rr64((myl_i64)a, frac));
    kopf[j + halb] = klemmen16((myl_i64)(myl_i32)rr64((myl_i64)b, frac));
}

// Kopiert `zeilen` Zeilen zu `n` Werten (int16) von `quelle` (Abstand
// `q_zeile`) nach `ziel` (Abstand `z_zeile`).
MYL_KERN void myl_kopieren(const myl_i16* quelle, myl_i16* ziel, int zeilen, int n, int q_zeile, int z_zeile) {
    const int t = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (t >= zeilen * n) {
        return;
    }
    ziel[(myl_i64)(t / n) * z_zeile + t % n] = quelle[(myl_i64)(t / n) * q_zeile + t % n];
}

// `aufmerksamkeit_einer_abfrage` je Abfragekopf (eine Fadengruppe zu 256):
// q des Kopfes h bei q[h * q_zeile], Schluessel und Werte des Kopfes h /
// gruppe bei k[(h / gruppe) * kap * d + p * d] fuer die Positionen p < n.
// `ablage` haelt je Kopf `kap` int32 (Punkte, dann Wahrscheinlichkeiten).
MYL_GERAET void myl_aufmerksamkeit_rumpf(const myl_i16* q, const myl_i16* k, const myl_i16* v, const myl_i16* lut,
                                 myl_i32* ablage, myl_i16* aus, int q_zeile, int gruppe, int d, int n, int kap,
                                 int mult, int punkt_schieb, int laenge, int lut_schieb, int frac) {
    __shared__ myl_i32 geteilt[KW_HOECHSTENS];
    __shared__ myl_i64 pv_teil[KW_HOECHSTENS];
    __shared__ myl_i32 summe_k;
    const int h = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    const myl_i16* qh = q + (myl_i64)h * q_zeile;
    const myl_i16* kh = k + (myl_i64)(h / gruppe) * kap * d;
    const myl_i16* vh = v + (myl_i64)(h / gruppe) * kap * d;
    myl_i32* w = ablage + (myl_i64)h * kap;
    // ⚑ Ein Warp je Position (2026-12-13): die Bahnen teilen sich die d
    // Produkte (benachbarte Bahnen, benachbarte Werte) und fuehren im Warp
    // zusammen; vorher rechnete ein Faden alle d Produkte einer Position
    // allein, mit verstreuten Zugriffen. Exakte Summe in int64. Alle Warps
    // laufen gleich oft durch (der Tausch verlangt alle Bahnen).
    {
        const int bahn = f % 32;
        const int warp = f / 32;
        const int warps = (int)blockDim.x / 32;
        for (int p0 = 0; p0 < n; p0 += warps) {
            const int p = p0 + warp;
            myl_i64 s = 0;
            if (p < n) {
                for (int i = bahn; i < d; i += 32) {
                    // int16 mal int16 passt in int32 (2026-12-14, vorher in
                    // int64 multipliziert); dieselbe Summe.
                    s += (myl_i64)((myl_i32)qh[i] * (myl_i32)kh[(myl_i64)p * d + i]);
                }
            }
            for (int weite = 16; weite > 0; weite /= 2) {
                s += myl_tausch(s, weite);
            }
            if (bahn == 0 && p < n) {
                w[p] = abschneiden32((myl_i128)rr64(s * (myl_i64)mult, punkt_schieb));
            }
        }
    }
    __syncthreads();
    // Softmax wie `softmax_int`: Groesstes, Exponenten, Summe mit Umlauf.
    myl_i32 m = -2147483647 - 1;
    for (int p = f; p < n; p += (int)blockDim.x) {
        m = w[p] > m ? w[p] : m;
    }
    m = groesstes32(m, geteilt);
    const myl_i32 eins = (myl_i32)1 << frac;
    const myl_i32 lut_eins = (myl_i32)lut[0];
    for (int p = f; p < n; p += (int)blockDim.x) {
        w[p] = exp_nach(saett_minus32(m, w[p]), lut, laenge, lut_schieb, lut_eins);
    }
    // Die Summe mit Umlauf (modulo 2^32, also in jeder Reihenfolge
    // dieselbe), als Baum statt in einem Faden.
    myl_i32 teil = 0;
    for (int p = f; p < n; p += (int)blockDim.x) {
        teil = plus32(teil, w[p]);
    }
    __syncthreads();
    geteilt[f] = teil;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            geteilt[f] = plus32(geteilt[f], geteilt[f + weite]);
        }
        __syncthreads();
    }
    if (f == 0) {
        summe_k = geteilt[0];
    }
    __syncthreads();
    const myl_i32 s = summe_k;
    for (int p = f; p < n; p += (int)blockDim.x) {
        if (s == 0) {
            const myl_i32 basis = eins / n;
            const myl_i32 rest = eins - basis * n;
            w[p] = basis + (p < rest ? 1 : 0);
            continue;
        }
        const myl_i32 num = mal32(w[p], eins);
        const myl_i32 qq = num / s;
        const myl_i32 r = num % s;
        const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
        const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
        if (doppelt > nenner || (doppelt == nenner && (qq & 1) != 0)) {
            w[p] = ((num > 0) == (s > 0)) ? qq + 1 : qq - 1;
        } else {
            w[p] = qq;
        }
    }
    __syncthreads();
    // ⚑ Wahrscheinlichkeit mal Wert in Teilen (2026-12-14): Mit mindestens
    // zwei Faeden je Dimension rechnet jeder Teil einen Abschnitt der
    // Positionen; die Teilsummen in fester Reihenfolge, exakt in int64.
    // Vorher ging ein Faden je Dimension alle Positionen nacheinander durch.
    const int teile_pv = (int)blockDim.x >= 2 * d ? (int)blockDim.x / d : 1;
    if (teile_pv > 1) {
        const int i = f % d;
        const int t = f / d;
        myl_i64 a = 0;
        if (t < teile_pv) {
            const int von = (n * t) / teile_pv;
            const int bis = (n * (t + 1)) / teile_pv;
            for (int p = von; p < bis; p++) {
                a += (myl_i64)w[p] * (myl_i64)vh[(myl_i64)p * d + i];
            }
            pv_teil[f] = a;
        }
        __syncthreads();
        if (f < d) {
            myl_i64 summe = 0;
            for (int u = 0; u < teile_pv; u++) {
                summe += pv_teil[u * d + f];
            }
            aus[(myl_i64)h * d + f] = klemmen16(rr64(summe, frac));
        }
    } else {
        for (int i = f; i < d; i += (int)blockDim.x) {
            myl_i64 a = 0;
            for (int p = 0; p < n; p++) {
                a += (myl_i64)w[p] * (myl_i64)vh[(myl_i64)p * d + i];
            }
            aus[(myl_i64)h * d + i] = klemmen16(rr64(a, frac));
        }
    }
}

// ⚑ **Die Aufmerksamkeit ueber die Positionen geteilt** (2026-12-14, beim
// Dekodieren mit langem Kontext): Gitter (Koepfe, Abschnitte zu `C`
// Positionen) statt einer Fadengruppe je Kopf, in vier Starts:
// `myl_achtung_punkte` (Punkte wie oben, Groesstes je Abschnitt),
// `myl_achtung_exp` (Groesstes aller Abschnitte, Exponenten, Summe mit
// Umlauf je Abschnitt), `myl_achtung_pv` (Gesamtsumme, Wahrscheinlichkeiten
// wie oben, Wahrscheinlichkeit mal Wert je Abschnitt in int64) und
// `myl_achtung_summe` (die Abschnitte in fester Reihenfolge, dann wie oben).
// Groesstes, Summe modulo 2^32 und die exakten int64-Summen haengen nicht an
// der Reihenfolge, also dieselben Zahlen wie `myl_aufmerksamkeit`.
// `teile`: je Kopf und Abschnitt ein int32 Groesstes, ein int32 Summe, dann
// je Kopf, Abschnitt und Dimension ein int64. `abschnitte` ist die Zahl der
// Abschnitte dieses Aufrufs (im Gitter duerfen mehr liegen: Im Vorlauf
// starten Token mit verschiedenem `n` zusammen). Punkte und P mal V laufen je
// KV-Kopf (Gitter KV-Koepfe mal Abschnitte), Exponenten und Summe je
// Abfragekopf. Grenzen (prueft der Aufrufer): hoechstens `ACHTUNG_GRUPPE`
// Abfragekoepfe je KV-Kopf, `ACHTUNG_D` Werte je Kopf, `ACHTUNG_C`
// Positionen je Abschnitt.
#define ACHTUNG_GRUPPE 8
#define ACHTUNG_D 256
#define ACHTUNG_C 256
MYL_GERAET void myl_achtung_punkte_rumpf(const myl_i16* q, const myl_i16* k, myl_i32* ablage, myl_i32* teile,
                                        int q_zeile, int gruppe, int d, int n, int kap, int mult, int punkt_schieb,
                                        int C, int abschnitte, const myl_i32* idx = nullptr, int kv_kap = -1) {
    // ⚑ Ein Faden je Position, alle Abfragekoepfe der Gruppe, mit `dp4a`
    // (2026-12-14): q und k in Bytes zerlegt (`zerlegen4`: x = 256 * hoch +
    // tief + 128), dann
    //   sum q * k = 65536 HH + 256 (HL + LH) + LL
    //             + sum (32768 qh + 128 ql) + sum (32768 kh + 128 kl) + 16384 d,
    // jede der vier Summen ueber hoechstens 256 Werte unter 2^23 in int32,
    // zusammengesetzt in int64: dieselbe ganze Zahl. Vorher ein Warp je
    // Position mit Tausch je Kopf; der Tausch kostete mehr als die Produkte.
    __shared__ myl_i32 geteilt[KW_HOECHSTENS];
    __shared__ unsigned int qh_s[ACHTUNG_GRUPPE][ACHTUNG_D / 4];
    __shared__ unsigned int ql_s[ACHTUNG_GRUPPE][ACHTUNG_D / 4];
    __shared__ myl_i64 qk_s[ACHTUNG_GRUPPE];
    const int g = (int)blockIdx.x;
    const int c = (int)blockIdx.y;
    if (c >= abschnitte) {
        return;
    }
    const int f = (int)threadIdx.x;
    // ⚑ Mit `idx` (2026-12-17) liest Platz p die Zeile idx[p] des Spiegels
    //   (Zeilenabstand kv_kap); die Ablage behaelt ihren Abstand `kap`.
    const myl_i16* kh = k + (myl_i64)g * (kv_kap < 0 ? kap : kv_kap) * d;
    const int worte = d / 4;
    const unsigned int eins = 0x01010101u;
    for (int t = f; t < gruppe * worte; t += (int)blockDim.x) {
        const int j = t / worte;
        const int w = t % worte;
        myl_i32 xv[4];
        mv_x4(q + (myl_i64)(g * gruppe + j) * q_zeile, 4 * w, xv);
        zerlegen4(xv, &qh_s[j][w], &ql_s[j][w]);
    }
    __syncthreads();
    if (f < gruppe) {
        myl_i32 sh = 0;
        myl_i32 sl = 0;
        for (int w = 0; w < worte; w++) {
            sh = myl_dp4a(qh_s[f][w], eins, sh);
            sl = myl_dp4a(ql_s[f][w], eins, sl);
        }
        qk_s[f] = 32768 * (myl_i64)sh + 128 * (myl_i64)sl + 16384 * (myl_i64)d;
    }
    __syncthreads();
    const int von = c * C;
    const int bis = von + C < n ? von + C : n;
    myl_i32 m[ACHTUNG_GRUPPE];
    MYL_ABROLLEN
    for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
        m[j] = -2147483647 - 1;
    }
    // ⚑ Acht Faeden je Position (2026-12-14): Faden r nimmt die Woerter r,
    // r + 8, ...; ein Warp liest so vier Zeilen am Stueck statt 32 verstreute.
    // Die Teilsummen in int64 ueber drei Tauschschritte, dieselbe Summe.
#if defined(__CUDACC_RTC__) && defined(__CUDA_ARCH__) && __CUDA_ARCH__ >= 800
    // ⚑ **Auf den Tensor Cores** (2026-12-16, Erzeugung bei langem Kontext):
    // `mma m16n8k32` mit A = 16 Positionen mal 32 Werte aus K (zerlegt wie
    // oben) und B = 32 Werte mal 8 Abfragekoepfe; HH, HL + LH und LL in
    // int32 (je unter 2^23), die festen Glieder wie oben; dieselbe ganze
    // Zahl. Je Warp 32 Positionen in zwei Kacheln. Vorher rechnete der Kern
    // mit `dp4a` und war daran gebunden (60 k Positionen: 1,5 ms je Token).
    if (d % 32 == 0 && d <= ACHTUNG_D && (int)blockDim.x == 256) {
        const int warp = f / 32;
        const int bahn = f % 32;
        const int gz = bahn / 4;
        const int tz = bahn % 4;
        myl_i32 m_a = -2147483647 - 1;
        myl_i32 m_b = -2147483647 - 1;
        for (int kachel = 0; kachel < 2; kachel++) {
            const int basis = von + 32 * warp + 16 * kachel;
            if (basis >= bis) {
                break;
            }
            const int pa = basis + gz < bis ? basis + gz : bis - 1;
            const int pb = basis + gz + 8 < bis ? basis + gz + 8 : bis - 1;
            const myl_i16* ka = kh + (myl_i64)(idx ? idx[pa] : pa) * d;
            const myl_i16* kb = kh + (myl_i64)(idx ? idx[pb] : pb) * d;
            myl_i32 hh4[4] = {0, 0, 0, 0};
            myl_i32 mi4[4] = {0, 0, 0, 0};
            myl_i32 ll4[4] = {0, 0, 0, 0};
            myl_i32 skh_a = 0;
            myl_i32 skl_a = 0;
            myl_i32 skh_b = 0;
            myl_i32 skl_b = 0;
#pragma unroll 4
            for (int k0 = 0; k0 < d; k0 += 32) {
                unsigned int ah[4];
                unsigned int al[4];
                myl_i32 xv[4];
                mv_x4(ka, k0 + 4 * tz, xv);
                zerlegen4(xv, &ah[0], &al[0]);
                mv_x4(kb, k0 + 4 * tz, xv);
                zerlegen4(xv, &ah[1], &al[1]);
                mv_x4(ka, k0 + 16 + 4 * tz, xv);
                zerlegen4(xv, &ah[2], &al[2]);
                mv_x4(kb, k0 + 16 + 4 * tz, xv);
                zerlegen4(xv, &ah[3], &al[3]);
                skh_a = myl_dp4a(ah[2], eins, myl_dp4a(ah[0], eins, skh_a));
                skl_a = myl_dp4a(al[2], eins, myl_dp4a(al[0], eins, skl_a));
                skh_b = myl_dp4a(ah[3], eins, myl_dp4a(ah[1], eins, skh_b));
                skl_b = myl_dp4a(al[3], eins, myl_dp4a(al[1], eins, skl_b));
                const int kopf = gz < ACHTUNG_GRUPPE ? gz : 0;
                unsigned int bh[2];
                unsigned int bl[2];
                bh[0] = qh_s[kopf][k0 / 4 + tz];
                bh[1] = qh_s[kopf][k0 / 4 + 4 + tz];
                bl[0] = ql_s[kopf][k0 / 4 + tz];
                bl[1] = ql_s[kopf][k0 / 4 + 4 + tz];
                myl_mma_s8(hh4, ah, bh);
                myl_mma_s8(mi4, ah, bl);
                myl_mma_s8(mi4, al, bh);
                myl_mma_s8(ll4, al, bl);
            }
            // Das Glied je Position ueber die vier Bahnen einer Zeile.
            myl_i64 sk_a = 32768 * (myl_i64)skh_a + 128 * (myl_i64)skl_a;
            myl_i64 sk_b = 32768 * (myl_i64)skh_b + 128 * (myl_i64)skl_b;
            for (int weite = 1; weite < 4; weite *= 2) {
                sk_a += myl_tausch(sk_a, weite);
                sk_b += myl_tausch(sk_b, weite);
            }
            MYL_ABROLLEN
            for (int r = 0; r < 4; r++) {
                const int jj = 2 * tz + (r & 1);
                const bool unten = r >= 2;
                const int pp = basis + gz + (unten ? 8 : 0);
                if (jj < gruppe && pp < bis) {
                    const myl_i64 sq = 65536 * (myl_i64)hh4[r] + 256 * (myl_i64)mi4[r] + (myl_i64)ll4[r];
                    const myl_i32 wert = abschneiden32(
                        (myl_i128)rr64((sq + qk_s[jj] + (unten ? sk_b : sk_a)) * (myl_i64)mult, punkt_schieb));
                    ablage[(myl_i64)(g * gruppe + jj) * kap + pp] = wert;
                    if ((r & 1) == 0) {
                        m_a = wert > m_a ? wert : m_a;
                    } else {
                        m_b = wert > m_b ? wert : m_b;
                    }
                }
            }
        }
        MYL_ABROLLEN
        for (int jj = 0; jj < ACHTUNG_GRUPPE; jj++) {
            m[jj] = jj == 2 * tz ? m_a : (jj == 2 * tz + 1 ? m_b : m[jj]);
        }
    } else
#endif
    {
    const int teil = f % 8;
    for (int p0 = von; p0 < bis; p0 += (int)blockDim.x / 8) {
        const int p = p0 + f / 8;
        const bool da = p < bis;
        myl_i32 hh[ACHTUNG_GRUPPE];
        myl_i32 hl[ACHTUNG_GRUPPE];
        myl_i32 lh[ACHTUNG_GRUPPE];
        myl_i32 ll[ACHTUNG_GRUPPE];
        MYL_ABROLLEN
        for (int jj = 0; jj < ACHTUNG_GRUPPE; jj++) {
            hh[jj] = 0;
            hl[jj] = 0;
            lh[jj] = 0;
            ll[jj] = 0;
        }
        myl_i32 skh = 0;
        myl_i32 skl = 0;
        if (da) {
            const myl_i16* kr = kh + (myl_i64)(idx ? idx[p] : p) * d;
            for (int w = teil; w < worte; w += 8) {
                myl_i32 xv[4];
                mv_x4(kr, 4 * w, xv);
                unsigned int k_hoch;
                unsigned int k_tief;
                zerlegen4(xv, &k_hoch, &k_tief);
                skh = myl_dp4a(k_hoch, eins, skh);
                skl = myl_dp4a(k_tief, eins, skl);
                MYL_ABROLLEN
                for (int jj = 0; jj < ACHTUNG_GRUPPE; jj++) {
                    if (jj < gruppe) {
                        const unsigned int a = qh_s[jj][w];
                        const unsigned int b = ql_s[jj][w];
                        hh[jj] = myl_dp4a(a, k_hoch, hh[jj]);
                        hl[jj] = myl_dp4a(a, k_tief, hl[jj]);
                        lh[jj] = myl_dp4a(b, k_hoch, lh[jj]);
                        ll[jj] = myl_dp4a(b, k_tief, ll[jj]);
                    }
                }
            }
        }
        myl_i64 sk = 32768 * (myl_i64)skh + 128 * (myl_i64)skl;
        for (int weite = 4; weite > 0; weite /= 2) {
            sk += myl_tausch(sk, weite);
        }
        MYL_ABROLLEN
        for (int jj = 0; jj < ACHTUNG_GRUPPE; jj++) {
            myl_i64 s = 65536 * (myl_i64)hh[jj] + 256 * ((myl_i64)hl[jj] + (myl_i64)lh[jj]) + (myl_i64)ll[jj];
            for (int weite = 4; weite > 0; weite /= 2) {
                s += myl_tausch(s, weite);
            }
            if (jj < gruppe && da && teil == 0) {
                const myl_i32 wert =
                    abschneiden32((myl_i128)rr64((s + qk_s[jj] + sk) * (myl_i64)mult, punkt_schieb));
                ablage[(myl_i64)(g * gruppe + jj) * kap + p] = wert;
                m[jj] = wert > m[jj] ? wert : m[jj];
            }
        }
    }
    }
    for (int j = 0; j < gruppe; j++) {
        const myl_i32 mj = groesstes32(m[j], geteilt);
        if (f == 0) {
            teile[(myl_i64)(g * gruppe + j) * abschnitte + c] = mj;
        }
    }
}

MYL_KERN void myl_achtung_punkte(const myl_i16* q, const myl_i16* k, myl_i32* ablage, myl_i32* teile, int q_zeile,
                                 int gruppe, int d, int n, int kap, int mult, int punkt_schieb, int C,
                                 int abschnitte) {
    myl_achtung_punkte_rumpf(q, k, ablage, teile, q_zeile, gruppe, d, n, kap, mult, punkt_schieb, C, abschnitte);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_achtung_punkte_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_achtung_punkte_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (myl_i32*)e[2], (myl_i32*)e[3], (int)e[4],
                             (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10], (int)e[11],
                             (int)e[12]);
}

MYL_GERAET void myl_achtung_exp_rumpf(myl_i32* ablage, myl_i32* teile, const myl_i16* lut, int n, int kap, int laenge,
                              int lut_schieb, int C, int abschnitte) {
    __shared__ myl_i32 geteilt[KW_HOECHSTENS];
    const int h = (int)blockIdx.x;
    const int c = (int)blockIdx.y;
    if (c >= abschnitte) {
        return;
    }
    const int koepfe = (int)gridDim.x;
    const int f = (int)threadIdx.x;
    myl_i32* w = ablage + (myl_i64)h * kap;
    // Das Groesste aller Abschnitte einmal je Fadengruppe (vorher las jeder
    // Faden alle Abschnitte: bei 64 k Positionen 512 je Faden).
    myl_i32 m = -2147483647 - 1;
    for (int u = f; u < abschnitte; u += (int)blockDim.x) {
        const myl_i32 x = teile[(myl_i64)h * abschnitte + u];
        m = x > m ? x : m;
    }
    m = groesstes32(m, geteilt);
    const int von = c * C;
    const int bis = von + C < n ? von + C : n;
    const myl_i32 lut_eins = (myl_i32)lut[0];
    myl_i32 teil = 0;
    for (int p = von + f; p < bis; p += (int)blockDim.x) {
        const myl_i32 e = exp_nach(saett_minus32(m, w[p]), lut, laenge, lut_schieb, lut_eins);
        w[p] = e;
        teil = plus32(teil, e);
    }
    geteilt[f] = teil;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            geteilt[f] = plus32(geteilt[f], geteilt[f + weite]);
        }
        __syncthreads();
    }
    if (f == 0) {
        teile[(myl_i64)koepfe * abschnitte + (myl_i64)h * abschnitte + c] = geteilt[0];
    }
}

MYL_KERN void myl_achtung_exp(myl_i32* ablage, myl_i32* teile, const myl_i16* lut, int n, int kap, int laenge,
                              int lut_schieb, int C, int abschnitte) {
    myl_achtung_exp_rumpf(ablage, teile, lut, n, kap, laenge, lut_schieb, C, abschnitte);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_achtung_exp_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_achtung_exp_rumpf((myl_i32*)e[0], (myl_i32*)e[1], (const myl_i16*)e[2], (int)e[3], (int)e[4], (int)e[5],
                          (int)e[6], (int)e[7], (int)e[8]);
}

#define PV_TC_JE 4

MYL_GERAET void myl_achtung_pv_rumpf(const myl_i16* v, myl_i32* ablage, myl_i32* teile, int gruppe, int d, int n, int kap,
                             int frac, int C, int abschnitte, const myl_i32* idx = nullptr, int kv_kap = -1) {
    // Je KV-Kopf eine Fadengruppe fuer alle Abfragekoepfe der Gruppe, wie
    // `myl_achtung_punkte`: jeder Wert einmal gelesen.
    __shared__ myl_i32 ws[ACHTUNG_GRUPPE * ACHTUNG_C];
    const int g = (int)blockIdx.x;
    const int c = (int)blockIdx.y;
    if (c >= abschnitte) {
        return;
    }
    const int koepfe = (int)gridDim.x * gruppe;
    const int f = (int)threadIdx.x;
    const myl_i16* vh = v + (myl_i64)g * (kv_kap < 0 ? kap : kv_kap) * d;
    const myl_i32 eins = (myl_i32)1 << frac;
    const int von = c * C;
    const int bis = von + C < n ? von + C : n;
    // Die Summe je Kopf einmal je Fadengruppe, als Baum (Umlauf, also in
    // jeder Reihenfolge dieselbe); vorher las jeder Faden alle Abschnitte.
    __shared__ myl_i32 summe_s[ACHTUNG_GRUPPE];
    __shared__ myl_i32 baum[KW_HOECHSTENS];
    for (int j = 0; j < gruppe; j++) {
        myl_i32 teil = 0;
        for (int u = f; u < abschnitte; u += (int)blockDim.x) {
            teil = plus32(teil, teile[(myl_i64)koepfe * abschnitte + (myl_i64)(g * gruppe + j) * abschnitte + u]);
        }
        baum[f] = teil;
        __syncthreads();
        for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
            if (f < weite) {
                baum[f] = plus32(baum[f], baum[f + weite]);
            }
            __syncthreads();
        }
        if (f == 0) {
            summe_s[j] = baum[0];
        }
        __syncthreads();
    }
    __shared__ int ausser_s;
    if (f == 0) {
        ausser_s = 0;
    }
    __syncthreads();
    for (int t = f; t < gruppe * (bis - von); t += (int)blockDim.x) {
        const int j = t / (bis - von);
        const int p = von + t % (bis - von);
        const myl_i32 s = summe_s[j];
        const int h = g * gruppe + j;
        myl_i32* w = ablage + (myl_i64)h * kap;
        myl_i32 wert;
        if (s == 0) {
            const myl_i32 basis = eins / n;
            const myl_i32 rest = eins - basis * n;
            wert = basis + (p < rest ? 1 : 0);
        } else {
            const myl_i32 num = mal32(w[p], eins);
            const myl_i32 qq = num / s;
            const myl_i32 r = num % s;
            const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
            const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
            if (doppelt > nenner || (doppelt == nenner && (qq & 1) != 0)) {
                wert = ((num > 0) == (s > 0)) ? qq + 1 : qq - 1;
            } else {
                wert = qq;
            }
        }
        w[p] = wert;
        ws[j * ACHTUNG_C + (p - von)] = wert;
        if (wert < 0 || wert > 65535) {
            ausser_s = 1;
        }
    }
    __syncthreads();
    myl_i64* pv = (myl_i64*)(teile + 2 * (myl_i64)koepfe * abschnitte);
    // ⚑ **P mal V auf den Tensor Cores** (2026-12-18): je Fadengruppe die
    // Matrix [Koepfe x Positionen] mal [Positionen x d]. A (16 x 32): Zeile g
    // (< 8) das hohe, Zeile g + 8 das niedrige Byte der Wahrscheinlichkeiten
    // von Kopf g (beide ohne Vorzeichen), B die Werte in Bytes (vh mit, vl
    // ohne Vorzeichen; je Schritt 32 Positionen ueber die Wahl in den
    // gemeinsamen Speicher). Mit C1 = A mal vh und C2 = A mal vl ist
    // sum w v = 65536 C1[g] + 256 (C1[g + 8] + C2[g]) + C2[g + 8]; jede
    // Teilsumme ueber hoechstens ACHTUNG_C Positionen unter 2^24, in int32
    // exakt. Nur wenn alle Wahrscheinlichkeiten der Gruppe in [0, 65535]
    // liegen (sonst der Weg darunter); dieselbe ganze Zahl. Vorher rechnete
    // der Kern in int32 mit vier Produkten je Paar (25 k Token: 1,75 s).
    const bool tc = ausser_s == 0 && gruppe <= ACHTUNG_GRUPPE && d % 8 == 0 && d <= ACHTUNG_D &&
                    bis - von <= ACHTUNG_C && (int)blockDim.x % 32 == 0 &&
                    d / 8 <= PV_TC_JE * ((int)blockDim.x / 32);
    // Ein Bereich fuer beide Wege (die Haelften unten, die Bytes der Werte
    // hier), damit drei Fadengruppen je Multiprozessor Platz haben.
    __shared__ myl_i64 halb[8 * (ACHTUNG_D + 8)];
    if (tc) {
        unsigned int (*pv_vh)[ACHTUNG_D + 8] = (unsigned int (*)[ACHTUNG_D + 8])halb;
        unsigned int (*pv_vl)[ACHTUNG_D + 8] = (unsigned int (*)[ACHTUNG_D + 8])(halb + 4 * (ACHTUNG_D + 8));
        const int warp = f / 32;
        const int warps = (int)blockDim.x / 32;
        const int l = f % 32;
        const int gg = l / 4;
        const int t = l % 4;
        const int kacheln = d / 8;
        const int laenge = bis - von;
        // Hoechstens PV_TC_JE Kacheln zu 8 Dimensionen je Warp (Register);
        // alle Warps rufen die Bausteine gleich oft auf (der Nachbau
        // verlangt es), leere Kacheln mit Nullen.
        myl_i32 c1[PV_TC_JE][4];
        myl_i32 c2[PV_TC_JE][4];
        MYL_ABROLLEN
        for (int it = 0; it < PV_TC_JE; it++) {
            MYL_ABROLLEN
            for (int e = 0; e < 4; e++) {
                c1[it][e] = 0;
                c2[it][e] = 0;
            }
        }
        // Die Zeilen der Positionen des Abschnitts einmal in den gemeinsamen
        // Speicher (vorher je Wert erst die Wahl, dann der Wert: zwei
        // abhaengige Ladevorgaenge, die vier Positionen nacheinander).
        __shared__ int pv_zeile[ACHTUNG_C];
        for (int u = f; u < laenge; u += (int)blockDim.x) {
            pv_zeile[u] = idx ? idx[von + u] : von + u;
        }
        __syncthreads();
        for (int k0 = 0; k0 < laenge; k0 += 32) {
            // Die Werte von 32 Positionen in Bytes, je Wort vier Positionen;
            // die vier Ladevorgaenge ohne Verzweigung (hinter dem Ende die
            // erste Zeile, dann Null), also zugleich unterwegs.
            for (int u = f; u < 8 * d; u += (int)blockDim.x) {
                const int wq = u / d;
                const int i = u % d;
                myl_i32 vw[4];
                MYL_ABROLLEN
                for (int e = 0; e < 4; e++) {
                    const int pp = k0 + 4 * wq + e;
                    const int zeile = pv_zeile[pp < laenge ? pp : 0];
                    vw[e] = (myl_i32)vh[(myl_i64)zeile * d + i];
                }
                unsigned int hoch = 0;
                unsigned int tief = 0;
                MYL_ABROLLEN
                for (int e = 0; e < 4; e++) {
                    const myl_i32 x = k0 + 4 * wq + e < laenge ? vw[e] : 0;
                    hoch |= ((unsigned int)(x >> 8) & 0xffu) << (8 * e);
                    tief |= ((unsigned int)x & 0xffu) << (8 * e);
                }
                pv_vh[wq][i] = hoch;
                pv_vl[wq][i] = tief;
            }
            __syncthreads();
            // A: die Wahrscheinlichkeiten des Kopfes gg an den Positionen
            // k0 + 4t.. (a[0], a[1]) und k0 + 16 + 4t.. (a[2], a[3]).
            unsigned int a[4];
            for (int r = 0; r < 4; r += 2) {
                unsigned int hoch = 0;
                unsigned int tief = 0;
                for (int e = 0; e < 4; e++) {
                    const int pp = k0 + (r == 2 ? 16 : 0) + 4 * t + e;
                    const myl_i32 wv = (gg < gruppe && pp < laenge) ? ws[gg * ACHTUNG_C + pp] : 0;
                    hoch |= ((unsigned int)(wv >> 8) & 0xffu) << (8 * e);
                    tief |= ((unsigned int)wv & 0xffu) << (8 * e);
                }
                a[r] = hoch;
                a[r + 1] = tief;
            }
            MYL_ABROLLEN
            for (int it = 0; it < PV_TC_JE; it++) {
                const int nt = warp + it * warps;
                const bool da = nt < kacheln;
                unsigned int bh[2];
                unsigned int bl[2];
                bh[0] = da ? pv_vh[t][nt * 8 + gg] : 0u;
                bh[1] = da ? pv_vh[4 + t][nt * 8 + gg] : 0u;
                bl[0] = da ? pv_vl[t][nt * 8 + gg] : 0u;
                bl[1] = da ? pv_vl[4 + t][nt * 8 + gg] : 0u;
                myl_mma_vz<true, false>(c1[it], a, bh);
                myl_mma_vz<true, true>(c2[it], a, bl);
            }
            __syncthreads();
        }
        MYL_ABROLLEN
        for (int it = 0; it < PV_TC_JE; it++) {
            const int nt = warp + it * warps;
            if (nt < kacheln && gg < gruppe) {
                myl_i64* ziel = pv + ((myl_i64)(g * gruppe + gg) * abschnitte + c) * d + nt * 8 + 2 * t;
                ziel[0] = 65536 * (myl_i64)c1[it][0] + 256 * ((myl_i64)c1[it][2] + (myl_i64)c2[it][0]) +
                          (myl_i64)c2[it][2];
                ziel[1] = 65536 * (myl_i64)c1[it][1] + 256 * ((myl_i64)c1[it][3] + (myl_i64)c2[it][1]) +
                          (myl_i64)c2[it][3];
            }
        }
        return;
    }
    // Wahrscheinlichkeiten bis 2^16 mal int16 passen in int32 (auch
    // 65536 * -32768); sonst das Produkt in int64.
    const bool klein = frac <= 16;
    // ⚑ **Zwei Werte je Ladevorgang** (2026-12-16): Faden f nimmt die
    // Dimensionen 2q und 2q + 1 (q = f % (d/2)) mit einem Wort und jede
    // zweite Position (h = f / (d/2)); die beiden Haelften kommen am Ende
    // ueber den gemeinsamen Speicher zusammen. Doppelt so viel je Ladevorgang,
    // vier zugleich; ganze Summen, dieselbe Zahl.
    if ((d & 1) == 0 && d <= ACHTUNG_D && (int)blockDim.x >= d) {
        const int paare = d / 2;
        const int q2 = f % paare;
        const int h = f / paare;
        myl_i64 a0[ACHTUNG_GRUPPE];
        myl_i64 a1[ACHTUNG_GRUPPE];
        MYL_ABROLLEN
        for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
            a0[j] = 0;
            a1[j] = 0;
        }
        if (f < d) {
            if (klein && bis - von <= ACHTUNG_C) {
                // ⚑ **In int32, nach Bytes zerlegt** (2026-12-16): v = 256 vh
                // + vl (vh mit Vorzeichen, vl in [0, 255]); je Faden hoechstens
                // ACHTUNG_C / 2 = 128 Positionen und |w| <= 2^16 + 1, also
                // |sum w vh| <= 128 (2^16 + 1) 128 und sum w vl <= 128
                // (2^16 + 1) 255 < 2^31: exakt in int32, am Ende in int64
                // zusammengesetzt. Vorher je Produkt eine Addition in int64
                // (der Kern rechnete, statt zu lesen).
                myl_i32 h0[ACHTUNG_GRUPPE];
                myl_i32 l0[ACHTUNG_GRUPPE];
                myl_i32 h1[ACHTUNG_GRUPPE];
                myl_i32 l1[ACHTUNG_GRUPPE];
                MYL_ABROLLEN
                for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                    h0[j] = 0;
                    l0[j] = 0;
                    h1[j] = 0;
                    l1[j] = 0;
                }
#if defined(__CUDACC_RTC__)
#pragma unroll 4
#endif
                for (int p = von + h; p < bis; p += 2) {
                    const unsigned int wv = *(const unsigned int*)(vh + (myl_i64)(idx ? idx[p] : p) * d + 2 * q2);
                    const myl_i32 v0 = (myl_i32)(myl_i16)(wv & 0xffffu);
                    const myl_i32 v1 = (myl_i32)(myl_i16)(wv >> 16);
                    const myl_i32 v0h = v0 >> 8;
                    const myl_i32 v0l = v0 & 255;
                    const myl_i32 v1h = v1 >> 8;
                    const myl_i32 v1l = v1 & 255;
                    MYL_ABROLLEN
                    for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                        if (j < gruppe) {
                            const myl_i32 wj = ws[j * ACHTUNG_C + (p - von)];
                            h0[j] += wj * v0h;
                            l0[j] += wj * v0l;
                            h1[j] += wj * v1h;
                            l1[j] += wj * v1l;
                        }
                    }
                }
                MYL_ABROLLEN
                for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                    a0[j] = 256 * (myl_i64)h0[j] + (myl_i64)l0[j];
                    a1[j] = 256 * (myl_i64)h1[j] + (myl_i64)l1[j];
                }
            } else {
#if defined(__CUDACC_RTC__)
#pragma unroll 4
#endif
            for (int p = von + h; p < bis; p += 2) {
                const unsigned int wv = *(const unsigned int*)(vh + (myl_i64)(idx ? idx[p] : p) * d + 2 * q2);
                const myl_i32 v0 = (myl_i32)(myl_i16)(wv & 0xffffu);
                const myl_i32 v1 = (myl_i32)(myl_i16)(wv >> 16);
                MYL_ABROLLEN
                for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                    if (j < gruppe) {
                        const myl_i32 wj = ws[j * ACHTUNG_C + (p - von)];
                        a0[j] += klein ? (myl_i64)(wj * v0) : (myl_i64)wj * (myl_i64)v0;
                        a1[j] += klein ? (myl_i64)(wj * v1) : (myl_i64)wj * (myl_i64)v1;
                    }
                }
            }
            }
            if (h == 1) {
                MYL_ABROLLEN
                for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                    if (j < gruppe) {
                        halb[j * ACHTUNG_D + 2 * q2] = a0[j];
                        halb[j * ACHTUNG_D + 2 * q2 + 1] = a1[j];
                    }
                }
            }
        }
        __syncthreads();
        if (f < paare) {
            MYL_ABROLLEN
            for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                if (j < gruppe) {
                    myl_i64* ziel = pv + ((myl_i64)(g * gruppe + j) * abschnitte + c) * d + 2 * q2;
                    ziel[0] = a0[j] + halb[j * ACHTUNG_D + 2 * q2];
                    ziel[1] = a1[j] + halb[j * ACHTUNG_D + 2 * q2 + 1];
                }
            }
        }
        return;
    }
    for (int i = f; i < d; i += (int)blockDim.x) {
        myl_i64 a[ACHTUNG_GRUPPE];
        MYL_ABROLLEN
        for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
            a[j] = 0;
        }
        // ⚑ Vier Positionen je Durchgang (2026-12-16): vier Ladevorgaenge je
        // Faden zugleich unterwegs statt einer; bei 60 k Positionen las der
        // Kern V mit rund 320 GB/s. Ganze Summen, dieselbe Zahl.
#if defined(__CUDACC_RTC__)
#pragma unroll 4
#endif
        for (int p = von; p < bis; p++) {
            const myl_i32 vw = (myl_i32)vh[(myl_i64)(idx ? idx[p] : p) * d + i];
            MYL_ABROLLEN
            for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                if (j < gruppe) {
                    const myl_i32 wj = ws[j * ACHTUNG_C + (p - von)];
                    a[j] += klein ? (myl_i64)(wj * vw) : (myl_i64)wj * (myl_i64)vw;
                }
            }
        }
        MYL_ABROLLEN
        for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
            if (j < gruppe) {
                pv[((myl_i64)(g * gruppe + j) * abschnitte + c) * d + i] = a[j];
            }
        }
    }
}

MYL_KERN void myl_achtung_pv(const myl_i16* v, myl_i32* ablage, myl_i32* teile, int gruppe, int d, int n, int kap,
                             int frac, int C, int abschnitte) {
    myl_achtung_pv_rumpf(v, ablage, teile, gruppe, d, n, kap, frac, C, abschnitte);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_achtung_pv_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_achtung_pv_rumpf((const myl_i16*)e[0], (myl_i32*)e[1], (myl_i32*)e[2], (int)e[3], (int)e[4], (int)e[5],
                         (int)e[6], (int)e[7], (int)e[8], (int)e[9]);
}

MYL_GERAET void myl_achtung_summe_rumpf(const myl_i32* teile, myl_i16* aus, int d, int abschnitte, int frac) {
    const int h = (int)blockIdx.x;
    const int koepfe = (int)gridDim.x;
    const myl_i64* pv = (const myl_i64*)(teile + 2 * (myl_i64)koepfe * abschnitte);
    for (int i = (int)threadIdx.x; i < d; i += (int)blockDim.x) {
        myl_i64 summe = 0;
        for (int u = 0; u < abschnitte; u++) {
            summe += pv[((myl_i64)h * abschnitte + u) * d + i];
        }
        aus[(myl_i64)h * d + i] = klemmen16(rr64(summe, frac));
    }
}

MYL_KERN void myl_achtung_summe(const myl_i32* teile, myl_i16* aus, int d, int abschnitte, int frac) {
    myl_achtung_summe_rumpf(teile, aus, d, abschnitte, frac);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_achtung_summe_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_achtung_summe_rumpf((const myl_i32*)e[0], (myl_i16*)e[1], (int)e[2], (int)e[3], (int)e[4]);
}

MYL_KERN void myl_aufmerksamkeit(const myl_i16* q, const myl_i16* k, const myl_i16* v, const myl_i16* lut,
                                 myl_i32* ablage, myl_i16* aus, int q_zeile, int gruppe, int d, int n, int kap,
                                 int mult, int punkt_schieb, int laenge, int lut_schieb, int frac) {
    myl_aufmerksamkeit_rumpf(q, k, v, lut, ablage, aus, q_zeile, gruppe, d, n, kap, mult, punkt_schieb, laenge,
                             lut_schieb, frac);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_aufmerksamkeit_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_aufmerksamkeit_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i16*)e[2], (const myl_i16*)e[3],
                             (myl_i32*)e[4], (myl_i16*)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10],
                             (int)e[11], (int)e[12], (int)e[13], (int)e[14], (int)e[15]);
}

// ⚑ **Residual und Norm in einem Start** (2026-12-13), eine Fadengruppe:
// erst, falls `misch`, das Gemisch wie `myl_mischen` (k Ausgaben ab `b`, ihre
// Gewichte, der geteilte Experte mal sigmoid seines Tors), sonst `b` selbst;
// dann die Residualaddition wie `myl_residual` nach `r_aus`; dann, falls
// `mit_norm`, `rmsnorm_kern` ueber `r_aus` mit der Eingangsskala `fo` je
// Kanal (die Skala, auf die das Residual eben geschrieben hat) nach `n_aus`.
// Atomar addieren und den Speicher ordnen: auf der Karte die Befehle der
// Karte, im Nachbau die von GCC (die Gruppen laufen dort nacheinander).
MYL_GERAET unsigned int myl_atomar_plus(unsigned int* p, unsigned int v) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    return atomicAdd(p, v);
#else
    return __atomic_fetch_add(p, v, __ATOMIC_SEQ_CST);
#endif
}

MYL_GERAET myl_u64 myl_atomar_plus64(myl_u64* p, myl_u64 v) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    return atomicAdd((unsigned long long*)p, (unsigned long long)v);
#else
    return __atomic_fetch_add(p, v, __ATOMIC_SEQ_CST);
#endif
}

MYL_GERAET void myl_zaun() {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    __threadfence();
#else
    __atomic_thread_fence(__ATOMIC_SEQ_CST);
#endif
}

MYL_GERAET void myl_atomar_max(myl_i32* p, myl_i32 v) {
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    atomicMax((int*)p, (int)v);
#else
    myl_i32 alt = __atomic_load_n(p, __ATOMIC_SEQ_CST);
    while (alt < v && !__atomic_compare_exchange_n(p, &alt, v, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)) {
    }
#endif
}

// ── Die Aufmerksamkeit in Kacheln (2026-12-14, sehr langer Kontext) ──────
//
// Wie `myl_aufmerksamkeit` fuer `tokens` Abfragen zugleich (der Vorlauf), je
// Token eine Zeile in `zeilen`: q, Ablage (je Kopf `kap` int32), Hilfe, Ziel,
// n (Positionen dieses Tokens). Die Hilfe haelt je Kopf das Groesste (int32),
// die Summe der Exponenten (uint32) und je Kopf und Dimension die Summe
// Wahrscheinlichkeit mal Wert (int64); `myl_kachel_summe` stellt sie danach
// zurueck (Groesstes ganz unten, Summen null).
//
// Vier Starts: Punkte (Gitter KV-Koepfe, Abschnitte zu `KA_C` Positionen,
// Kacheln zu `KA_T` Token; eine Fadengruppe laedt ihren Abschnitt der
// Schluessel einmal und rechnet ihn fuer alle Token und Abfragekoepfe ihrer
// Kachel, wie `myl_achtung_punkte` mit `dp4a`), Exponenten, P mal V (ebenso
// gekachelt) und die Summe. Groesstes (`atomicMax`), Summe modulo 2^32 und
// die int64-Summen (`atomicAdd`) haengen nicht an der Reihenfolge: dieselben
// Zahlen wie `myl_aufmerksamkeit` je Token. Grenzen (prueft der Aufrufer):
// hoechstens `KA_KOEPFE` Abfragekoepfe, `ACHTUNG_GRUPPE` je KV-Kopf,
// `ACHTUNG_D` Werte je Kopf (durch vier teilbar).
#define KA_C 32
#define KA_T 4
#define KA_PV 256
#define KA_KOEPFE 32
#define KA_ZEILE 5

MYL_GERAET myl_i32* ka_groesstes(myl_u64 hilfe) {
    return (myl_i32*)hilfe;
}
MYL_GERAET unsigned int* ka_summe(myl_u64 hilfe) {
    return (unsigned int*)(hilfe + 4 * KA_KOEPFE);
}
MYL_GERAET myl_u64* ka_pv(myl_u64 hilfe) {
    return (myl_u64*)(hilfe + 8 * KA_KOEPFE);
}
// Die zerlegten Abfragen (`myl_tc_q`): je Kopf `ACHTUNG_D / 2` Woerter, hoch
// und tief in der Lage `tc_lage`; danach je Kopf das feste Glied (int64).
MYL_GERAET unsigned int* ka_qb(myl_u64 hilfe) {
    return (unsigned int*)(hilfe + 8 * KA_KOEPFE + 8 * KA_KOEPFE * ACHTUNG_D);
}
MYL_GERAET myl_i64* ka_qk(myl_u64 hilfe) {
    return (myl_i64*)(hilfe + 8 * KA_KOEPFE + 8 * KA_KOEPFE * ACHTUNG_D + 4 * KA_KOEPFE * (ACHTUNG_D / 2));
}

MYL_KERN void myl_kachel_punkte(const myl_u64* zeilen, const myl_i16* k, int tokens, int gruppe, int d, int kap,
                                int q_zeile, int mult, int punkt_schieb) {
    __shared__ unsigned int kh_s[KA_C][ACHTUNG_D / 4 + 1];
    __shared__ unsigned int kl_s[KA_C][ACHTUNG_D / 4 + 1];
    __shared__ unsigned int qh_s[KA_T][ACHTUNG_GRUPPE][ACHTUNG_D / 4];
    __shared__ unsigned int ql_s[KA_T][ACHTUNG_GRUPPE][ACHTUNG_D / 4];
    __shared__ myl_i64 qk_s[KA_T][ACHTUNG_GRUPPE];
    __shared__ myl_i64 sk_s[KA_C];
    const int g = (int)blockIdx.x;
    const int p0 = (int)blockIdx.y * KA_C;
    const int u0 = (int)blockIdx.z * KA_T;
    const int f = (int)threadIdx.x;
    const int worte = d / 4;
    const unsigned int eins = 0x01010101u;
    int nmax = 0;
    for (int uu = 0; uu < KA_T; uu++) {
        if (u0 + uu < tokens) {
            const int nu = (int)zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 4];
            nmax = nu > nmax ? nu : nmax;
        }
    }
    if (p0 >= nmax) {
        return;
    }
    const myl_i16* kh = k + (myl_i64)g * kap * d;
    for (int t = f; t < KA_C * worte; t += (int)blockDim.x) {
        const int pp = t / worte;
        const int w = t % worte;
        myl_i32 xv[4] = {0, 0, 0, 0};
        if (p0 + pp < nmax) {
            mv_x4(kh + (myl_i64)(p0 + pp) * d, 4 * w, xv);
        }
        zerlegen4(xv, &kh_s[pp][w], &kl_s[pp][w]);
    }
    for (int t = f; t < KA_T * gruppe * worte; t += (int)blockDim.x) {
        const int uu = t / (gruppe * worte);
        const int j = (t / worte) % gruppe;
        const int w = t % worte;
        myl_i32 xv[4] = {0, 0, 0, 0};
        if (u0 + uu < tokens) {
            const myl_i16* qu = (const myl_i16*)zeilen[(myl_i64)(u0 + uu) * KA_ZEILE];
            mv_x4(qu + (myl_i64)(g * gruppe + j) * q_zeile, 4 * w, xv);
        }
        zerlegen4(xv, &qh_s[uu][j][w], &ql_s[uu][j][w]);
    }
    __syncthreads();
    if (f < KA_C) {
        myl_i32 sh = 0;
        myl_i32 sl = 0;
        for (int w = 0; w < worte; w++) {
            sh = myl_dp4a(kh_s[f][w], eins, sh);
            sl = myl_dp4a(kl_s[f][w], eins, sl);
        }
        sk_s[f] = 32768 * (myl_i64)sh + 128 * (myl_i64)sl;
    }
    if (f < KA_T * gruppe) {
        const int uu = f / gruppe;
        const int j = f % gruppe;
        myl_i32 sh = 0;
        myl_i32 sl = 0;
        for (int w = 0; w < worte; w++) {
            sh = myl_dp4a(qh_s[uu][j][w], eins, sh);
            sl = myl_dp4a(ql_s[uu][j][w], eins, sl);
        }
        qk_s[uu][j] = 32768 * (myl_i64)sh + 128 * (myl_i64)sl + 16384 * (myl_i64)d;
    }
    __syncthreads();
    // Bahn = Position im Abschnitt, Warp = (Token der Kachel, Haelfte der Koepfe).
    const int bahn = f % 32;
    const int warp = f / 32;
    const int uu = warp / 2;
    const int j0 = (warp % 2) * (ACHTUNG_GRUPPE / 2);
    const int u = u0 + uu;
    const int p = p0 + bahn;
    const int nu = u < tokens ? (int)zeilen[(myl_i64)u * KA_ZEILE + 4] : 0;
    const bool gueltig = p < nu;
    myl_i32 hh[ACHTUNG_GRUPPE / 2];
    myl_i32 hl[ACHTUNG_GRUPPE / 2];
    myl_i32 lh[ACHTUNG_GRUPPE / 2];
    myl_i32 ll[ACHTUNG_GRUPPE / 2];
    MYL_ABROLLEN
    for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
        hh[jj] = 0;
        hl[jj] = 0;
        lh[jj] = 0;
        ll[jj] = 0;
    }
    if (uu < KA_T) {
        for (int w = 0; w < worte; w++) {
            const unsigned int a = kh_s[bahn][w];
            const unsigned int b = kl_s[bahn][w];
            MYL_ABROLLEN
            for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
                if (j0 + jj < gruppe) {
                    const unsigned int qa = qh_s[uu][j0 + jj][w];
                    const unsigned int qb = ql_s[uu][j0 + jj][w];
                    hh[jj] = myl_dp4a(qa, a, hh[jj]);
                    hl[jj] = myl_dp4a(qa, b, hl[jj]);
                    lh[jj] = myl_dp4a(qb, a, lh[jj]);
                    ll[jj] = myl_dp4a(qb, b, ll[jj]);
                }
            }
        }
    }
    MYL_ABROLLEN
    for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
        const int j = j0 + jj;
        myl_i64 m = -2147483647 - 1;
        if (gueltig && j < gruppe) {
            const myl_i64 s = 65536 * (myl_i64)hh[jj] + 256 * ((myl_i64)hl[jj] + (myl_i64)lh[jj]) +
                              (myl_i64)ll[jj] + qk_s[uu][j] + sk_s[bahn];
            const myl_i32 wert = abschneiden32((myl_i128)rr64(s * (myl_i64)mult, punkt_schieb));
            myl_i32* w = (myl_i32*)zeilen[(myl_i64)u * KA_ZEILE + 1];
            w[(myl_i64)(g * gruppe + j) * kap + p] = wert;
            m = wert;
        }
        for (int weite = 16; weite > 0; weite /= 2) {
            const myl_i64 o = myl_tausch(m, weite);
            m = o > m ? o : m;
        }
        if (bahn == 0 && u < tokens && j < gruppe && p0 < nu) {
            myl_atomar_max(ka_groesstes(zeilen[(myl_i64)u * KA_ZEILE + 2]) + g * gruppe + j, (myl_i32)m);
        }
    }
}

// ⚑ **Die Punkte in Kacheln auf den Tensor Cores** (`myl_mma_s8`): wie
// `myl_kachel_punkte`, aber je Fadengruppe 16 Token mal 8 Abfragekoepfe (128
// Zeilen, Zeile 16 w + g des Warps w ist Token u0 + 2 w, Zeile 16 w + g + 8
// Token u0 + 2 w + 1, beide Kopf g) mal 32 Positionen. q und k in Bytes
// zerlegt (x = 256 hoch + tief + 128): HH, HL + LH und LL in int32 ueber
// hoechstens 256 Werte (unter 2^23), die festen Glieder je Zeile und je
// Position wie dort; dieselbe ganze Zahl. Die Fragmente kommen unmittelbar
// aus dem Speicher (A: 4 Werte einer Zeile, B: 4 Werte einer Position).
// Grenzen: `d` durch 32 teilbar, hoechstens 8 Abfragekoepfe je KV-Kopf.
#define TC_T 16
#define TC_C 32
#define TC_PT 4
// ⚑ **Fragmente am Stueck** (2026-12-14): je Schritt zu 32 Werten braucht
// Bahn t die Bytewoerter w0 = 8 s + t und w1 = 8 s + 4 + t, hoch und tief.
// Abfragen (`ka_qb`) und Schluessel (gemeinsamer Speicher) liegen deshalb als
// 16 Byte {hoch w0, hoch w1, tief w0, tief w1} an Stelle 4 s + t: ein Zugriff
// zu 128 Bit statt vier zu 32 (vorher war `myl_tc_punkte` an diesen
// Ladevorgaengen gebunden, die Tensor Cores zu 29 % beschaeftigt).
struct alignas(16) MylW4 {
    unsigned int x;
    unsigned int y;
    unsigned int z;
    unsigned int w;
};
// Das Wort `w` in dieser Lage: Index des hohen Teils (der tiefe 2 dahinter).
MYL_GERAET int tc_lage(int w) {
    return ((w / 8) * 4 + (w % 4)) * 4 + (w % 8) / 4;
}
// Die Abfragen eines Tokens einmal zerlegt in seine Hilfe (`ka_qb`, `ka_qk`):
// Gitter (Koepfe, 1, Token), `d / 4` Faeden (eine Zweierpotenz, hoechstens
// 64); das feste Glied 32768 sum hoch + 128 sum tief + 16384 d.
MYL_KERN void myl_tc_q(const myl_u64* zeilen, int d, int q_zeile) {
    __shared__ myl_i64 baum[ACHTUNG_D / 4];
    const int h = (int)blockIdx.x;
    const int u = (int)blockIdx.z;
    const int f = (int)threadIdx.x;
    const int worte = d / 4;
    const myl_u64 hilfe = zeilen[(myl_i64)u * KA_ZEILE + 2];
    const myl_i16* q = (const myl_i16*)zeilen[(myl_i64)u * KA_ZEILE] + (myl_i64)h * q_zeile;
    unsigned int* qb = ka_qb(hilfe) + (myl_i64)h * (ACHTUNG_D / 2);
    myl_i64 teil = 0;
    if (f < worte) {
        myl_i32 x[4];
        mv_x4(q, 4 * f, x);
        unsigned int hoch;
        unsigned int tief;
        zerlegen4(x, &hoch, &tief);
        qb[tc_lage(f)] = hoch;
        qb[tc_lage(f) + 2] = tief;
        teil = 32768 * (myl_i64)myl_dp4a(hoch, 0x01010101u, 0) + 128 * (myl_i64)myl_dp4a(tief, 0x01010101u, 0);
    }
    baum[f] = teil;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            baum[f] += baum[f + weite];
        }
        __syncthreads();
    }
    if (f == 0) {
        ka_qk(hilfe)[h] = baum[0] + 16384 * (myl_i64)d;
    }
}

MYL_KERN void myl_tc_punkte(const myl_u64* zeilen, const myl_i16* k, int tokens, int gruppe, int d, int kap,
                            int q_zeile, int mult, int punkt_schieb) {
    // ⚑ Die Schluessel eines Abschnitts zerlegt die Fadengruppe einmal
    // gemeinsam in den gemeinsamen Speicher; die Abfragen liegen schon
    // zerlegt in der Hilfe jedes Tokens (`myl_tc_q`). Vorher zerlegte jeder
    // Warp dieselben Schluessel und jede Fadengruppe ihre 128 Abfragen neu.
    // Je Position `ACHTUNG_D / 8` Stuecke zu 16 Byte (`tc_lage`) und 4 als
    // Polster: die Zeilen zweier Gruppen liegen dann in verschiedenen Baenken.
    __shared__ MylW4 ks[TC_C][ACHTUNG_D / 8 + 4];
    __shared__ myl_i64 sk_s[TC_C];
    (void)q_zeile;
    // ⚑ Reihenfolge der Bloecke (2026-12-14): zuerst die Token-Kacheln
    // desselben Abschnitts, dann die KV-Koepfe, dann die Abschnitte; so kommen
    // die Schluessel eines Abschnitts einmal aus dem Speicher, die (kleinen)
    // zerlegten Abfragen aus dem L2.
    int lin = (int)blockIdx.x + (int)gridDim.x * ((int)blockIdx.y + (int)gridDim.y * (int)blockIdx.z);
    const int u0 = (lin % (int)gridDim.z) * TC_T;
    lin /= (int)gridDim.z;
    const int G = lin % (int)gridDim.x;
    const int p_basis = (lin / (int)gridDim.x) * TC_C * TC_PT;
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int t = l % 4;
    const int worte = d / 4;
    const unsigned int eins = 0x01010101u;
    int nmax = 0;
    for (int uu = 0; uu < TC_T; uu++) {
        if (u0 + uu < tokens) {
            const int nu = (int)zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 4];
            nmax = nu > nmax ? nu : nmax;
        }
    }
    if (p_basis >= nmax) {
        return;
    }
    myl_i64 m_a = -2147483647 - 1;
    myl_i64 m_b = -2147483647 - 1;
    // ⚑ `TC_PT` Abschnitte zu `TC_C` Positionen je Fadengruppe (2026-12-14):
    // die zerlegten Abfragen (64 KB je Gruppe) bleiben im L1, statt fuer je 32
    // Positionen neu zu kommen.
    for (int pt = 0; pt < TC_PT; pt++) {
    const int p0 = p_basis + pt * TC_C;
    if (p0 >= nmax) {
        break;
    }
    __syncthreads();
    const myl_i16* kh = k + (myl_i64)G * kap * d;
    for (int z = f; z < TC_C * worte; z += (int)blockDim.x) {
        const int pp = z / worte;
        const int w = z % worte;
        myl_i32 x[4] = {0, 0, 0, 0};
        if (p0 + pp < nmax) {
            mv_x4(kh + (myl_i64)(p0 + pp) * d, 4 * w, x);
        }
        unsigned int hoch;
        unsigned int tief;
        zerlegen4(x, &hoch, &tief);
        unsigned int* r = (unsigned int*)&ks[pp][0];
        r[tc_lage(w)] = hoch;
        r[tc_lage(w) + 2] = tief;
    }
    __syncthreads();
    if (f < TC_C) {
        myl_i32 sh = 0;
        myl_i32 sl = 0;
        for (int j = 0; j < worte / 2; j++) {
            const MylW4 r = ks[f][j];
            sh = myl_dp4a(r.y, eins, myl_dp4a(r.x, eins, sh));
            sl = myl_dp4a(r.w, eins, myl_dp4a(r.z, eins, sl));
        }
        sk_s[f] = 32768 * (myl_i64)sh + 128 * (myl_i64)sl;
    }
    __syncthreads();
    const int u_a = u0 + 2 * warp;
    const int u_b = u_a + 1;
    const bool kopf = g < gruppe;
    const unsigned int* qa = (u_a < tokens && kopf) ? ka_qb(zeilen[(myl_i64)u_a * KA_ZEILE + 2]) +
                                                          (myl_i64)(G * gruppe + g) * (ACHTUNG_D / 2)
                                                    : (const unsigned int*)0;
    const unsigned int* qbz = (u_b < tokens && kopf) ? ka_qb(zeilen[(myl_i64)u_b * KA_ZEILE + 2]) +
                                                           (myl_i64)(G * gruppe + g) * (ACHTUNG_D / 2)
                                                     : (const unsigned int*)0;
    myl_i32 hh[4][4];
    myl_i32 mi[4][4];
    myl_i32 ll[4][4];
    MYL_ABROLLEN
    for (int nt = 0; nt < 4; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            hh[nt][r] = 0;
            mi[nt][r] = 0;
            ll[nt][r] = 0;
        }
    }
    for (int k0 = 0; k0 < worte; k0 += 8) {
        unsigned int ah[4];
        unsigned int al[4];
        const int stk = (k0 / 8) * 4 + t;
        const MylW4 null4 = {0u, 0u, 0u, 0u};
        const MylW4 q4a = qa ? ((const MylW4*)qa)[stk] : null4;
        const MylW4 q4b = qbz ? ((const MylW4*)qbz)[stk] : null4;
        ah[0] = q4a.x;
        ah[2] = q4a.y;
        al[0] = q4a.z;
        al[2] = q4a.w;
        ah[1] = q4b.x;
        ah[3] = q4b.y;
        al[1] = q4b.z;
        al[3] = q4b.w;
        // Zerlegte Nullen sind keine Nullen (tief -128): ausserhalb der
        // Zeilen die Bytes der Null.
        if (!qa) {
            al[0] = 0x80808080u;
            al[2] = 0x80808080u;
        }
        if (!qbz) {
            al[1] = 0x80808080u;
            al[3] = 0x80808080u;
        }
        MYL_ABROLLEN
        for (int nt = 0; nt < 4; nt++) {
            unsigned int bh[2];
            unsigned int bl[2];
            const MylW4 k4 = ks[8 * nt + g][stk];
            bh[0] = k4.x;
            bh[1] = k4.y;
            bl[0] = k4.z;
            bl[1] = k4.w;
            myl_mma_s8(hh[nt], ah, bh);
            myl_mma_s8(mi[nt], ah, bl);
            myl_mma_s8(mi[nt], al, bh);
            myl_mma_s8(ll[nt], al, bl);
        }
    }
    const myl_i64 qk_a = qa ? ka_qk(zeilen[(myl_i64)u_a * KA_ZEILE + 2])[G * gruppe + g] : 0;
    const myl_i64 qk_b = qbz ? ka_qk(zeilen[(myl_i64)u_b * KA_ZEILE + 2])[G * gruppe + g] : 0;
    const int n_a = u_a < tokens ? (int)zeilen[(myl_i64)u_a * KA_ZEILE + 4] : 0;
    const int n_b = u_b < tokens ? (int)zeilen[(myl_i64)u_b * KA_ZEILE + 4] : 0;
    MYL_ABROLLEN
    for (int nt = 0; nt < 4; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            const int spalte = 2 * t + (r & 1);
            const bool unten = r >= 2;
            const int p = p0 + 8 * nt + spalte;
            const int u = unten ? u_b : u_a;
            const int nu = unten ? n_b : n_a;
            if (kopf && u < tokens && p < nu) {
                const myl_i64 s = 65536 * (myl_i64)hh[nt][r] + 256 * (myl_i64)mi[nt][r] + (myl_i64)ll[nt][r] +
                                  (unten ? qk_b : qk_a) + sk_s[8 * nt + spalte];
                const myl_i32 wert = abschneiden32((myl_i128)rr64(s * (myl_i64)mult, punkt_schieb));
                myl_i32* w = (myl_i32*)zeilen[(myl_i64)u * KA_ZEILE + 1];
                w[(myl_i64)(G * gruppe + g) * kap + p] = wert;
                if (unten) {
                    m_b = wert > m_b ? wert : m_b;
                } else {
                    m_a = wert > m_a ? wert : m_a;
                }
            }
        }
    }
    }
    const int u_a = u0 + 2 * warp;
    const int u_b = u_a + 1;
    const bool kopf = g < gruppe;
    const int n_a = u_a < tokens ? (int)zeilen[(myl_i64)u_a * KA_ZEILE + 4] : 0;
    const int n_b = u_b < tokens ? (int)zeilen[(myl_i64)u_b * KA_ZEILE + 4] : 0;
    for (int weite = 1; weite < 4; weite *= 2) {
        const myl_i64 oa = myl_tausch(m_a, weite);
        const myl_i64 ob = myl_tausch(m_b, weite);
        m_a = oa > m_a ? oa : m_a;
        m_b = ob > m_b ? ob : m_b;
    }
    if (t == 0 && kopf) {
        if (u_a < tokens && p_basis < n_a) {
            myl_atomar_max(ka_groesstes(zeilen[(myl_i64)u_a * KA_ZEILE + 2]) + G * gruppe + g, (myl_i32)m_a);
        }
        if (u_b < tokens && p_basis < n_b) {
            myl_atomar_max(ka_groesstes(zeilen[(myl_i64)u_b * KA_ZEILE + 2]) + G * gruppe + g, (myl_i32)m_b);
        }
    }
}

// `schreiben` 0: nur die Summe (die Normierung bildet die Exponenten aus den
// Punkten neu, `myl_kachel_norm`), sonst auch die Exponenten in die Ablage.
MYL_KERN void myl_kachel_exp(const myl_u64* zeilen, const myl_i16* lut, int kap, int laenge, int lut_schieb,
                             int schreiben) {
    __shared__ myl_i32 geteilt[KW_HOECHSTENS];
    const int h = (int)blockIdx.x;
    const int u = (int)blockIdx.z;
    const int f = (int)threadIdx.x;
    const int n = (int)zeilen[(myl_i64)u * KA_ZEILE + 4];
    const int von = (int)blockIdx.y * 4 * (int)blockDim.x;
    if (von >= n) {
        return;
    }
    const int bis = von + 4 * (int)blockDim.x < n ? von + 4 * (int)blockDim.x : n;
    const myl_u64 hilfe = zeilen[(myl_i64)u * KA_ZEILE + 2];
    myl_i32* w = (myl_i32*)zeilen[(myl_i64)u * KA_ZEILE + 1] + (myl_i64)h * kap;
    const myl_i32 m = ka_groesstes(hilfe)[h];
    const myl_i32 lut_eins = (myl_i32)lut[0];
    myl_i32 teil = 0;
    for (int p = von + f; p < bis; p += (int)blockDim.x) {
        const myl_i32 e = exp_nach(saett_minus32(m, w[p]), lut, laenge, lut_schieb, lut_eins);
        if (schreiben) {
            w[p] = e;
        }
        teil = plus32(teil, e);
    }
    geteilt[f] = teil;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            geteilt[f] = plus32(geteilt[f], geteilt[f + weite]);
        }
        __syncthreads();
    }
    if (f == 0) {
        myl_atomar_plus(ka_summe(hilfe) + h, (unsigned int)geteilt[0]);
    }
}

MYL_KERN void myl_kachel_pv(const myl_u64* zeilen, const myl_i16* v, int tokens, int gruppe, int d, int kap, int frac) {
    __shared__ myl_i32 ws[KA_T][ACHTUNG_GRUPPE][KA_C];
    const int g = (int)blockIdx.x;
    const int p0 = (int)blockIdx.y * KA_PV;
    const int u0 = (int)blockIdx.z * KA_T;
    const int f = (int)threadIdx.x;
    int nmax = 0;
    for (int uu = 0; uu < KA_T; uu++) {
        if (u0 + uu < tokens) {
            const int nu = (int)zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 4];
            nmax = nu > nmax ? nu : nmax;
        }
    }
    if (p0 >= nmax) {
        return;
    }
    const myl_i16* vh = v + (myl_i64)g * kap * d;
    const myl_i32 eins = (myl_i32)1 << frac;
    // Wahrscheinlichkeiten bis 2^16 mal int16 passen in int32.
    const bool klein = frac <= 16;
    myl_i64 a[KA_T][ACHTUNG_GRUPPE];
    MYL_ABROLLEN
    for (int uu = 0; uu < KA_T; uu++) {
        MYL_ABROLLEN
        for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
            a[uu][j] = 0;
        }
    }
    const int ende = p0 + KA_PV < nmax ? p0 + KA_PV : nmax;
    for (int q0 = p0; q0 < ende; q0 += KA_C) {
        // Die Wahrscheinlichkeiten dieses Stuecks, wie `myl_aufmerksamkeit`.
        for (int t = f; t < KA_T * ACHTUNG_GRUPPE * KA_C; t += (int)blockDim.x) {
            const int uu = t / (ACHTUNG_GRUPPE * KA_C);
            const int j = (t / KA_C) % ACHTUNG_GRUPPE;
            const int pp = t % KA_C;
            const int u = u0 + uu;
            const int p = q0 + pp;
            myl_i32 wert = 0;
            if (u < tokens && j < gruppe) {
                const int n = (int)zeilen[(myl_i64)u * KA_ZEILE + 4];
                if (p < n) {
                    const int h = g * gruppe + j;
                    const myl_i32 s = (myl_i32)ka_summe(zeilen[(myl_i64)u * KA_ZEILE + 2])[h];
                    if (s == 0) {
                        const myl_i32 basis = eins / n;
                        const myl_i32 rest = eins - basis * n;
                        wert = basis + (p < rest ? 1 : 0);
                    } else {
                        const myl_i32* w = (const myl_i32*)zeilen[(myl_i64)u * KA_ZEILE + 1] + (myl_i64)h * kap;
                        const myl_i32 num = mal32(w[p], eins);
                        const myl_i32 qq = num / s;
                        const myl_i32 r = num % s;
                        const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
                        const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
                        if (doppelt > nenner || (doppelt == nenner && (qq & 1) != 0)) {
                            wert = ((num > 0) == (s > 0)) ? qq + 1 : qq - 1;
                        } else {
                            wert = qq;
                        }
                    }
                }
            }
            ws[uu][j][pp] = wert;
        }
        __syncthreads();
        for (int i = f; i < d; i += (int)blockDim.x) {
            const int bis = q0 + KA_C < ende ? q0 + KA_C : ende;
            for (int p = q0; p < bis; p++) {
                const myl_i32 vw = (myl_i32)vh[(myl_i64)p * d + i];
                MYL_ABROLLEN
                for (int uu = 0; uu < KA_T; uu++) {
                    MYL_ABROLLEN
                    for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                        const myl_i32 wj = ws[uu][j][p - q0];
                        a[uu][j] += klein ? (myl_i64)(wj * vw) : (myl_i64)wj * (myl_i64)vw;
                    }
                }
            }
        }
        __syncthreads();
    }
    for (int i = f; i < d; i += (int)blockDim.x) {
        MYL_ABROLLEN
        for (int uu = 0; uu < KA_T; uu++) {
            if (u0 + uu >= tokens) {
                continue;
            }
            myl_u64* pv = ka_pv(zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 2]);
            MYL_ABROLLEN
            for (int j = 0; j < ACHTUNG_GRUPPE; j++) {
                if (j < gruppe && a[uu][j] != 0) {
                    myl_atomar_plus64(pv + (myl_i64)(g * gruppe + j) * d + i, (myl_u64)a[uu][j]);
                }
            }
        }
    }
}

// ⚑ **P mal V mit `dp4a`** (Wahrscheinlichkeiten mit hoechstens 14 Bit, also
// bis 16384; der Aufrufer prueft das): je vier Positionen w und v in Bytes
// zerlegt (`zerlegen4`: x = 256 * hoch + tief + 128), dann je Position
//   w v = 65536 wh vh + 256 (wh vl + wl vh) + wl vl
//       + (32768 wh + 128 wl) + (32768 vh + 128 vl + 16384),
// das erste Glied je Token und Kopf, das zweite nur je Token und Kopf, das
// dritte nur je Dimension. Fuer w = 0 (Maske, Rest des Abschnitts) geht die
// Zerlegung exakt auf null auf. Je Stueck zu `KA_C` Positionen die Teile in
// int32 (unter 2^20), dann in int64: dieselbe Summe wie `myl_kachel_pv`.
// 512 Faeden: Dimension `f % 256`, Haelfte der Abfragekoepfe `f / 256`.
MYL_KERN void myl_kachel_pv4(const myl_u64* zeilen, const myl_i16* v, int tokens, int gruppe, int d, int kap, int frac) {
    __shared__ myl_i32 ws[KA_T][ACHTUNG_GRUPPE][KA_C];
    __shared__ unsigned int wh_s[KA_T][ACHTUNG_GRUPPE][KA_C / 4];
    __shared__ unsigned int wl_s[KA_T][ACHTUNG_GRUPPE][KA_C / 4];
    __shared__ myl_i64 wk_s[KA_T][ACHTUNG_GRUPPE];
    const int g = (int)blockIdx.x;
    const int p0 = (int)blockIdx.y * KA_PV;
    const int u0 = (int)blockIdx.z * KA_T;
    const int f = (int)threadIdx.x;
    const int nb = (int)blockDim.x;
    const unsigned int eins8 = 0x01010101u;
    int nmax = 0;
    for (int uu = 0; uu < KA_T; uu++) {
        if (u0 + uu < tokens) {
            const int nu = (int)zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 4];
            nmax = nu > nmax ? nu : nmax;
        }
    }
    if (p0 >= nmax) {
        return;
    }
    const myl_i16* vh = v + (myl_i64)g * kap * d;
    const myl_i32 eins = (myl_i32)1 << frac;
    const int i = f % ACHTUNG_D;
    const int j0 = (f / ACHTUNG_D) * (ACHTUNG_GRUPPE / 2);
    myl_i64 a[KA_T][ACHTUNG_GRUPPE / 2];
    MYL_ABROLLEN
    for (int uu = 0; uu < KA_T; uu++) {
        MYL_ABROLLEN
        for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
            a[uu][jj] = 0;
        }
    }
    const int ende = p0 + KA_PV < nmax ? p0 + KA_PV : nmax;
    for (int q0 = p0; q0 < ende; q0 += KA_C) {
        for (int t = f; t < KA_T * ACHTUNG_GRUPPE * KA_C; t += nb) {
            const int uu = t / (ACHTUNG_GRUPPE * KA_C);
            const int j = (t / KA_C) % ACHTUNG_GRUPPE;
            const int pp = t % KA_C;
            const int u = u0 + uu;
            const int p = q0 + pp;
            myl_i32 wert = 0;
            if (u < tokens && j < gruppe && p < ende) {
                const int n = (int)zeilen[(myl_i64)u * KA_ZEILE + 4];
                if (p < n) {
                    const int h = g * gruppe + j;
                    const myl_i32 s = (myl_i32)ka_summe(zeilen[(myl_i64)u * KA_ZEILE + 2])[h];
                    if (s == 0) {
                        const myl_i32 basis = eins / n;
                        const myl_i32 rest = eins - basis * n;
                        wert = basis + (p < rest ? 1 : 0);
                    } else {
                        const myl_i32* w = (const myl_i32*)zeilen[(myl_i64)u * KA_ZEILE + 1] + (myl_i64)h * kap;
                        const myl_i32 num = mal32(w[p], eins);
                        const myl_i32 qq = num / s;
                        const myl_i32 r = num % s;
                        const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
                        const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
                        if (doppelt > nenner || (doppelt == nenner && (qq & 1) != 0)) {
                            wert = ((num > 0) == (s > 0)) ? qq + 1 : qq - 1;
                        } else {
                            wert = qq;
                        }
                    }
                }
            }
            ws[uu][j][pp] = wert;
        }
        __syncthreads();
        for (int t = f; t < KA_T * ACHTUNG_GRUPPE * (KA_C / 4); t += nb) {
            const int uu = t / (ACHTUNG_GRUPPE * (KA_C / 4));
            const int j = (t / (KA_C / 4)) % ACHTUNG_GRUPPE;
            const int wq = t % (KA_C / 4);
            const myl_i32 x[4] = {ws[uu][j][4 * wq], ws[uu][j][4 * wq + 1], ws[uu][j][4 * wq + 2], ws[uu][j][4 * wq + 3]};
            zerlegen4(x, &wh_s[uu][j][wq], &wl_s[uu][j][wq]);
        }
        __syncthreads();
        if (f < KA_T * ACHTUNG_GRUPPE) {
            const int uu = f / ACHTUNG_GRUPPE;
            const int j = f % ACHTUNG_GRUPPE;
            myl_i32 sh = 0;
            myl_i32 sl = 0;
            for (int wq = 0; wq < KA_C / 4; wq++) {
                sh = myl_dp4a(wh_s[uu][j][wq], eins8, sh);
                sl = myl_dp4a(wl_s[uu][j][wq], eins8, sl);
            }
            wk_s[uu][j] = 32768 * (myl_i64)sh + 128 * (myl_i64)sl;
        }
        __syncthreads();
        if (i < d) {
            myl_i32 hh[KA_T][ACHTUNG_GRUPPE / 2];
            myl_i32 mm[KA_T][ACHTUNG_GRUPPE / 2];
            myl_i32 ll[KA_T][ACHTUNG_GRUPPE / 2];
            MYL_ABROLLEN
            for (int uu = 0; uu < KA_T; uu++) {
                MYL_ABROLLEN
                for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
                    hh[uu][jj] = 0;
                    mm[uu][jj] = 0;
                    ll[uu][jj] = 0;
                }
            }
            myl_i32 svh = 0;
            myl_i32 svl = 0;
            for (int wq = 0; wq < KA_C / 4; wq++) {
                myl_i32 x[4];
                for (int r = 0; r < 4; r++) {
                    const int p = q0 + 4 * wq + r;
                    x[r] = p < ende ? (myl_i32)vh[(myl_i64)p * d + i] : 0;
                }
                unsigned int v_hoch;
                unsigned int v_tief;
                zerlegen4(x, &v_hoch, &v_tief);
                svh = myl_dp4a(v_hoch, eins8, svh);
                svl = myl_dp4a(v_tief, eins8, svl);
                MYL_ABROLLEN
                for (int uu = 0; uu < KA_T; uu++) {
                    MYL_ABROLLEN
                    for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
                        const unsigned int wa = wh_s[uu][j0 + jj][wq];
                        const unsigned int wb = wl_s[uu][j0 + jj][wq];
                        hh[uu][jj] = myl_dp4a(wa, v_hoch, hh[uu][jj]);
                        mm[uu][jj] = myl_dp4a(wb, v_hoch, myl_dp4a(wa, v_tief, mm[uu][jj]));
                        ll[uu][jj] = myl_dp4a(wb, v_tief, ll[uu][jj]);
                    }
                }
            }
            const myl_i64 vk = 32768 * (myl_i64)svh + 128 * (myl_i64)svl + 16384 * (myl_i64)KA_C;
            MYL_ABROLLEN
            for (int uu = 0; uu < KA_T; uu++) {
                MYL_ABROLLEN
                for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
                    a[uu][jj] += 65536 * (myl_i64)hh[uu][jj] + 256 * (myl_i64)mm[uu][jj] + (myl_i64)ll[uu][jj] +
                                 wk_s[uu][j0 + jj] + vk;
                }
            }
        }
        __syncthreads();
    }
    if (i < d) {
        MYL_ABROLLEN
        for (int uu = 0; uu < KA_T; uu++) {
            if (u0 + uu >= tokens) {
                continue;
            }
            myl_u64* pv = ka_pv(zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 2]);
            MYL_ABROLLEN
            for (int jj = 0; jj < ACHTUNG_GRUPPE / 2; jj++) {
                if (j0 + jj < gruppe && a[uu][jj] != 0) {
                    myl_atomar_plus64(pv + (myl_i64)(g * gruppe + j0 + jj) * d + i, (myl_u64)a[uu][jj]);
                }
            }
        }
    }
}

// ⚑ **Die Matrizen des Stapels auf den Tensor Cores** (`myl_mma_s8`): wie
// `mm_stapel_rumpf`, je Fadengruppe 128 Zeilen (8 Warps zu 16) mal 32 Token
// (4 Kacheln zu 8). Die Gewichte sind A (int8 unmittelbar; vier Bit als
// Halbbytes in Bytewoertern, je gepacktem Wort die unteren zu x0 und die
// oberen zu x1 wie in `mv4_wort`), die Eingaben B (int16 in Bytes zerlegt,
// x = 256 hoch + tief + 128). int8: 256 H + L + 128 sum w je Zeile (jedes
// Produkt unter 2^15, bei hoechstens 16384 Spalten jede Teilsumme unter 2^29). Vier Bit je Gruppe zu 128 Spalten:
// q = 256 H + L + 128 sum c, dann q Schritt + (sum x) Versatz in int64,
// dieselbe Summe wie `mv4_vorbereitet`; ein Paar danach `silu_produkt` wie
// dort. Dieselbe Reihenfolge der Spalten in A und B, also dieselbe Summe.
// `MODUS`: 0 int8, 1 vier Bit, 2 vier Bit als Paar. Die Liste `xs` zeigt
// auf die zerlegten Eingaben (`myl_tc_x`), nicht auf die int16 selbst.
#define TCM_ZEILEN 128
#define TCM_TOKEN 32

// Das Bytewort `s` (0 bis 7) eines Schritts zu 32 Spalten aus vier gepackten
// Woertern ab `pw` einer Zeile: Wort pw + s / 2, unten (gerade) oder oben.
MYL_GERAET unsigned int tc_halbbytes(const myl_u8* zeile, int pw, int s) {
    const unsigned int w = mv_wort(zeile + 4 * (pw + s / 2));
    return (s & 1) ? (w >> 4) & 0x0f0f0f0fu : w & 0x0f0f0f0fu;
}

// Die vier Eingaben zum Bytewort `s` (wie oben) eines Tokens.
MYL_GERAET void tc_eingaben4(const myl_i16* x, int pw, int s, myl_i32* aus) {
    const int i = pw + s / 2;
    const int g = i / (GRUPPE / 8);
    const int p = (i % (GRUPPE / 8)) * 4;
    const int basis = g * GRUPPE + (p / 16) * 32 + (p % 16);
    mv_x4(x, basis + ((s & 1) ? 16 : 0), aus);
}

// ⚑ **Die Eingaben einmal zerlegt** (2026-12-14): je Eingabe der Liste die
// Bytewoerter in der Spaltenfolge der Tensor Cores (int8: die natuerliche;
// vier Bit: Wort s aus `tc_eingaben4(x, 0, s)`), erst `spalten / 4` Woerter
// hoch, dann ebenso viele tief, nach `ziel + nr * (spalten / 2)` Woerter.
// Vorher zerlegte jede Fadengruppe jedes Warps dieselben Eingaben neu.
// Gitter (Woerter / Faeden, Eingaben).
MYL_KERN void myl_tc_x(const myl_u64* liste, unsigned int* ziel, int spalten, int vier) {
    const int nr = (int)blockIdx.y;
    const int w = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    const int worte = spalten / 4;
    if (w >= worte) {
        return;
    }
    const myl_i16* x = (const myl_i16*)liste[nr];
    myl_i32 v[4];
    if (vier) {
        tc_eingaben4(x, 0, w, v);
    } else {
        mv_x4(x, 4 * w, v);
    }
    unsigned int* z = ziel + (myl_i64)nr * (spalten / 2);
    zerlegen4(v, &z[w], &z[worte + w]);
}

template <int MODUS>
MYL_GERAET void tc_mm_rumpf(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                            const myl_u64* auss, int anzahl, int gesamt) {
    // ⚑ Die Kacheln eines Zeilenblocks nacheinander (2026-12-14): die Karte
    // verteilt die Bloecke in der Folge x + gridDim.x y; so laufen die
    // Token-Kacheln derselben Gewichtszeilen zusammen und finden sie im L2,
    // statt dass jede Kachel die ganze Matrix aus dem Speicher liest.
    const int lin = (int)blockIdx.x + (int)gridDim.x * (int)blockIdx.y;
    const int block = lin / (int)gridDim.y;
    const int kachel = lin % (int)gridDim.y;
    if (block >= gesamt) {
        return;
    }
    const int a_nr = stapel_auftrag(auftraege, anzahl, block);
    const int anfang = listen[2 * a_nr];
    const int n = listen[2 * a_nr + 1];
    const int tok0 = kachel * TCM_TOKEN;
    if (tok0 >= n) {
        return;
    }
    MylAuftrag t = auftraege[a_nr];
    const bool paar = MODUS == 2;
    // Teilsummen (0x100, zwei Karten): roh in int64 an beide Ziele, das
    // zweite rueckt mit dem eigenen (wie `sammel_gruppe`).
    const bool roh = (t.art & 0x100) != 0;
    t.art &= 0xff;
    const MylAuftrag t2 = paar ? auftraege[a_nr + 1] : t;
    const bool vier = MODUS >= 1;
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int q = l % 4;
    const unsigned int eins = 0x01010101u;
    const myl_i64 ra = (myl_i64)(block - t.block0) * TCM_ZEILEN + 16 * warp + g;
    const myl_i64 rb = ra + 8;
    const bool da_a = ra < t.zeilen;
    const bool da_b = rb < t.zeilen;
    const int bytes_zeile = vier ? t.spalten / 2 : t.spalten;
    const myl_u8* za = (const myl_u8*)t.w + (da_a ? ra : 0) * bytes_zeile;
    const myl_u8* zb = (const myl_u8*)t.w + (da_b ? rb : 0) * bytes_zeile;
    const myl_u8* za2 = (const myl_u8*)t2.w + (da_a ? ra : 0) * bytes_zeile;
    const myl_u8* zb2 = (const myl_u8*)t2.w + (da_b ? rb : 0) * bytes_zeile;
    // Die zerlegte Eingabe der Spalte g jeder Kachel (B; `myl_tc_x`), die
    // Bytes der Null ausserhalb.
    const int worte_x = t.spalten / 4;
    const unsigned int* xb[4];
    MYL_ABROLLEN
    for (int nt = 0; nt < 4; nt++) {
        const int c = tok0 + 8 * nt + g;
        xb[nt] = c < n ? (const unsigned int*)xs[anfang + c] : (const unsigned int*)0;
    }
    myl_i32 H[4][4];
    myl_i32 L[4][4];
    myl_i32 H2[4][4];
    myl_i32 L2[4][4];
    myl_i64 S[4][4];
    myl_i64 S2[4][4];
    MYL_ABROLLEN
    for (int nt = 0; nt < 4; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            H[nt][r] = 0;
            L[nt][r] = 0;
            H2[nt][r] = 0;
            L2[nt][r] = 0;
            S[nt][r] = 0;
            S2[nt][r] = 0;
        }
    }
    myl_i32 wa = 0, wb = 0, wa2 = 0, wb2 = 0;
    myl_i32 xh[4] = {0, 0, 0, 0};
    myl_i32 xl[4] = {0, 0, 0, 0};
    // Ein Schritt zu 32 Spalten; bei vier Bit `pw` das erste gepackte Wort.
    for (int k0 = 0; k0 < t.spalten; k0 += 32) {
        unsigned int a[4];
        unsigned int a2[4] = {0, 0, 0, 0};
        const int pw = k0 / 8;
        if (vier) {
            a[0] = da_a ? tc_halbbytes(za, pw, q) : 0u;
            a[1] = da_b ? tc_halbbytes(zb, pw, q) : 0u;
            a[2] = da_a ? tc_halbbytes(za, pw, 4 + q) : 0u;
            a[3] = da_b ? tc_halbbytes(zb, pw, 4 + q) : 0u;
            if (paar) {
                a2[0] = da_a ? tc_halbbytes(za2, pw, q) : 0u;
                a2[1] = da_b ? tc_halbbytes(zb2, pw, q) : 0u;
                a2[2] = da_a ? tc_halbbytes(za2, pw, 4 + q) : 0u;
                a2[3] = da_b ? tc_halbbytes(zb2, pw, 4 + q) : 0u;
            }
        } else {
            a[0] = da_a ? mv_wort(za + k0 + 4 * q) : 0u;
            a[1] = da_b ? mv_wort(zb + k0 + 4 * q) : 0u;
            a[2] = da_a ? mv_wort(za + k0 + 16 + 4 * q) : 0u;
            a[3] = da_b ? mv_wort(zb + k0 + 16 + 4 * q) : 0u;
        }
        wa = myl_dp4a(a[2], eins, myl_dp4a(a[0], eins, wa));
        wb = myl_dp4a(a[3], eins, myl_dp4a(a[1], eins, wb));
        if (paar) {
            wa2 = myl_dp4a(a2[2], eins, myl_dp4a(a2[0], eins, wa2));
            wb2 = myl_dp4a(a2[3], eins, myl_dp4a(a2[1], eins, wb2));
        }
        MYL_ABROLLEN
        for (int nt = 0; nt < 4; nt++) {
            unsigned int bh[2];
            unsigned int bl[2];
            if (xb[nt]) {
                bh[0] = xb[nt][k0 / 4 + q];
                bh[1] = xb[nt][k0 / 4 + 4 + q];
                bl[0] = xb[nt][worte_x + k0 / 4 + q];
                bl[1] = xb[nt][worte_x + k0 / 4 + 4 + q];
            } else {
                bh[0] = 0u;
                bh[1] = 0u;
                bl[0] = 0x80808080u;
                bl[1] = 0x80808080u;
            }
            if (vier) {
                xh[nt] = myl_dp4a(bh[1], eins, myl_dp4a(bh[0], eins, xh[nt]));
                xl[nt] = myl_dp4a(bl[1], eins, myl_dp4a(bl[0], eins, xl[nt]));
            }
            myl_mma_s8(H[nt], a, bh);
            myl_mma_s8(L[nt], a, bl);
            if (paar) {
                myl_mma_s8(H2[nt], a2, bh);
                myl_mma_s8(L2[nt], a2, bl);
            }
        }
        // Vier Bit: am Ende einer Gruppe mit Schritt und Versatz in int64.
        if (vier && (k0 + 32) % GRUPPE == 0) {
            const int gi = k0 / GRUPPE;
            const int gruppen = t.spalten / GRUPPE;
            myl_i32 sa = 0, va = 0, sb = 0, vb = 0, sa2 = 0, va2 = 0, sb2 = 0, vb2 = 0;
            if (da_a) {
                gitter_lesen((const myl_u8*)t.hilf + ra * gruppen * 2, gi, &sa, &va);
            }
            if (da_b) {
                gitter_lesen((const myl_u8*)t.hilf + rb * gruppen * 2, gi, &sb, &vb);
            }
            if (paar) {
                if (da_a) {
                    gitter_lesen((const myl_u8*)t2.hilf + ra * gruppen * 2, gi, &sa2, &va2);
                }
                if (da_b) {
                    gitter_lesen((const myl_u8*)t2.hilf + rb * gruppen * 2, gi, &sb2, &vb2);
                }
            }
            // Die Summen der Codes je Zeile und der Eingaben je Token ueber
            // die vier Bahnen einer Gruppe.
            myl_i64 ca = wa, cb = wb, ca2 = wa2, cb2 = wb2;
            for (int weite = 1; weite < 4; weite *= 2) {
                ca += myl_tausch(ca, weite);
                cb += myl_tausch(cb, weite);
                ca2 += myl_tausch(ca2, weite);
                cb2 += myl_tausch(cb2, weite);
            }
            MYL_ABROLLEN
            for (int nt = 0; nt < 4; nt++) {
                myl_i64 xsum = 256 * (myl_i64)xh[nt] + (myl_i64)xl[nt] + 128 * 32;
                for (int weite = 1; weite < 4; weite *= 2) {
                    xsum += myl_tausch(xsum, weite);
                }
                // Gruppe g haelt die Summe des Tokens 8 nt + g; gebraucht werden
                // die Spalten 2 q und 2 q + 1.
                myl_i64 xs2[2];
                for (int e = 0; e < 2; e++) {
                    const unsigned int lo = myl_holen((unsigned int)((myl_u64)xsum & 0xffffffffu), (2 * q + e) * 4);
                    const unsigned int hi = myl_holen((unsigned int)((myl_u64)xsum >> 32), (2 * q + e) * 4);
                    xs2[e] = (myl_i64)(((myl_u64)hi << 32) | (myl_u64)lo);
                }
                MYL_ABROLLEN
                for (int r = 0; r < 4; r++) {
                    const bool unten = r >= 2;
                    const myl_i64 qv = 256 * (myl_i64)H[nt][r] + (myl_i64)L[nt][r] + 128 * (unten ? cb : ca);
                    S[nt][r] += qv * (unten ? sb : sa) + xs2[r & 1] * (unten ? vb : va);
                    H[nt][r] = 0;
                    L[nt][r] = 0;
                    if (paar) {
                        const myl_i64 qv2 = 256 * (myl_i64)H2[nt][r] + (myl_i64)L2[nt][r] + 128 * (unten ? cb2 : ca2);
                        S2[nt][r] += qv2 * (unten ? sb2 : sa2) + xs2[r & 1] * (unten ? vb2 : va2);
                        H2[nt][r] = 0;
                        L2[nt][r] = 0;
                    }
                }
                xh[nt] = 0;
                xl[nt] = 0;
            }
            wa = 0;
            wb = 0;
            wa2 = 0;
            wb2 = 0;
        }
    }
    myl_i64 sw_a = wa, sw_b = wb;
    if (!vier) {
        for (int weite = 1; weite < 4; weite *= 2) {
            sw_a += myl_tausch(sw_a, weite);
            sw_b += myl_tausch(sw_b, weite);
        }
    }
    MYL_ABROLLEN
    for (int nt = 0; nt < 4; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            const bool unten = r >= 2;
            const myl_i64 z = unten ? rb : ra;
            const int c = tok0 + 8 * nt + 2 * q + (r & 1);
            if (z >= t.zeilen || c >= n) {
                continue;
            }
            myl_i16* aus = (myl_i16*)auss[anfang + c];
            if (roh && !paar) {
                const myl_i64 summe =
                    vier ? S[nt][r] : 256 * (myl_i64)H[nt][r] + (myl_i64)L[nt][r] + 128 * (unten ? sw_b : sw_a);
                ((myl_i64*)aus)[z] = summe;
                ((myl_i64*)(t.abstaende + (auss[anfang + c] - t.aus)))[z] = summe;
            } else if (!vier) {
                aus_schreiben(256 * (myl_i64)H[nt][r] + (myl_i64)L[nt][r] + 128 * (unten ? sw_b : sw_a), z,
                              (const myl_i8*)t.abstaende, aus);
            } else if (paar) {
                const myl_i16 gg = klemmen(umskalieren(S[nt][r], (int)((const myl_i8*)t.abstaende)[z]));
                const myl_i16 uu = klemmen(umskalieren(S2[nt][r], (int)((const myl_i8*)t2.abstaende)[z]));
                const myl_u64* pp = (const myl_u64*)t2.aus;
                const myl_i16* lut = (const myl_i16*)pp[0];
                const myl_i32* pz = (const myl_i32*)(pp + 1);
                const myl_i32 dom = rescale32((myl_i32)gg, pz[4], pz[1]);
                const myl_i64 akt = silu_nach(dom, lut, pz[0], pz[2], pz[1], pz[3]);
                aus[z] = klemmen16(rescale64(akt * (myl_i64)uu, pz[3] + pz[5], pz[6]));
            } else {
                aus_schreiben(S[nt][r], z, (const myl_i8*)t.abstaende, aus);
            }
        }
    }
}

// ⚑ Hoechstens 128 Register (2026-12-14): mit 130 passte nur ein Block zu
// 256 Faeden auf einen SM (8 Warps, die Ladezeiten blieben offen); mit zwei
// Bloecken `myl_tc_mm4` 1,76 -> 1,26 ms. Beim Paar (229 Register) lagert die
// Grenze aus (1,60 -> 4,57 ms), dort keine.
MYL_KERN void MYL_GRENZEN(256, 2) myl_tc_mm8(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs, const myl_u64* auss,
                         int anzahl, int gesamt) {
    tc_mm_rumpf<0>(auftraege, listen, xs, auss, anzahl, gesamt);
}

MYL_KERN void MYL_GRENZEN(256, 2) myl_tc_mm4(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs, const myl_u64* auss,
                         int anzahl, int gesamt) {
    tc_mm_rumpf<1>(auftraege, listen, xs, auss, anzahl, gesamt);
}

MYL_KERN void myl_tc_mm4p(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs, const myl_u64* auss,
                          int anzahl, int gesamt) {
    tc_mm_rumpf<2>(auftraege, listen, xs, auss, anzahl, gesamt);
}

// ⚑ **int8 auf den Tensor Cores in Kacheln** (2026-12-25, `myl_tc_mm8k`):
// `myl_tc_mm8` las jedes Fragment je Faden aus dem Speicher (A: vier Woerter,
// B: sechzehn je Schritt zu 32 Spalten fuer acht MMAs) und kam bei 2048 Token
// auf rund 61 TOPS. Hier legt die Fadengruppe je Schritt eine Kachel von 128
// Zeilen und 64 Token in den gemeinsamen Speicher (doppelt gepuffert: der
// naechste Schritt kommt in Registern, waehrend der laufende rechnet), und
// jeder Warp rechnet 32 Zeilen mal 32 Token, sechzehn MMAs je Schritt.
// Dieselben ganzen Zahlen wie `tc_mm_rumpf<0>`: H und L ueber alle Spalten in
// int32 (Grenzen dort), die Zeilensumme der Gewichte ueber dp4a, dann
// 256 H + L + 128 S; Zeilen jenseits des Endes und Token jenseits der Liste
// werden mitgerechnet (mit gueltigen Adressen) und nicht geschrieben.
#define TCK_ZEILEN 128
#define TCK_TOKEN 64
#define TCK_STRIDE 12
struct MylSechzehn {
    unsigned int w[4];
};
MYL_GERAET MylSechzehn myl_lade16(const void* p) {
    MylSechzehn r;
#if defined(__CUDACC_RTC__) || defined(__HIPCC_RTC__)
    const uint4 v = *(const uint4*)p;
    r.w[0] = v.x;
    r.w[1] = v.y;
    r.w[2] = v.z;
    r.w[3] = v.w;
#else
    __builtin_memcpy(r.w, p, 16);
#endif
    return r;
}

MYL_KERN void MYL_GRENZEN(256, 2) myl_tc_mm8k(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                                             const myl_u64* auss, int anzahl, int gesamt) {
    __shared__ unsigned int As[2][TCK_ZEILEN][TCK_STRIDE];
    __shared__ unsigned int Bh[2][TCK_TOKEN][TCK_STRIDE];
    __shared__ unsigned int Bl[2][TCK_TOKEN][TCK_STRIDE];
    // ⚑ Dicht angelegt (2026-12-25): je Auftrag Zeilenbloecke mal Kacheln
    // Fadengruppen ab `block0` (die Laufzeit zaehlt so), die Kacheln eines
    // Zeilenblocks nacheinander; keine Gruppe ohne Token mehr.
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    const int a_nr = stapel_auftrag(auftraege, anzahl, block);
    const int anfang = listen[2 * a_nr];
    const int n = listen[2 * a_nr + 1];
    const int kacheln = (n + TCK_TOKEN - 1) / TCK_TOKEN;
    MylAuftrag t = auftraege[a_nr];
    if (kacheln == 0) {
        return;
    }
    const int lokal = block - t.block0;
    const int zb = lokal / kacheln;
    const int tok0 = (lokal % kacheln) * TCK_TOKEN;
    const bool roh = (t.art & 0x100) != 0;
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int q = l % 4;
    const int wm = warp % 4;
    const int wn = warp / 4;
    const unsigned int eins = 0x01010101u;
    const myl_i64 zeile0 = (myl_i64)zb * TCK_ZEILEN;
    // Laden: Faden f eine Haelfte (16 Byte) der Zeile f / 2 von A und ein
    // Viertel (16 Byte, hoch oder tief) der Eingabe des Tokens f / 4.
    const myl_i64 la_zeile = zeile0 + f / 2 < t.zeilen ? zeile0 + f / 2 : (myl_i64)t.zeilen - 1;
    const myl_u8* la = (const myl_u8*)t.w + la_zeile * t.spalten + 16 * (f % 2);
    const int lb_tok = tok0 + f / 4 < n ? tok0 + f / 4 : n - 1;
    const int lb_teil = f % 4;
    const int worte_x = t.spalten / 4;
    const unsigned int* lb = (const unsigned int*)xs[anfang + lb_tok] + (lb_teil >= 2 ? worte_x : 0) + 4 * (lb_teil % 2);
    unsigned int* lb_ziel0 = lb_teil >= 2 ? &Bl[0][f / 4][4 * (lb_teil % 2)] : &Bh[0][f / 4][4 * (lb_teil % 2)];
    unsigned int* lb_ziel1 = lb_teil >= 2 ? &Bl[1][f / 4][4 * (lb_teil % 2)] : &Bh[1][f / 4][4 * (lb_teil % 2)];
    myl_i32 H[2][4][4];
    myl_i32 L[2][4][4];
    myl_i32 S[2][2];
    MYL_ABROLLEN
    for (int mt = 0; mt < 2; mt++) {
        S[mt][0] = 0;
        S[mt][1] = 0;
        MYL_ABROLLEN
        for (int nt = 0; nt < 4; nt++) {
            MYL_ABROLLEN
            for (int r = 0; r < 4; r++) {
                H[mt][nt][r] = 0;
                L[mt][nt][r] = 0;
            }
        }
    }
    MylSechzehn va = myl_lade16(la);
    MylSechzehn vb = myl_lade16(lb);
    for (int i = 0; i < 4; i++) {
        As[0][f / 2][4 * (f % 2) + i] = va.w[i];
        lb_ziel0[i] = vb.w[i];
    }
    __syncthreads();
    const int schritte = t.spalten / 32;
    for (int s = 0; s < schritte; s++) {
        const int b = s & 1;
        const bool weiter = s + 1 < schritte;
        if (weiter) {
            va = myl_lade16(la + 32 * (s + 1));
            vb = myl_lade16(lb + 8 * (s + 1));
        }
        unsigned int a[2][4];
        MYL_ABROLLEN
        for (int mt = 0; mt < 2; mt++) {
            const int r0 = 32 * wm + 16 * mt + g;
            a[mt][0] = As[b][r0][q];
            a[mt][1] = As[b][r0 + 8][q];
            a[mt][2] = As[b][r0][4 + q];
            a[mt][3] = As[b][r0 + 8][4 + q];
            S[mt][0] = myl_dp4a(a[mt][2], eins, myl_dp4a(a[mt][0], eins, S[mt][0]));
            S[mt][1] = myl_dp4a(a[mt][3], eins, myl_dp4a(a[mt][1], eins, S[mt][1]));
        }
        MYL_ABROLLEN
        for (int nt = 0; nt < 4; nt++) {
            const int tk = 32 * wn + 8 * nt + g;
            unsigned int bh[2];
            unsigned int bl[2];
            bh[0] = Bh[b][tk][q];
            bh[1] = Bh[b][tk][4 + q];
            bl[0] = Bl[b][tk][q];
            bl[1] = Bl[b][tk][4 + q];
            MYL_ABROLLEN
            for (int mt = 0; mt < 2; mt++) {
                myl_mma_s8(H[mt][nt], a[mt], bh);
                myl_mma_s8(L[mt][nt], a[mt], bl);
            }
        }
        if (weiter) {
            unsigned int* za = &As[b ^ 1][f / 2][4 * (f % 2)];
            unsigned int* zb = b == 0 ? lb_ziel1 : lb_ziel0;
            for (int i = 0; i < 4; i++) {
                za[i] = va.w[i];
                zb[i] = vb.w[i];
            }
        }
        __syncthreads();
    }
    // Die Zeilensummen ueber die vier Bahnen einer Gruppe.
    myl_i64 sw[2][2];
    MYL_ABROLLEN
    for (int mt = 0; mt < 2; mt++) {
        MYL_ABROLLEN
        for (int h = 0; h < 2; h++) {
            myl_i64 v = S[mt][h];
            for (int weite = 1; weite < 4; weite *= 2) {
                v += myl_tausch(v, weite);
            }
            sw[mt][h] = v;
        }
    }
    MYL_ABROLLEN
    for (int mt = 0; mt < 2; mt++) {
        MYL_ABROLLEN
        for (int nt = 0; nt < 4; nt++) {
            MYL_ABROLLEN
            for (int r = 0; r < 4; r++) {
                const bool unten = r >= 2;
                const myl_i64 z = zeile0 + 32 * wm + 16 * mt + g + (unten ? 8 : 0);
                const int c = tok0 + 32 * wn + 8 * nt + 2 * q + (r & 1);
                if (z >= t.zeilen || c >= n) {
                    continue;
                }
                const myl_i64 summe = 256 * (myl_i64)H[mt][nt][r] + (myl_i64)L[mt][nt][r] + 128 * sw[mt][unten ? 1 : 0];
                myl_i16* aus = (myl_i16*)auss[anfang + c];
                if (roh) {
                    ((myl_i64*)aus)[z] = summe;
                    ((myl_i64*)(t.abstaende + (auss[anfang + c] - t.aus)))[z] = summe;
                } else {
                    aus_schreiben(summe, z, (const myl_i8*)t.abstaende, aus);
                }
            }
        }
    }
}

// ⚑ **Vier Bit auf den Tensor Cores in Kacheln** (2026-12-25, `myl_tc_mm4k`,
// wie `myl_tc_mm8k`): je Stufe 64 Spalten (zwei Schritte zu 32, eine Gruppe
// zu 128 Spalten sind zwei Stufen), eine Kachel von 128 Zeilen und 32 Token;
// A liegt gepackt im gemeinsamen Speicher (32 Byte je Zeile und Stufe) und
// wird beim Lesen des Fragments ausgepackt wie in `tc_halbbytes`. Jeder Warp
// rechnet 32 Zeilen mal 16 Token. Je Gruppe wie `tc_mm_rumpf<1>`:
// q = 256 H + L + 128 (Summe der Codes), dann q Schritt + (Summe der
// Eingaben) Versatz in int64; dieselben ganzen Zahlen.
#define TC4K_ZEILEN 128
#define TC4K_TOKEN 32
#define TC4K_A 12
#define TC4K_B 20
MYL_KERN void MYL_GRENZEN(256, 2) myl_tc_mm4k(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                                             const myl_u64* auss, int anzahl, int gesamt) {
    __shared__ unsigned int Ap[2][TC4K_ZEILEN][TC4K_A];
    __shared__ unsigned int Bh[2][TC4K_TOKEN][TC4K_B];
    __shared__ unsigned int Bl[2][TC4K_TOKEN][TC4K_B];
    // ⚑ Dicht angelegt (2026-12-25): je Auftrag Zeilenbloecke mal Kacheln
    // Fadengruppen ab `block0` (die Laufzeit zaehlt so), die Kacheln eines
    // Zeilenblocks nacheinander; keine Gruppe ohne Token mehr.
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    const int a_nr = stapel_auftrag(auftraege, anzahl, block);
    const int anfang = listen[2 * a_nr];
    const int n = listen[2 * a_nr + 1];
    const int kacheln = (n + TC4K_TOKEN - 1) / TC4K_TOKEN;
    MylAuftrag t = auftraege[a_nr];
    if (kacheln == 0) {
        return;
    }
    const int lokal = block - t.block0;
    const int zb = lokal / kacheln;
    const int tok0 = (lokal % kacheln) * TC4K_TOKEN;
    const bool roh = (t.art & 0x100) != 0;
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int q = l % 4;
    const int wm = warp % 4;
    const int wn = warp / 4;
    const unsigned int eins = 0x01010101u;
    const myl_i64 zeile0 = (myl_i64)zb * TC4K_ZEILEN;
    const int gruppen = t.spalten / GRUPPE;
    // Laden: Faden f eine Haelfte (16 Byte gepackt) der Zeile f / 2 und ein
    // Achtel (16 Byte: vier Woerter hoch oder tief) der Eingabe des Tokens f / 8.
    const myl_i64 la_zeile = zeile0 + f / 2 < t.zeilen ? zeile0 + f / 2 : (myl_i64)t.zeilen - 1;
    const myl_u8* la = (const myl_u8*)t.w + la_zeile * (t.spalten / 2) + 16 * (f % 2);
    const int lb_tok = tok0 + f / 8 < n ? tok0 + f / 8 : n - 1;
    const int lb_teil = f % 8;
    const int worte_x = t.spalten / 4;
    const unsigned int* lb = (const unsigned int*)xs[anfang + lb_tok] + (lb_teil >= 4 ? worte_x : 0) + 4 * (lb_teil % 4);
    const int lb_tz = f / 8;
    const int lb_w = 4 * (lb_teil % 4);
    // Die Gitter der eigenen Zeilen (geklemmt wie beim Laden).
    const myl_u8* gz[2][2];
    MYL_ABROLLEN
    for (int mt = 0; mt < 2; mt++) {
        MYL_ABROLLEN
        for (int h = 0; h < 2; h++) {
            myl_i64 z = zeile0 + 32 * wm + 16 * mt + g + 8 * h;
            z = z < t.zeilen ? z : (myl_i64)t.zeilen - 1;
            gz[mt][h] = (const myl_u8*)t.hilf + z * gruppen * 2;
        }
    }
    myl_i32 H[2][2][4];
    myl_i32 L[2][2][4];
    myl_i64 S[2][2][4];
    myl_i32 C[2][2];
    myl_i32 XH[2];
    myl_i32 XL[2];
    MYL_ABROLLEN
    for (int mt = 0; mt < 2; mt++) {
        C[mt][0] = 0;
        C[mt][1] = 0;
        XH[mt] = 0;
        XL[mt] = 0;
        MYL_ABROLLEN
        for (int nt = 0; nt < 2; nt++) {
            MYL_ABROLLEN
            for (int r = 0; r < 4; r++) {
                H[mt][nt][r] = 0;
                L[mt][nt][r] = 0;
                S[mt][nt][r] = 0;
            }
        }
    }
    MylSechzehn va = myl_lade16(la);
    MylSechzehn vb = myl_lade16(lb);
    for (int i = 0; i < 4; i++) {
        Ap[0][f / 2][4 * (f % 2) + i] = va.w[i];
        if (lb_teil >= 4) {
            Bl[0][lb_tz][lb_w + i] = vb.w[i];
        } else {
            Bh[0][lb_tz][lb_w + i] = vb.w[i];
        }
    }
    __syncthreads();
    const int stufen = t.spalten / 64;
    for (int s = 0; s < stufen; s++) {
        const int b = s & 1;
        const bool weiter = s + 1 < stufen;
        if (weiter) {
            va = myl_lade16(la + 32 * (s + 1));
            vb = myl_lade16(lb + 16 * (s + 1));
        }
        MYL_ABROLLEN
        for (int ks = 0; ks < 2; ks++) {
            unsigned int a[2][4];
            MYL_ABROLLEN
            for (int mt = 0; mt < 2; mt++) {
                const int r0 = 32 * wm + 16 * mt + g;
                // Bytewort s = q und 4 + q: Wort 4 ks + s / 2, unten (gerade
                // s) oder oben.
                const unsigned int w0 = Ap[b][r0][4 * ks + q / 2];
                const unsigned int w1 = Ap[b][r0 + 8][4 * ks + q / 2];
                const unsigned int w2 = Ap[b][r0][4 * ks + 2 + q / 2];
                const unsigned int w3 = Ap[b][r0 + 8][4 * ks + 2 + q / 2];
                const int sh = (q & 1) ? 4 : 0;
                a[mt][0] = (w0 >> sh) & 0x0f0f0f0fu;
                a[mt][1] = (w1 >> sh) & 0x0f0f0f0fu;
                a[mt][2] = (w2 >> sh) & 0x0f0f0f0fu;
                a[mt][3] = (w3 >> sh) & 0x0f0f0f0fu;
                C[mt][0] = myl_dp4a(a[mt][2], eins, myl_dp4a(a[mt][0], eins, C[mt][0]));
                C[mt][1] = myl_dp4a(a[mt][3], eins, myl_dp4a(a[mt][1], eins, C[mt][1]));
            }
            MYL_ABROLLEN
            for (int nt = 0; nt < 2; nt++) {
                const int tk = 16 * wn + 8 * nt + g;
                unsigned int bh[2];
                unsigned int bl[2];
                bh[0] = Bh[b][tk][8 * ks + q];
                bh[1] = Bh[b][tk][8 * ks + 4 + q];
                bl[0] = Bl[b][tk][8 * ks + q];
                bl[1] = Bl[b][tk][8 * ks + 4 + q];
                XH[nt] = myl_dp4a(bh[1], eins, myl_dp4a(bh[0], eins, XH[nt]));
                XL[nt] = myl_dp4a(bl[1], eins, myl_dp4a(bl[0], eins, XL[nt]));
                MYL_ABROLLEN
                for (int mt = 0; mt < 2; mt++) {
                    myl_mma_s8(H[mt][nt], a[mt], bh);
                    myl_mma_s8(L[mt][nt], a[mt], bl);
                }
            }
        }
        // Ende einer Gruppe (zwei Stufen): Schritt und Versatz in int64.
        if (s & 1) {
            const int gi = s / 2;
            myl_i32 st[2][2];
            myl_i32 vs[2][2];
            myl_i64 cs[2][2];
            MYL_ABROLLEN
            for (int mt = 0; mt < 2; mt++) {
                MYL_ABROLLEN
                for (int h = 0; h < 2; h++) {
                    gitter_lesen(gz[mt][h], gi, &st[mt][h], &vs[mt][h]);
                    myl_i64 c = C[mt][h];
                    for (int weite = 1; weite < 4; weite *= 2) {
                        c += myl_tausch(c, weite);
                    }
                    cs[mt][h] = c;
                    C[mt][h] = 0;
                }
            }
            MYL_ABROLLEN
            for (int nt = 0; nt < 2; nt++) {
                myl_i64 xsum = 256 * (myl_i64)XH[nt] + (myl_i64)XL[nt] + 128 * 32;
                for (int weite = 1; weite < 4; weite *= 2) {
                    xsum += myl_tausch(xsum, weite);
                }
                // Gruppe g haelt die Summe des Tokens 8 nt + g; gebraucht
                // werden die Spalten 2 q und 2 q + 1.
                myl_i64 xs2[2];
                for (int e = 0; e < 2; e++) {
                    const unsigned int lo = myl_holen((unsigned int)((myl_u64)xsum & 0xffffffffu), (2 * q + e) * 4);
                    const unsigned int hi = myl_holen((unsigned int)((myl_u64)xsum >> 32), (2 * q + e) * 4);
                    xs2[e] = (myl_i64)(((myl_u64)hi << 32) | (myl_u64)lo);
                }
                MYL_ABROLLEN
                for (int mt = 0; mt < 2; mt++) {
                    MYL_ABROLLEN
                    for (int r = 0; r < 4; r++) {
                        const int h = r >= 2 ? 1 : 0;
                        const myl_i64 qv = 256 * (myl_i64)H[mt][nt][r] + (myl_i64)L[mt][nt][r] + 128 * cs[mt][h];
                        S[mt][nt][r] += qv * st[mt][h] + xs2[r & 1] * vs[mt][h];
                        H[mt][nt][r] = 0;
                        L[mt][nt][r] = 0;
                    }
                }
                XH[nt] = 0;
                XL[nt] = 0;
            }
        }
        if (weiter) {
            for (int i = 0; i < 4; i++) {
                Ap[b ^ 1][f / 2][4 * (f % 2) + i] = va.w[i];
                if (lb_teil >= 4) {
                    Bl[b ^ 1][lb_tz][lb_w + i] = vb.w[i];
                } else {
                    Bh[b ^ 1][lb_tz][lb_w + i] = vb.w[i];
                }
            }
        }
        __syncthreads();
    }
    MYL_ABROLLEN
    for (int mt = 0; mt < 2; mt++) {
        MYL_ABROLLEN
        for (int nt = 0; nt < 2; nt++) {
            MYL_ABROLLEN
            for (int r = 0; r < 4; r++) {
                const myl_i64 z = zeile0 + 32 * wm + 16 * mt + g + (r >= 2 ? 8 : 0);
                const int c = tok0 + 16 * wn + 8 * nt + 2 * q + (r & 1);
                if (z >= t.zeilen || c >= n) {
                    continue;
                }
                myl_i16* aus = (myl_i16*)auss[anfang + c];
                if (roh) {
                    ((myl_i64*)aus)[z] = S[mt][nt][r];
                    ((myl_i64*)(t.abstaende + (auss[anfang + c] - t.aus)))[z] = S[mt][nt][r];
                } else {
                    aus_schreiben(S[mt][nt][r], z, (const myl_i8*)t.abstaende, aus);
                }
            }
        }
    }
}

// ⚑ **Das Paar aus gate und up in Kacheln** (2026-12-25, `myl_tc_mm4pk`, wie
// `myl_tc_mm4k`): beide Matrizen gepackt im gemeinsamen Speicher, eine
// Kachel von 128 Zeilen und 16 Token (die Summen beider Matrizen passen so
// in die Register); jeder Warp rechnet 16 Zeilen mal 16 Token fuer beide.
// Je Gruppe wie `tc_mm_rumpf<2>`, am Ende `silu_produkt(gate, up)` wie dort;
// dieselben ganzen Zahlen.
#define TC4PK_TOKEN 16
MYL_GERAET void tc4pk_gruppe(const myl_u8* const* gz, int gi, myl_i32* C, myl_i32 (*H)[4], myl_i32 (*L)[4],
                             myl_i64 (*S)[4], const myl_i64* xs2a, const myl_i64* xs2b) {
    myl_i32 st[2];
    myl_i32 vs[2];
    myl_i64 cs[2];
    MYL_ABROLLEN
    for (int h = 0; h < 2; h++) {
        gitter_lesen(gz[h], gi, &st[h], &vs[h]);
        myl_i64 c = C[h];
        for (int weite = 1; weite < 4; weite *= 2) {
            c += myl_tausch(c, weite);
        }
        cs[h] = c;
        C[h] = 0;
    }
    MYL_ABROLLEN
    for (int nt = 0; nt < 2; nt++) {
        const myl_i64* xs2 = nt == 0 ? xs2a : xs2b;
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            const int h = r >= 2 ? 1 : 0;
            const myl_i64 qv = 256 * (myl_i64)H[nt][r] + (myl_i64)L[nt][r] + 128 * cs[h];
            S[nt][r] += qv * st[h] + xs2[r & 1] * vs[h];
            H[nt][r] = 0;
            L[nt][r] = 0;
        }
    }
}

MYL_KERN void MYL_GRENZEN(256, 2) myl_tc_mm4pk(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                                              const myl_u64* auss, int anzahl, int gesamt) {
    __shared__ unsigned int Ag[2][TC4K_ZEILEN][TC4K_A];
    __shared__ unsigned int Au[2][TC4K_ZEILEN][TC4K_A];
    __shared__ unsigned int Bh[2][TC4PK_TOKEN][TC4K_B];
    __shared__ unsigned int Bl[2][TC4PK_TOKEN][TC4K_B];
    // ⚑ Dicht angelegt (2026-12-25): je Auftrag Zeilenbloecke mal Kacheln
    // Fadengruppen ab `block0` (die Laufzeit zaehlt so), die Kacheln eines
    // Zeilenblocks nacheinander; keine Gruppe ohne Token mehr.
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    const int a_nr = stapel_auftrag(auftraege, anzahl, block);
    const int anfang = listen[2 * a_nr];
    const int n = listen[2 * a_nr + 1];
    const int kacheln = (n + TC4PK_TOKEN - 1) / TC4PK_TOKEN;
    MylAuftrag t = auftraege[a_nr];
    if (kacheln == 0) {
        return;
    }
    const int lokal = block - t.block0;
    const int zb = lokal / kacheln;
    const int tok0 = (lokal % kacheln) * TC4PK_TOKEN;
    t.art &= 0xff;
    const MylAuftrag t2 = auftraege[a_nr + 1];
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int q = l % 4;
    const unsigned int eins = 0x01010101u;
    const myl_i64 zeile0 = (myl_i64)zb * TC4K_ZEILEN;
    const int gruppen = t.spalten / GRUPPE;
    const myl_i64 bz = (myl_i64)(t.spalten / 2);
    const myl_i64 la_zeile = zeile0 + f / 2 < t.zeilen ? zeile0 + f / 2 : (myl_i64)t.zeilen - 1;
    const myl_u8* lag = (const myl_u8*)t.w + la_zeile * bz + 16 * (f % 2);
    const myl_u8* lau = (const myl_u8*)t2.w + la_zeile * bz + 16 * (f % 2);
    // Die Eingaben: die ersten 128 Faeden je ein Achtel eines Tokens.
    const bool laedt_b = f < 8 * TC4PK_TOKEN;
    const int lb_tok = tok0 + (f % 128) / 8 < n ? tok0 + (f % 128) / 8 : n - 1;
    const int lb_teil = f % 8;
    const int worte_x = t.spalten / 4;
    const unsigned int* lb = (const unsigned int*)xs[anfang + lb_tok] + (lb_teil >= 4 ? worte_x : 0) + 4 * (lb_teil % 4);
    const int lb_tz = (f % 128) / 8;
    const int lb_w = 4 * (lb_teil % 4);
    const myl_u8* gzg[2];
    const myl_u8* gzu[2];
    MYL_ABROLLEN
    for (int h = 0; h < 2; h++) {
        myl_i64 z = zeile0 + 16 * warp + g + 8 * h;
        z = z < t.zeilen ? z : (myl_i64)t.zeilen - 1;
        gzg[h] = (const myl_u8*)t.hilf + z * gruppen * 2;
        gzu[h] = (const myl_u8*)t2.hilf + z * gruppen * 2;
    }
    myl_i32 Hg[2][4];
    myl_i32 Lg[2][4];
    myl_i32 Hu[2][4];
    myl_i32 Lu[2][4];
    myl_i64 Sg[2][4];
    myl_i64 Su[2][4];
    myl_i32 Cg[2] = {0, 0};
    myl_i32 Cu[2] = {0, 0};
    myl_i32 XH[2] = {0, 0};
    myl_i32 XL[2] = {0, 0};
    MYL_ABROLLEN
    for (int nt = 0; nt < 2; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            Hg[nt][r] = 0;
            Lg[nt][r] = 0;
            Hu[nt][r] = 0;
            Lu[nt][r] = 0;
            Sg[nt][r] = 0;
            Su[nt][r] = 0;
        }
    }
    MylSechzehn vg = myl_lade16(lag);
    MylSechzehn vu = myl_lade16(lau);
    MylSechzehn vb = myl_lade16(lb);
    for (int i = 0; i < 4; i++) {
        Ag[0][f / 2][4 * (f % 2) + i] = vg.w[i];
        Au[0][f / 2][4 * (f % 2) + i] = vu.w[i];
        if (laedt_b) {
            if (lb_teil >= 4) {
                Bl[0][lb_tz][lb_w + i] = vb.w[i];
            } else {
                Bh[0][lb_tz][lb_w + i] = vb.w[i];
            }
        }
    }
    __syncthreads();
    const int stufen = t.spalten / 64;
    const int r0 = 16 * warp + g;
    const int sh = (q & 1) ? 4 : 0;
    for (int s = 0; s < stufen; s++) {
        const int b = s & 1;
        const bool weiter = s + 1 < stufen;
        if (weiter) {
            vg = myl_lade16(lag + 32 * (s + 1));
            vu = myl_lade16(lau + 32 * (s + 1));
            vb = myl_lade16(lb + 16 * (s + 1));
        }
        MYL_ABROLLEN
        for (int ks = 0; ks < 2; ks++) {
            unsigned int ag[4];
            unsigned int au[4];
            ag[0] = (Ag[b][r0][4 * ks + q / 2] >> sh) & 0x0f0f0f0fu;
            ag[1] = (Ag[b][r0 + 8][4 * ks + q / 2] >> sh) & 0x0f0f0f0fu;
            ag[2] = (Ag[b][r0][4 * ks + 2 + q / 2] >> sh) & 0x0f0f0f0fu;
            ag[3] = (Ag[b][r0 + 8][4 * ks + 2 + q / 2] >> sh) & 0x0f0f0f0fu;
            au[0] = (Au[b][r0][4 * ks + q / 2] >> sh) & 0x0f0f0f0fu;
            au[1] = (Au[b][r0 + 8][4 * ks + q / 2] >> sh) & 0x0f0f0f0fu;
            au[2] = (Au[b][r0][4 * ks + 2 + q / 2] >> sh) & 0x0f0f0f0fu;
            au[3] = (Au[b][r0 + 8][4 * ks + 2 + q / 2] >> sh) & 0x0f0f0f0fu;
            Cg[0] = myl_dp4a(ag[2], eins, myl_dp4a(ag[0], eins, Cg[0]));
            Cg[1] = myl_dp4a(ag[3], eins, myl_dp4a(ag[1], eins, Cg[1]));
            Cu[0] = myl_dp4a(au[2], eins, myl_dp4a(au[0], eins, Cu[0]));
            Cu[1] = myl_dp4a(au[3], eins, myl_dp4a(au[1], eins, Cu[1]));
            MYL_ABROLLEN
            for (int nt = 0; nt < 2; nt++) {
                const int tk = 8 * nt + g;
                unsigned int bh[2];
                unsigned int bl[2];
                bh[0] = Bh[b][tk][8 * ks + q];
                bh[1] = Bh[b][tk][8 * ks + 4 + q];
                bl[0] = Bl[b][tk][8 * ks + q];
                bl[1] = Bl[b][tk][8 * ks + 4 + q];
                XH[nt] = myl_dp4a(bh[1], eins, myl_dp4a(bh[0], eins, XH[nt]));
                XL[nt] = myl_dp4a(bl[1], eins, myl_dp4a(bl[0], eins, XL[nt]));
                myl_mma_s8(Hg[nt], ag, bh);
                myl_mma_s8(Lg[nt], ag, bl);
                myl_mma_s8(Hu[nt], au, bh);
                myl_mma_s8(Lu[nt], au, bl);
            }
        }
        if (s & 1) {
            const int gi = s / 2;
            myl_i64 xs2[2][2];
            MYL_ABROLLEN
            for (int nt = 0; nt < 2; nt++) {
                myl_i64 xsum = 256 * (myl_i64)XH[nt] + (myl_i64)XL[nt] + 128 * 32;
                for (int weite = 1; weite < 4; weite *= 2) {
                    xsum += myl_tausch(xsum, weite);
                }
                for (int e = 0; e < 2; e++) {
                    const unsigned int lo = myl_holen((unsigned int)((myl_u64)xsum & 0xffffffffu), (2 * q + e) * 4);
                    const unsigned int hi = myl_holen((unsigned int)((myl_u64)xsum >> 32), (2 * q + e) * 4);
                    xs2[nt][e] = (myl_i64)(((myl_u64)hi << 32) | (myl_u64)lo);
                }
                XH[nt] = 0;
                XL[nt] = 0;
            }
            tc4pk_gruppe(gzg, gi, Cg, Hg, Lg, Sg, xs2[0], xs2[1]);
            tc4pk_gruppe(gzu, gi, Cu, Hu, Lu, Su, xs2[0], xs2[1]);
        }
        if (weiter) {
            for (int i = 0; i < 4; i++) {
                Ag[b ^ 1][f / 2][4 * (f % 2) + i] = vg.w[i];
                Au[b ^ 1][f / 2][4 * (f % 2) + i] = vu.w[i];
                if (laedt_b) {
                    if (lb_teil >= 4) {
                        Bl[b ^ 1][lb_tz][lb_w + i] = vb.w[i];
                    } else {
                        Bh[b ^ 1][lb_tz][lb_w + i] = vb.w[i];
                    }
                }
            }
        }
        __syncthreads();
    }
    MYL_ABROLLEN
    for (int nt = 0; nt < 2; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            const myl_i64 z = zeile0 + 16 * warp + g + (r >= 2 ? 8 : 0);
            const int c = tok0 + 8 * nt + 2 * q + (r & 1);
            if (z >= t.zeilen || c >= n) {
                continue;
            }
            myl_i16* aus = (myl_i16*)auss[anfang + c];
            const myl_i16 gg = klemmen(umskalieren(Sg[nt][r], (int)((const myl_i8*)t.abstaende)[z]));
            const myl_i16 uu = klemmen(umskalieren(Su[nt][r], (int)((const myl_i8*)t2.abstaende)[z]));
            const myl_u64* pp = (const myl_u64*)t2.aus;
            const myl_i16* lut = (const myl_i16*)pp[0];
            const myl_i32* pz = (const myl_i32*)(pp + 1);
            const myl_i32 dom = rescale32((myl_i32)gg, pz[4], pz[1]);
            const myl_i64 akt = silu_nach(dom, lut, pz[0], pz[2], pz[1], pz[3]);
            aus[z] = klemmen16(rescale64(akt * (myl_i64)uu, pz[3] + pz[5], pz[6]));
        }
    }
}

// Die Wahrscheinlichkeiten in Kacheln, gleich zerlegt: je Token und Kopf die
// Exponenten (aus den Punkten der Ablage und dem Groessten neu gebildet wie
// in `myl_kachel_exp`, nicht gespeichert und wieder gelesen) durch ihre Summe (aus der Hilfe), genau wie
// `myl_kachel_pv`, dann je vier Positionen in Bytes (`zerlegen4`) hinter die
// Ablage (`ka_wb`: je Kopf `kap / 4` Woerter hoch, dann ebenso viele tief);
// Positionen ab n als Null. Gitter (Koepfe, Abschnitte zu 4 * 256
// Positionen, Token), ein Faden je vier Positionen.
MYL_GERAET unsigned int* ka_wb(myl_u64 ablage, int koepfe, int kap) {
    return (unsigned int*)(ablage + 4 * (myl_u64)koepfe * kap);
}

MYL_KERN void myl_kachel_norm(const myl_u64* zeilen, const myl_i16* lut, int kap, int frac, int laenge,
                              int lut_schieb) {
    const int h = (int)blockIdx.x;
    const int koepfe = (int)gridDim.x;
    const int u = (int)blockIdx.z;
    const int n = (int)zeilen[(myl_i64)u * KA_ZEILE + 4];
    const int q = (int)blockIdx.y * (int)blockDim.x + (int)threadIdx.x;
    if (4 * q >= n) {
        return;
    }
    const myl_u64 ablage = zeilen[(myl_i64)u * KA_ZEILE + 1];
    const myl_i32* w = (const myl_i32*)ablage + (myl_i64)h * kap;
    const myl_u64 hilfe = zeilen[(myl_i64)u * KA_ZEILE + 2];
    const myl_i32 s = (myl_i32)ka_summe(hilfe)[h];
    const myl_i32 m = ka_groesstes(hilfe)[h];
    const myl_i32 lut_eins = (myl_i32)lut[0];
    const myl_i32 eins = (myl_i32)1 << frac;
    myl_i32 x[4];
    for (int e = 0; e < 4; e++) {
        const int p = 4 * q + e;
        myl_i32 wert = 0;
        if (p < n) {
            if (s == 0) {
                const myl_i32 basis = eins / n;
                const myl_i32 rest = eins - basis * n;
                wert = basis + (p < rest ? 1 : 0);
            } else {
                const myl_i32 ex = exp_nach(saett_minus32(m, w[p]), lut, laenge, lut_schieb, lut_eins);
                const myl_i32 num = mal32(ex, eins);
                const myl_i32 qq = num / s;
                const myl_i32 r = num % s;
                const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
                const myl_i64 nenner = s < 0 ? -(myl_i64)s : (myl_i64)s;
                if (doppelt > nenner || (doppelt == nenner && (qq & 1) != 0)) {
                    wert = ((num > 0) == (s > 0)) ? qq + 1 : qq - 1;
                } else {
                    wert = qq;
                }
            }
        }
        x[e] = wert;
    }
    // ⚑ Ohne Vorzeichen (2026-12-14): 0 <= w <= 2^frac <= 2^14 (jeder
    // Exponent ist hoechstens ihre Summe), also w = 256 hoch + tief mit
    // Bytes 0..64 und 0..255; eine Null sind die Bytes 0 (`myl_tc_pv`
    // ueberspringt Nullkacheln).
    unsigned int* wb = ka_wb(ablage, koepfe, kap) + (myl_i64)h * (kap / 2);
    unsigned int hoch = 0;
    unsigned int tief = 0;
    for (int e = 0; e < 4; e++) {
        hoch |= ((unsigned int)(x[e] >> 8) & 0xffu) << (8 * e);
        tief |= ((unsigned int)x[e] & 0xffu) << (8 * e);
    }
    wb[q] = hoch;
    wb[kap / 4 + q] = tief;
}

// ⚑ **P mal V in Kacheln auf den Tensor Cores** (nach `myl_kachel_norm`,
// hoechstens 14 Bit je Wahrscheinlichkeit): 16 Token mal 8 Abfragekoepfe (128
// Zeilen wie `myl_tc_punkte`) mal `TC_D` Dimensionen (64; mit 32 doppelt so
// viele Ladevorgaenge, bei 64 k 106 statt 100 s), Gitter (KV-Koepfe,
// Abschnitte zu `TC_PV` Positionen, Kacheln mal Dimensionsscheiben). Die
// Wahrscheinlichkeiten (A, je Zeile die Positionen am Stueck) und die Werte
// (B; je Schritt 32 Positionen mal 64 Dimensionen in den gemeinsamen
// Speicher, umgestellt) in Bytes zerlegt. ⚑ Seit 2026-12-14 ohne Versatz:
// w = 256 wh + wl (beide ohne Vorzeichen, `myl_kachel_norm`), v = 256 vh + vl
// (vh mit, vl ohne Vorzeichen), also w v = 65536 wh vh + 256 (wh vl + wl vh)
// + wl vl ohne Korrekturglieder (`myl_mma_vz`); ueber 4096 Positionen bleiben
// HH, HL + LH und LL unter 2^29 in int32. Ein Schritt, in dem alle 16 Zeilen
// eines Warps nur Nullen haben, traegt exakt 0 bei und faellt weg (bei 64 k
// 38 % der Schritte). Dann in int64 atomar in die Hilfe: dieselbe Summe.
// Grenzen: `d` durch `TC_D` teilbar.
#define TC_D 64
// Positionen je Fadengruppe von P mal V (4096: jede Fadengruppe faellt ihre
// Summen atomar in die Hilfe; mit 256 bekam bei 128 k jeder Wert rund 512
// atomare Additionen; 64 k: 90,8 -> 85,4 s mit 2048, 84,7 s mit 4096). In
// int32 bleiben HH, HL + LH und LL ueber 4096 Positionen unter 2^27.
#define TC_PV 4096
MYL_KERN void myl_tc_pv(const myl_u64* zeilen, const myl_i16* v, int tokens, int gruppe, int d, int kap) {
    __shared__ unsigned int vh_s[TC_D][9];
    __shared__ unsigned int vl_s[TC_D][9];
    // ⚑ Reihenfolge der Bloecke (2026-12-14): die Karte verteilt sie in der
    // Folge x + gridDim.x (y + gridDim.y z); hier laufen zuerst die
    // Dimensionsscheiben derselben Wahrscheinlichkeiten, dann die Token-
    // Kacheln desselben Abschnitts, damit P und V im L2 wiederkommen (vorher
    // lagen die Scheiben eines P weit auseinander: 36 % Treffer im L2).
    const int scheiben = d / TC_D;
    const int kacheln = (int)gridDim.z / scheiben;
    int lin = (int)blockIdx.x + (int)gridDim.x * ((int)blockIdx.y + (int)gridDim.y * (int)blockIdx.z);
    const int i0 = (lin % scheiben) * TC_D;
    lin /= scheiben;
    const int u0 = (lin % kacheln) * TC_T;
    lin /= kacheln;
    const int G = lin % (int)gridDim.x;
    const int p0 = (lin / (int)gridDim.x) * TC_PV;
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int t = l % 4;
    int nmax = 0;
    for (int uu = 0; uu < TC_T; uu++) {
        if (u0 + uu < tokens) {
            const int nu = (int)zeilen[(myl_i64)(u0 + uu) * KA_ZEILE + 4];
            nmax = nu > nmax ? nu : nmax;
        }
    }
    if (p0 >= nmax) {
        return;
    }
    const int ende = p0 + TC_PV < nmax ? p0 + TC_PV : nmax;
    const int u_a = u0 + 2 * warp;
    const int u_b = u_a + 1;
    const bool kopf = g < gruppe;
    const int n_a = u_a < tokens ? (int)zeilen[(myl_i64)u_a * KA_ZEILE + 4] : 0;
    const int n_b = u_b < tokens ? (int)zeilen[(myl_i64)u_b * KA_ZEILE + 4] : 0;
    const int koepfe = (int)gridDim.x * gruppe;
    const unsigned int* w_a = (u_a < tokens && kopf)
                                  ? ka_wb(zeilen[(myl_i64)u_a * KA_ZEILE + 1], koepfe, kap) +
                                        (myl_i64)(G * gruppe + g) * (kap / 2)
                                  : (const unsigned int*)0;
    const unsigned int* w_b = (u_b < tokens && kopf)
                                  ? ka_wb(zeilen[(myl_i64)u_b * KA_ZEILE + 1], koepfe, kap) +
                                        (myl_i64)(G * gruppe + g) * (kap / 2)
                                  : (const unsigned int*)0;
    const myl_i16* vh = v + (myl_i64)G * kap * d;
    myl_i32 hh[TC_D / 8][4];
    myl_i32 mi[TC_D / 8][4];
    myl_i32 ll[TC_D / 8][4];
    MYL_ABROLLEN
    for (int nt = 0; nt < TC_D / 8; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            hh[nt][r] = 0;
            mi[nt][r] = 0;
            ll[nt][r] = 0;
        }
    }
    // ⚑ Vorab geladen (2026-12-14): Werte und Wahrscheinlichkeiten des
    // naechsten Schritts kommen in Register, waehrend der laufende rechnet.
    const int di = f % TC_D;
    const int wq0 = f / TC_D;
    const int wq_schritt = (int)blockDim.x / TC_D;
    myl_i32 vx[8 * TC_D / 256][4];
    unsigned int nh[4];
    unsigned int nl[4];
    auto laden = [&](int k0) {
        for (int it = 0; it < 8 * TC_D / 256; it++) {
            const int wq = wq0 + it * wq_schritt;
            for (int r = 0; r < 4; r++) {
                const int p = k0 + 4 * wq + r;
                vx[it][r] = (wq < 8 && p < ende) ? (myl_i32)vh[(myl_i64)p * d + i0 + di] : 0;
            }
        }
        // Die Wahrscheinlichkeiten der beiden Zeilen, schon zerlegt
        // (`myl_kachel_norm`); ab n und ab dem Ende des Abschnitts die Bytes
        // der Null (die Norm schreibt nur Woerter, die vor n beginnen, mit
        // Nullen ab n; ein Abschnitt endet auf einem Vielfachen von vier oder
        // bei n).
        for (int r = 0; r < 4; r++) {
            const unsigned int* w = (r & 1) ? w_b : w_a;
            const int nu = (r & 1) ? n_b : n_a;
            const int s0 = k0 + 4 * t + ((r & 2) ? 16 : 0);
            const bool da = w && s0 < nu && s0 < ende;
            nh[r] = da ? w[s0 / 4] : 0u;
            nl[r] = da ? w[kap / 4 + s0 / 4] : 0u;
        }
    };
    laden(p0);
    for (int k0 = p0; k0 < ende; k0 += 32) {
        for (int it = 0; it < 8 * TC_D / 256; it++) {
            const int wq = wq0 + it * wq_schritt;
            if (wq < 8) {
                // v = 256 (v >> 8) + (v & 255): oben mit, unten ohne Vorzeichen.
                unsigned int hoch = 0;
                unsigned int tief = 0;
                for (int e = 0; e < 4; e++) {
                    hoch |= ((unsigned int)(vx[it][e] >> 8) & 0xffu) << (8 * e);
                    tief |= ((unsigned int)vx[it][e] & 0xffu) << (8 * e);
                }
                vh_s[di][wq] = hoch;
                vl_s[di][wq] = tief;
            }
        }
        unsigned int ah[4];
        unsigned int al[4];
        for (int r = 0; r < 4; r++) {
            ah[r] = nh[r];
            al[r] = nl[r];
        }
        __syncthreads();
        if (k0 + 32 < ende) {
            laden(k0 + 32);
        }
        // Nur Nullen in den 16 Zeilen des Warps: der Schritt traegt exakt 0
        // bei (keine Korrekturglieder mehr), also faellt er weg.
        const bool etwas = (ah[0] | ah[1] | ah[2] | ah[3] | al[0] | al[1] | al[2] | al[3]) != 0u;
        if (myl_irgendein(etwas)) {
        MYL_ABROLLEN
        for (int nt = 0; nt < TC_D / 8; nt++) {
            unsigned int bh[2];
            unsigned int bl[2];
            bh[0] = vh_s[nt * 8 + g][t];
            bh[1] = vh_s[nt * 8 + g][4 + t];
            bl[0] = vl_s[nt * 8 + g][t];
            bl[1] = vl_s[nt * 8 + g][4 + t];
            myl_mma_vz<true, false>(hh[nt], ah, bh);
            myl_mma_vz<true, true>(mi[nt], ah, bl);
            myl_mma_vz<true, false>(mi[nt], al, bh);
            myl_mma_vz<true, true>(ll[nt], al, bl);
        }
        }
        __syncthreads();
    }
    MYL_ABROLLEN
    for (int nt = 0; nt < TC_D / 8; nt++) {
        MYL_ABROLLEN
        for (int r = 0; r < 4; r++) {
            const bool unten = r >= 2;
            const int u = unten ? u_b : u_a;
            const int spalte = nt * 8 + 2 * t + (r & 1);
            if (kopf && u < tokens && p0 < (unten ? n_b : n_a)) {
                const myl_i64 s = 65536 * (myl_i64)hh[nt][r] + 256 * (myl_i64)mi[nt][r] + (myl_i64)ll[nt][r];
                myl_u64* pv = ka_pv(zeilen[(myl_i64)u * KA_ZEILE + 2]);
                myl_atomar_plus64(pv + (myl_i64)(G * gruppe + g) * d + i0 + spalte, (myl_u64)s);
            }
        }
    }
}

MYL_KERN void myl_kachel_summe(const myl_u64* zeilen, int d, int frac) {
    const int h = (int)blockIdx.x;
    const int u = (int)blockIdx.z;
    const myl_u64 hilfe = zeilen[(myl_i64)u * KA_ZEILE + 2];
    myl_i16* aus = (myl_i16*)zeilen[(myl_i64)u * KA_ZEILE + 3];
    myl_u64* pv = ka_pv(hilfe) + (myl_i64)h * d;
    for (int i = (int)threadIdx.x; i < d; i += (int)blockDim.x) {
        aus[(myl_i64)h * d + i] = klemmen16(rr64((myl_i64)pv[i], frac));
        pv[i] = 0;
    }
    if (threadIdx.x == 0) {
        ka_groesstes(hilfe)[h] = -2147483647 - 1;
        ka_summe(hilfe)[h] = 0;
    }
}

// ⚑ Mit Norm ueber mehrere Fadengruppen (2026-12-13): Alle rechnen ihren
// Teil des Residuals; die letzte, die fertig wird (Zaehler `zaehler`, danach
// wieder null), rechnet die Norm ueber den ganzen Vektor. Vorher rechnete
// eine einzige Gruppe alles, 15 us je Start.
MYL_GERAET void normwert_schreiben(myl_i16* aus, int i, myl_i64 prod, int schieb);

MYL_GERAET void myl_residual_norm_rumpf(const myl_i16* a, const myl_u8* fa, const myl_u8* facc, const myl_i16* b,
                                const myl_i32* gewichte, const myl_i16* geteilt, const myl_i16* tor_roh,
                                const myl_i16* sig_lut, const myl_u8* fo, myl_i16* r_aus, const myl_i8* gamma,
                                const myl_u8* gs, const myl_i16* rsqrt, myl_i16* n_aus, unsigned int* zaehler,
                                myl_u64* quad, const myl_i8* teil_abst, int n, int misch, int k,
                                int frac, int tor_frac, int sig_laenge, int sig_versatz, int sig_ein, int sig_aus,
                                int mit_norm, int rsqrt_laenge, int lut_ein, int lut_aus, int inv_n, int aus_frac,
                                int bezug, int teile) {
    __shared__ myl_u64 hoch[KW_HOECHSTENS];
    __shared__ myl_u64 tief[KW_HOECHSTENS];
    __shared__ int ablage[KW_HOECHSTENS];
    const int f = (int)threadIdx.x;
    myl_i64 tor = 0;
    if (misch == 1 || misch == 3) {
        const myl_i32 dom = rescale32((myl_i32)tor_roh[0], tor_frac, sig_ein);
        tor = sigmoid_nach(dom, sig_lut, sig_laenge, sig_versatz, sig_aus);
    }
    const int start = (int)(blockIdx.x * blockDim.x) + f;
    const int schritt = (int)(gridDim.x * blockDim.x);
    if (mit_norm && bezug >= 0) {
        tief[f] = 0;
    }
    for (int i = start; i < n; i += schritt) {
        myl_i64 bi;
        if (misch == 2) {
            // Teilsummen einer Ausgangsprojektion (`b` als int64, je Karte n
            // Werte): zusammen, dann wie `aus_schreiben`.
            const myl_i64* p = (const myl_i64*)b;
            myl_i64 summe = 0;
            for (int c = 0; c < teile; c++) {
                summe += p[(myl_i64)c * n + i];
            }
            bi = (myl_i64)klemmen(umskalieren(summe, (int)teil_abst[i]));
        } else if (misch == 3) {
            // Teilsummen des Gemischs (`b`) und des geteilten Experten
            // (`geteilt`), beide int64 je Karte; dann wie `misch == 1`.
            const myl_i64* p = (const myl_i64*)b;
            const myl_i64* q = (const myl_i64*)geteilt;
            myl_i64 summe = 0;
            myl_i64 gsumme = 0;
            for (int c = 0; c < teile; c++) {
                summe += p[(myl_i64)c * n + i];
                gsumme += q[(myl_i64)c * n + i];
            }
            const myl_i16 gemischt = klemmen16(rr64(summe, frac));
            const myl_i16 g = klemmen(umskalieren(gsumme, (int)teil_abst[i]));
            bi = (myl_i64)klemmen16((myl_i64)gemischt + rr64((myl_i64)g * tor, sig_aus));
        } else if (misch) {
            myl_i64 akku = 0;
            for (int j = 0; j < k; j++) {
                akku += (myl_i64)b[(myl_i64)j * n + i] * (myl_i64)gewichte[j];
            }
            const myl_i16 gemischt = klemmen16(rr64(akku, frac));
            bi = (myl_i64)klemmen16((myl_i64)gemischt + rr64((myl_i64)geteilt[i] * tor, sig_aus));
        } else {
            bi = (myl_i64)b[i];
        }
        const myl_i64 h = rescale64((myl_i64)a[i], (int)fa[i], (int)facc[i]);
        const myl_i16 r = klemmen16(rescale64(h + bi, (int)facc[i], (int)fo[i]));
        r_aus[i] = r;
        if (mit_norm && bezug >= 0) {
            // Der Summand der Quadratsumme auf der festen Skala `bezug` (das
            // Groesste von fo). Der Wirt waehlt diesen Weg nur, wenn
            // 30 + 2 (bezug - kleinstes fo) + log2(n) <= 63: dann ist die
            // ganze Summe exakt in 64 Bit.
            tief[f] += (myl_u64)((myl_i64)r * (myl_i64)r) << (2 * (bezug - (int)fo[i]));
        }
    }
    if (!mit_norm) {
        return;
    }
    __shared__ int letzter;
    if (bezug >= 0) {
        // ⚑ Schneller Weg (2026-12-13): Die Summe der Gruppe als Baum, dann
        // atomar auf `quad[0]` (eine exakte Ganzzahlsumme, also gleich in
        // jeder Reihenfolge).
        __syncthreads();
        for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
            if (f < weite) {
                tief[f] += tief[f + weite];
            }
            __syncthreads();
        }
        if (f == 0) {
            myl_atomar_plus64(quad, tief[0]);
        }
    }
    myl_zaun();
    __syncthreads();
    if (f == 0) {
        letzter = myl_atomar_plus(zaehler, 1u) == gridDim.x - 1 ? 1 : 0;
    }
    __syncthreads();
    if (!letzter) {
        return;
    }
    myl_zaun();
    if (bezug < 0) {
        rmsnorm_zeile(r_aus, fo, 1, gamma, gs, rsqrt, n_aus, n, rsqrt_laenge, lut_ein, lut_aus, inv_n, 0, aus_frac,
                      hoch, tief, ablage);
        if (f == 0) {
            *zaehler = 0;
        }
        return;
    }
    // Die letzte Gruppe: aus der Summe die Skala wie `rmsnorm_kern`, dann
    // alle Ausgaben.
    const myl_i128 akku = (myl_i128)quad[0];
    __syncthreads();
    if (f == 0) {
        *zaehler = 0;
        quad[0] = 0;
    }
    if (akku == 0) {
        for (int i = f; i < n; i += (int)blockDim.x) {
            n_aus[i] = 0;
        }
        return;
    }
    myl_i128 m = (akku * (myl_i128)inv_n) >> 20;
    const myl_i128 groesst = (myl_i128)(rsqrt_laenge - 1);
    const int q = rms_stufe(m, groesst);
    myl_i128 idx = rr128(m, q);
    idx = idx > groesst ? groesst : (idx < 0 ? 0 : idx);
    const myl_i64 wert = (myl_i64)rsqrt[(int)idx];
    const int basis = lut_aus + lut_ein / 2 + q / 2 - bezug - aus_frac;
    // ⚑ Erst laden, dann rechnen (2026-12-14): Je Faden bis zu 8 Werte auf
    // einmal. Vorher wartete jede Runde einzeln auf den Speicher, weil das
    // Schreiben nach `n_aus` die Ladevorgaenge der naechsten Runde nicht
    // ueberholen durfte (die Zeiger koennten sich ueberlappen).
    const int bd = (int)blockDim.x;
    for (int i0 = f; i0 < n; i0 += 8 * bd) {
        myl_i32 rv[8];
        myl_i32 gv[8];
        int sv[8];
        for (int u = 0; u < 8; u++) {
            const int i = i0 + u * bd;
            if (i < n) {
                rv[u] = (myl_i32)r_aus[i];
                gv[u] = (myl_i32)gamma[i];
                sv[u] = basis + (int)gs[i] + (int)fo[i];
            } else {
                rv[u] = 0;
                gv[u] = 0;
                sv[u] = 0;
            }
        }
        for (int u = 0; u < 8; u++) {
            const int i = i0 + u * bd;
            if (i >= n) {
                break;
            }
            normwert_schreiben(n_aus, i, (myl_i64)rv[u] * wert * (myl_i64)gv[u], sv[u]);
        }
    }
}

MYL_KERN void myl_residual_norm(const myl_i16* a, const myl_u8* fa, const myl_u8* facc, const myl_i16* b,
                                const myl_i32* gewichte, const myl_i16* geteilt, const myl_i16* tor_roh,
                                const myl_i16* sig_lut, const myl_u8* fo, myl_i16* r_aus, const myl_i8* gamma,
                                const myl_u8* gs, const myl_i16* rsqrt, myl_i16* n_aus, unsigned int* zaehler,
                                myl_u64* quad, const myl_i8* teil_abst, int n, int misch, int k,
                                int frac, int tor_frac, int sig_laenge, int sig_versatz, int sig_ein, int sig_aus,
                                int mit_norm, int rsqrt_laenge, int lut_ein, int lut_aus, int inv_n, int aus_frac,
                                int bezug, int teile) {
    myl_residual_norm_rumpf(a, fa, facc, b, gewichte, geteilt, tor_roh, sig_lut, fo, r_aus, gamma, gs, rsqrt, n_aus,
                            zaehler, quad, teil_abst, n, misch, k, frac, tor_frac, sig_laenge, sig_versatz, sig_ein,
                            sig_aus, mit_norm, rsqrt_laenge, lut_ein, lut_aus, inv_n, aus_frac, bezug, teile);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_residual_norm_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_residual_norm_rumpf((const myl_i16*)e[0], (const myl_u8*)e[1], (const myl_u8*)e[2], (const myl_i16*)e[3],
                            (const myl_i32*)e[4], (const myl_i16*)e[5], (const myl_i16*)e[6], (const myl_i16*)e[7],
                            (const myl_u8*)e[8], (myl_i16*)e[9], (const myl_i8*)e[10], (const myl_u8*)e[11],
                            (const myl_i16*)e[12], (myl_i16*)e[13], (unsigned int*)e[14], (myl_u64*)e[15],
                            (const myl_i8*)e[16], (int)e[17], (int)e[18], (int)e[19], (int)e[20], (int)e[21],
                            (int)e[22], (int)e[23], (int)e[24], (int)e[25], (int)e[26], (int)e[27], (int)e[28],
                            (int)e[29], (int)e[30], (int)e[31], (int)e[32], (int)e[33]);
}

// Ein Wert der Norm: `prod` um `schieb` umskalieren (rechts mit Runden,
// links mit Umlauf, ausserhalb mit Kappen) und nach `aus[i]` kappen.
MYL_GERAET void normwert_schreiben(myl_i16* aus, int i, myl_i64 prod, int schieb) {
    myl_i64 y;
    if (schieb > 0 && schieb <= 62) {
        y = rr64(prod, schieb);
    } else if (schieb <= 0 && schieb > -25) {
        y = umlauf_links(prod, -schieb);
    } else {
        const myl_i128 v = schieb >= 0 ? rr128((myl_i128)prod, schieb) : ((myl_i128)prod << (-schieb));
        y = v < -32768 ? -32768 : (v > 32767 ? 32767 : (myl_i64)v);
    }
    aus[i] = klemmen16(y);
}

// ⚑ **Der Zustandsschritt in Spaltenbloecken** (2026-12-13): Gitter (Koepfe,
// wd / 32), Fadengruppe (32, 16); jeder Faden haelt seine (hoechstens 8)
// Werte zwischen beiden Durchgaengen in Registern, also wird der Zustand
// einmal gelesen und einmal geschrieben statt je zweimal. Dieselbe Rechnung
// wie `myl_zustand_schritt`; die Skala des Kopfes braucht alle Spalten und
// kommt deshalb in `myl_zustand_aus`. Ausgabe je Spalte die rohe Summe in 128
// Bit (zwei Woerter, das untere zuerst).
// ⚑ **Je Warp zwei ganze Spalten** (2026-12-14): Warp `threadIdx.y` besitzt
// die Spalten `2 y` und `2 y + 1` des Blocks, Bahn `threadIdx.x` die Zeilen
// `x + 32 r` (r < 4). Beide Summen ueber die Zeilen laufen als Tausch im Warp
// (`myl_tausch`), ohne Schranke und gemeinsamen Speicher; vorher vier
// Schranken je Token und eine Schleife ueber 16 Zeilengruppen in einem Faden.
// Jede Addition ist exakt, die Reihenfolge aendert keine Zahl.
#define ZS_SPALTEN 32
#define ZS_GRUPPEN 16
#define ZS_ZEILEN 4
#define ZS_JE 8
// Die Eingaben eines Schritts, die ein Faden braucht (vorab ladbar, damit
// die Folge die Wartezeit des naechsten Tokens hinter dem laufenden
// versteckt).
struct ZsEingabe {
    myl_i32 kw[ZS_ZEILEN];
    myl_i32 qw[ZS_ZEILEN];
    myl_i32 v[2];
    myl_i64 gh;
    myl_i32 beta;
    myl_u64* akkus;
};

// `s_kopf`: der Schluesselkopf `blockIdx.x / faecher` (einmal je Block).
MYL_GERAET ZsEingabe zs_eingabe(const myl_i16* q, const myl_i16* k, const myl_i16* v, const myl_i64* g,
                                const myl_i16* beta, myl_u64* akkus, int sd, int wd, int s_kopf) {
    ZsEingabe e;
    const int h = (int)blockIdx.x;
    const int bahn = (int)threadIdx.x;
    const int b0 = (int)blockIdx.y * 2 * (int)blockDim.y + 2 * (int)threadIdx.y;
    MYL_ABROLLEN
    for (int r = 0; r < ZS_ZEILEN; r++) {
        const int a = bahn + 32 * r;
        e.kw[r] = a < sd ? (myl_i32)k[(myl_i64)s_kopf * sd + a] : 0;
        e.qw[r] = a < sd ? (myl_i32)q[(myl_i64)s_kopf * sd + a] : 0;
    }
    e.v[0] = (myl_i32)v[(myl_i64)h * wd + b0];
    e.v[1] = (myl_i32)v[(myl_i64)h * wd + b0 + 1];
    e.gh = g[h];
    e.beta = (myl_i32)beta[h];
    e.akkus = akkus;
    return e;
}

// ⚑ **Schmetterling ueber den Warp** (2026-12-25): aus (hi0, lo0, hi1, lo1) je
// Bahn die Summe des Werts (Spalte = Bit 4 der Bahn, Teil = Bit 3: 0 hi,
// 1 lo) ueber alle 32 Bahnen. In den ersten beiden Stufen gibt jede Bahn die
// Haelfte ihrer Werte ab, danach bleibt ein Wert: 6 Tausche statt 20 (vier
// Werte mal fuenf Stufen). Ganze Summen, jede Reihenfolge gibt dieselbe Zahl.
MYL_GERAET myl_i64 zs_schmetterling(myl_i64 hi0, myl_i64 lo0, myl_i64 hi1, myl_i64 lo1, int bahn) {
    const bool b4 = (bahn & 16) != 0;
    const myl_i64 a = (b4 ? hi1 : hi0) + myl_tausch(b4 ? hi0 : hi1, 16);
    const myl_i64 b = (b4 ? lo1 : lo0) + myl_tausch(b4 ? lo0 : lo1, 16);
    const bool b3 = (bahn & 8) != 0;
    myl_i64 x = (b3 ? b : a) + myl_tausch(b3 ? a : b, 8);
    MYL_ABROLLEN
    for (int m = 4; m > 0; m /= 2) {
        x += myl_tausch(x, m);
    }
    return x;
}

// Ein Schritt auf den Werten eines Fadens, ohne Laden und Speichern: `st`
// haelt seine Werte des Zustands davor und danach (`st[4 c + r]`: Spalte c,
// Zeile r seiner Bahn).
// `VOLL`: sd == 128, jede Bahn hat alle vier Zeilen (keine Bedingungen).
template <bool VOLL>
MYL_GERAET void zs_rechnen(myl_i64* st, const ZsEingabe& e, int sd, int wd, int zerfall, int kv_schieb,
                           int intern_wert, int wert_frac, int links) {
    const int h = (int)blockIdx.x;
    const int bahn = (int)threadIdx.x;
    const int b0 = (int)blockIdx.y * 2 * (int)blockDim.y + 2 * (int)threadIdx.y;
    // ⚑ int64 mal int16 in zwei Haelften (2026-12-14): s = hi 2^32 + lo mit
    // lo in [0, 2^32), also s k = (hi k) 2^32 + lo k. Beide Teilsummen
    // bleiben ueber hoechstens 128 Zeilen unter 2^54 in int64; erst die
    // Summe aller Zeilen wird in 128 Bit zusammengesetzt. Dieselbe ganze
    // Zahl wie die Summe der 128-Bit-Produkte, mit weniger Befehlen.
    // Der Zerfall mit zwei Produkten 32 mal 32 Bit, wo er in [0, 2^31)
    // liegt und 0 < zerfall < 64 (einheitlich je Kopf), sonst allgemein.
    const bool klein = e.gh >= 0 && e.gh < ((myl_i64)1 << 31) && zerfall > 0 && zerfall < 64;
    // Der verfallene Zustand ersetzt den alten gleich in `st` (der alte wird
    // nicht mehr gebraucht; spart 16 Register).
    myl_i64 hi[2] = {0, 0};
    myl_i64 lo[2] = {0, 0};
    MYL_ABROLLEN
    for (int c = 0; c < 2; c++) {
        MYL_ABROLLEN
        for (int r = 0; r < ZS_ZEILEN; r++) {
            const int j = ZS_ZEILEN * c + r;
            if (VOLL || bahn + 32 * r < sd) {
                st[j] = klein ? rr_mal_klein64(st[j], e.gh, zerfall) : rr_mal64(st[j], e.gh, zerfall);
                hi[c] += (myl_i64)(myl_i32)(st[j] >> 32) * (myl_i64)e.kw[r];
                lo[c] += (myl_i64)((myl_u64)st[j] & 0xffffffffull) * (myl_i64)e.kw[r];
            }
        }
    }
    // Die Summen ueber den Warp im Schmetterling; jede Bahn rechnet dann d
    // ihrer Spalte (Bit 4) und holt das der anderen.
    const myl_i64 x1 = zs_schmetterling(hi[0], lo[0], hi[1], lo[1], bahn);
    const myl_i64 y1 = myl_tausch(x1, 8);
    const bool teil_lo = (bahn & 8) != 0;
    const bool spalte1 = (bahn & 16) != 0;
    myl_i32 d[2];
    {
        // Dieselben Zahlen wie `abschneiden32(rr128(...))`: die unteren 32
        // Bit haengen nur an den unteren 64 Bit des Quotienten; das Produkt
        // `roh * beta` ist schon int64, also genuegt `rr64`.
        const myl_i32 kv_mem = (myl_i32)(unsigned int)(myl_u64)rr_haelften64(teil_lo ? y1 : x1, teil_lo ? x1 : y1, kv_schieb);
        const myl_i64 v_intern = umlauf_links((myl_i64)(spalte1 ? e.v[1] : e.v[0]), intern_wert);
        const myl_i64 roh = v_intern - (myl_i64)kv_mem;
        const myl_i64 prod = roh * (myl_i64)e.beta;
        const myl_i32 d_mein = (myl_i32)(unsigned int)(myl_u64)(wert_frac < 64 ? rr64(prod, wert_frac) : (myl_i64)rr128((myl_i128)prod, wert_frac));
        const myl_i32 d_ander = (myl_i32)myl_holen((unsigned int)d_mein, bahn ^ 16);
        d[0] = spalte1 ? d_ander : d_mein;
        d[1] = spalte1 ? d_mein : d_ander;
    }
    MYL_ABROLLEN
    for (int c = 0; c < 2; c++) {
        hi[c] = 0;
        lo[c] = 0;
    }
    MYL_ABROLLEN
    for (int c = 0; c < 2; c++) {
        MYL_ABROLLEN
        for (int r = 0; r < ZS_ZEILEN; r++) {
            const int j = ZS_ZEILEN * c + r;
            if (VOLL || bahn + 32 * r < sd) {
                myl_i64 s = st[j];
                if (e.kw[r] != 0) {
                    s = umlauf_plus(s, umlauf_links((myl_i64)e.kw[r] * (myl_i64)d[c], links));
                }
                st[j] = s;
                hi[c] += (myl_i64)(myl_i32)(s >> 32) * (myl_i64)e.qw[r];
                lo[c] += (myl_i64)((myl_u64)s & 0xffffffffull) * (myl_i64)e.qw[r];
            }
        }
    }
    const myl_i64 x2 = zs_schmetterling(hi[0], lo[0], hi[1], lo[1], bahn);
    const myl_i64 y2 = myl_tausch(x2, 8);
    // Bahn 0 (Spalte 0) und 16 (Spalte 1) halten hi, ihr Nachbar 8 weiter lo.
    if ((bahn & 15) == 0) {
        const int c = bahn >> 4;
        const myl_u128 summe = (myl_u128)((myl_i128)x2 * ((myl_i128)1 << 32) + (myl_i128)y2);
        e.akkus[((myl_i64)h * wd + b0 + c) * 2] = (myl_u64)summe;
        e.akkus[((myl_i64)h * wd + b0 + c) * 2 + 1] = (myl_u64)(summe >> 64);
    }
}

// Der Zustand eines Blocks (hoechstens 128 Zeilen mal `2 blockDim.y` <= 32
// Spalten) laeuft beim
// Laden und Speichern durch eine Kachel im gemeinsamen Speicher (eine Spalte
// Polster gegen Bankkonflikte): so liest und schreibt ein Warp nebeneinander
// liegende Spalten statt je Bahn eine andere Zeile.
#define ZS_KACHEL (ZS_SPALTEN + 1)
MYL_GERAET myl_i64* zs_kachel() {
    __shared__ myl_i64 kachel[ZS_ZEILEN * 32 * ZS_KACHEL];
    return kachel;
}

MYL_GERAET void zs_laden(const myl_i64* werte, myl_i64* st, int sd, int wd) {
    myl_i64* kachel = zs_kachel();
    const int spalten = 2 * (int)blockDim.y;
    const myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd + (myl_i64)blockIdx.y * spalten;
    const int f = (int)threadIdx.x + 32 * (int)threadIdx.y;
    for (int i = f; i < sd * spalten; i += 32 * (int)blockDim.y) {
        kachel[(i / spalten) * ZS_KACHEL + i % spalten] = S[(myl_i64)(i / spalten) * wd + i % spalten];
    }
    __syncthreads();
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.x + 32 * (j % ZS_ZEILEN);
        st[j] = a < sd ? kachel[a * ZS_KACHEL + 2 * (int)threadIdx.y + j / ZS_ZEILEN] : 0;
    }
    __syncthreads();
}

MYL_GERAET void zs_speichern(myl_i64* werte, const myl_i64* st, int sd, int wd) {
    myl_i64* kachel = zs_kachel();
    const int spalten = 2 * (int)blockDim.y;
    myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd + (myl_i64)blockIdx.y * spalten;
    const int f = (int)threadIdx.x + 32 * (int)threadIdx.y;
    __syncthreads();
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.x + 32 * (j % ZS_ZEILEN);
        if (a < sd) {
            kachel[a * ZS_KACHEL + 2 * (int)threadIdx.y + j / ZS_ZEILEN] = st[j];
        }
    }
    __syncthreads();
    for (int i = f; i < sd * spalten; i += 32 * (int)blockDim.y) {
        S[(myl_i64)(i / spalten) * wd + i % spalten] = kachel[(i / spalten) * ZS_KACHEL + i % spalten];
    }
}

// Ohne Kachel (die Folge laedt und speichert nur einmal je Stueck; eine
// Kachel von 33 KB liesse nur zwei Bloecke je SM zu).
MYL_GERAET void zs_laden_direkt(const myl_i64* werte, myl_i64* st, int sd, int wd) {
    const myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd;
    const int b0 = (int)blockIdx.y * 2 * (int)blockDim.y + 2 * (int)threadIdx.y;
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.x + 32 * (j % ZS_ZEILEN);
        st[j] = a < sd ? S[(myl_i64)a * wd + b0 + j / ZS_ZEILEN] : 0;
    }
}

MYL_GERAET void zs_speichern_direkt(myl_i64* werte, const myl_i64* st, int sd, int wd) {
    myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd;
    const int b0 = (int)blockIdx.y * 2 * (int)blockDim.y + 2 * (int)threadIdx.y;
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.x + 32 * (j % ZS_ZEILEN);
        if (a < sd) {
            S[(myl_i64)a * wd + b0 + j / ZS_ZEILEN] = st[j];
        }
    }
}

MYL_KERN void myl_zustand_spalten(myl_i64* werte, const myl_i16* q, const myl_i16* k, const myl_i16* v,
                                  const myl_i64* g, const myl_i16* beta, myl_u64* akkus, int sd, int wd,
                                  int faecher, int zerfall, int kv_schieb, int intern_wert, int wert_frac,
                                  int links) {
    myl_i64 st[ZS_JE];
    zs_laden(werte, st, sd, wd);
    const ZsEingabe e = zs_eingabe(q, k, v, g, beta, akkus, sd, wd, (int)blockIdx.x / faecher);
    if (sd == 32 * ZS_ZEILEN) {
        zs_rechnen<true>(st, e, sd, wd, zerfall, kv_schieb, intern_wert, wert_frac, links);
    } else {
        zs_rechnen<false>(st, e, sd, wd, zerfall, kv_schieb, intern_wert, wert_frac, links);
    }
    zs_speichern(werte, st, sd, wd);
}

// ⚑ **Der Zustandsschritt schmal** (2026-12-25, `myl_zustand_spalten_schmal`,
// beim Dekodieren im Stromweg): wie `myl_zustand_spalten`, aber Fadengruppen
// zu 4 statt 16 Warps (8 Spalten) und eine Kachel nur fuer sie (9 Spalten
// mit Polster, 9 KB statt 34 KB). Mit 16 Warps zu 79 Registern passte ein
// Block auf einen SM, und 128 Bloecke liefen auf 84 SMs in zwei Wellen; so
// sind es 512 Bloecke, sieben je SM, alle in einer Welle. Dieselbe Rechnung
// je Spalte, also dieselben Zahlen.
#define ZS_SCHMAL_KACHEL 9
MYL_GERAET myl_i64* zs_kachel_schmal() {
    __shared__ myl_i64 kachel[ZS_ZEILEN * 32 * ZS_SCHMAL_KACHEL];
    return kachel;
}

MYL_KERN void MYL_GRENZEN(128, 7) myl_zustand_spalten_schmal(myl_i64* werte, const myl_i16* q, const myl_i16* k,
                                                             const myl_i16* v, const myl_i64* g, const myl_i16* beta,
                                                             myl_u64* akkus, int sd, int wd, int faecher,
                                                             int zerfall, int kv_schieb, int intern_wert,
                                                             int wert_frac, int links) {
    myl_i64 st[ZS_JE];
    myl_i64* kachel = zs_kachel_schmal();
    const int spalten = 2 * (int)blockDim.y;
    myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd + (myl_i64)blockIdx.y * spalten;
    const int f = (int)threadIdx.x + 32 * (int)threadIdx.y;
    for (int i = f; i < sd * spalten; i += 32 * (int)blockDim.y) {
        kachel[(i / spalten) * ZS_SCHMAL_KACHEL + i % spalten] = S[(myl_i64)(i / spalten) * wd + i % spalten];
    }
    __syncthreads();
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.x + 32 * (j % ZS_ZEILEN);
        st[j] = a < sd ? kachel[a * ZS_SCHMAL_KACHEL + 2 * (int)threadIdx.y + j / ZS_ZEILEN] : 0;
    }
    const ZsEingabe e = zs_eingabe(q, k, v, g, beta, akkus, sd, wd, (int)blockIdx.x / faecher);
    if (sd == 32 * ZS_ZEILEN) {
        zs_rechnen<true>(st, e, sd, wd, zerfall, kv_schieb, intern_wert, wert_frac, links);
    } else {
        zs_rechnen<false>(st, e, sd, wd, zerfall, kv_schieb, intern_wert, wert_frac, links);
    }
    __syncthreads();
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.x + 32 * (j % ZS_ZEILEN);
        if (a < sd) {
            kachel[a * ZS_SCHMAL_KACHEL + 2 * (int)threadIdx.y + j / ZS_ZEILEN] = st[j];
        }
    }
    __syncthreads();
    for (int i = f; i < sd * spalten; i += 32 * (int)blockDim.y) {
        S[(myl_i64)(i / spalten) * wd + i % spalten] = kachel[(i / spalten) * ZS_SCHMAL_KACHEL + i % spalten];
    }
}

// ⚑ **Der Zustandsschritt fuer eine Folge von Token** (gebuendelter Vorlauf,
// 2026-12-14): je Token eine Zeile in `tafel` mit den Argumenten des
// Einzelstarts (derselbe Zustand `werte` in jeder). Jede Fadengruppe besitzt
// ihre Spalten ganz, also laedt sie ihren Teil des Zustands einmal, rechnet
// die Token der Reihe nach in Registern und speichert ihn einmal; dieselben
// Schritte wie `n` Einzelstarts. Die Eingaben des naechsten Tokens werden
// geladen, waehrend das laufende rechnet (die Zahlen der Rechnung, nicht
// die Groessen, sind dieselben in jeder Zeile der Folge).
// Der Schluesselkopf aus `faecher` der Zeile (in jeder Zeile der Folge
// derselbe, `Kartenweg`), einmal je Block.
MYL_GERAET ZsEingabe zs_eingabe_zeile(const myl_u64* e, int sd, int wd, int s_kopf) {
    return zs_eingabe((const myl_i16*)e[1], (const myl_i16*)e[2], (const myl_i16*)e[3], (const myl_i64*)e[4],
                      (const myl_i16*)e[5], (myl_u64*)e[6], sd, wd, s_kopf);
}

template <bool VOLL>
MYL_GERAET void zs_folge(myl_i64* st, const myl_u64* tafel, int zeile, int n, int sd, int wd) {
    const int s_kopf = (int)blockIdx.x / (int)tafel[9];
    ZsEingabe jetzt = zs_eingabe_zeile(tafel, sd, wd, s_kopf);
    for (int t = 0; t < n; t++) {
        const myl_u64* e = tafel + (myl_i64)t * zeile;
        const ZsEingabe naechste = t + 1 < n ? zs_eingabe_zeile(e + zeile, sd, wd, s_kopf) : jetzt;
        zs_rechnen<VOLL>(st, jetzt, sd, wd, (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14]);
        jetzt = naechste;
    }
}

// ⚑ Fadengruppe (32, `ZS_FOLGE_WARPS`), also 8 Spalten je Block und viermal
// so viele Bloecke wie der Einzelschritt (`Allgemein::folge_form`); mit
// hoechstens 72 Registern passen sieben Bloecke auf einen SM, und alle laufen
// in einer Welle (vorher: 512 Faeden zu 127 Registern, ein Block je SM, bei
// 84 SMs zwei Wellen zu 84 und 44 Bloecken).
#define ZS_FOLGE_WARPS 4
MYL_KERN void MYL_GRENZEN(32 * ZS_FOLGE_WARPS, 7) myl_zustand_spalten_folge(const myl_u64* tafel, int zeile, int n) {
    myl_i64 st[ZS_JE];
    myl_i64* werte = (myl_i64*)tafel[0];
    const int sd = (int)tafel[7];
    const int wd = (int)tafel[8];
    zs_laden_direkt(werte, st, sd, wd);
    if (sd == 32 * ZS_ZEILEN) {
        zs_folge<true>(st, tafel, zeile, n, sd, wd);
    } else {
        zs_folge<false>(st, tafel, zeile, n, sd, wd);
    }
    zs_speichern_direkt(werte, st, sd, wd);
}

// ⚑ **Ausgang der Zustandsschicht je Kopf** (2026-12-13): aus den rohen
// Summen die Skala wie `ausgabe_skalieren` und die Rundung, dann die getorte
// Norm (`rmsnorm_kern` mit dieser Skala, eps) und das Tor `silu_produkt(z,
// normiert)`, alles in einem Start. Eine Fadengruppe je Kopf, Zweierpotenz
// Faeden, mindestens wd. skalen: z_frac, zwischen_frac, norm_aus_frac.
MYL_GERAET void myl_zustand_aus_rumpf(const myl_u64* akkus, const myl_i16* z, const myl_i8* gamma, const myl_u8* gs,
                              const myl_i16* rsqrt, const myl_i16* silu_lut, const myl_i32* skalen, myl_i16* aus,
                              myl_i32* fracs, int wd, int max_schieb, int rsqrt_laenge, int lut_ein, int lut_aus,
                              int inv_n, int eps, int silu_laenge, int silu_ein, int silu_versatz, int silu_aus,
                              int sigmoid) {
    __shared__ myl_u64 hoch[KW_HOECHSTENS];
    __shared__ myl_u64 tief[KW_HOECHSTENS];
    __shared__ int ablage[KW_HOECHSTENS];
    __shared__ myl_i16 roh[KW_HOECHSTENS];
    __shared__ myl_i16 normiert[KW_HOECHSTENS];
    __shared__ int frac_k;
    __shared__ int schieb_k;
    const int h = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    myl_i128 akku = 0;
    if (f < wd) {
        const myl_u64* a = akkus + ((myl_i64)h * wd + f) * 2;
        akku = (myl_i128)(((myl_u128)a[1] << 64) | (myl_u128)a[0]);
    }
    const myl_u128 betrag = akku < 0 ? (myl_u128)0 - (myl_u128)akku : (myl_u128)akku;
    hoch[f] = (myl_u64)(betrag >> 64);
    tief[f] = (myl_u64)betrag;
    __syncthreads();
    for (int weite = (int)blockDim.x / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            const myl_u128 x = ((myl_u128)hoch[f] << 64) | (myl_u128)tief[f];
            const myl_u128 y = ((myl_u128)hoch[f + weite] << 64) | (myl_u128)tief[f + weite];
            if (y > x) {
                hoch[f] = hoch[f + weite];
                tief[f] = tief[f + weite];
            }
        }
        __syncthreads();
    }
    if (f == 0) {
        const myl_u128 groesst = ((myl_u128)hoch[0] << 64) | (myl_u128)tief[0];
        int bits = 0;
        for (myl_u128 w = groesst; w != 0; w >>= 1) {
            bits++;
        }
        int schieb = bits > 15 ? bits - 15 : 0;
        if (schieb > max_schieb) {
            schieb = max_schieb;
        }
        if (schieb < max_schieb && rr128((myl_i128)groesst, schieb) > (myl_i128)32767) {
            schieb += 1;
        }
        schieb_k = schieb;
        frac_k = max_schieb - schieb;
        fracs[h] = frac_k;
    }
    __syncthreads();
    if (f < wd) {
        myl_i128 y = rr128(akku, schieb_k);
        roh[f] = y < -32768 ? (myl_i16)-32768 : (y > 32767 ? (myl_i16)32767 : (myl_i16)y);
    }
    __syncthreads();
    rmsnorm_zeile(roh, &frac_k, 0, gamma, gs, rsqrt, normiert, wd, rsqrt_laenge, lut_ein, lut_aus, inv_n, eps,
                  skalen[1], hoch, tief, ablage);
    __syncthreads();
    if (f < wd) {
        const myl_i32 dom = rescale32((myl_i32)z[(myl_i64)h * wd + f], skalen[0], silu_ein);
        // Mit `sigmoid` (Bauart mit vier Stroemen) `torfaktor(z) * normiert`:
        // dieselbe Form, die Tafel und ihre Skalen sind die der Sigmoid.
        const myl_i64 akt = sigmoid ? sigmoid_nach(dom, silu_lut, silu_laenge, silu_versatz, silu_aus)
                                    : silu_nach(dom, silu_lut, silu_laenge, silu_versatz, silu_ein, silu_aus);
        aus[(myl_i64)h * wd + f] = klemmen16(rescale64(akt * (myl_i64)normiert[f], silu_aus + skalen[1], skalen[2]));
    }
}

MYL_KERN void myl_zustand_aus(const myl_u64* akkus, const myl_i16* z, const myl_i8* gamma, const myl_u8* gs,
                              const myl_i16* rsqrt, const myl_i16* silu_lut, const myl_i32* skalen, myl_i16* aus,
                              myl_i32* fracs, int wd, int max_schieb, int rsqrt_laenge, int lut_ein, int lut_aus,
                              int inv_n, int eps, int silu_laenge, int silu_ein, int silu_versatz, int silu_aus) {
    myl_zustand_aus_rumpf(akkus, z, gamma, gs, rsqrt, silu_lut, skalen, aus, fracs, wd, max_schieb, rsqrt_laenge,
                          lut_ein, lut_aus, inv_n, eps, silu_laenge, silu_ein, silu_versatz, silu_aus, 0);
}

// Wie `myl_zustand_aus`, das Tor `sigmoid(z) * normiert` statt
// `silu(z) * normiert` (Merkmal `zustandstor_sigmoid`); die Argumente `silu_*`
// tragen dann die Sigmoid-Tafel und ihre Skalen.
MYL_KERN void myl_zustand_aus_sig(const myl_u64* akkus, const myl_i16* z, const myl_i8* gamma, const myl_u8* gs,
                                  const myl_i16* rsqrt, const myl_i16* silu_lut, const myl_i32* skalen, myl_i16* aus,
                                  myl_i32* fracs, int wd, int max_schieb, int rsqrt_laenge, int lut_ein, int lut_aus,
                                  int inv_n, int eps, int silu_laenge, int silu_ein, int silu_versatz, int silu_aus) {
    myl_zustand_aus_rumpf(akkus, z, gamma, gs, rsqrt, silu_lut, skalen, aus, fracs, wd, max_schieb, rsqrt_laenge,
                          lut_ein, lut_aus, inv_n, eps, silu_laenge, silu_ein, silu_versatz, silu_aus, 1);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel` (gebuendelter
// Vorlauf im Stromweg, 2026-12-16).
MYL_KERN void myl_zustand_aus_sig_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_zustand_aus_rumpf((const myl_u64*)e[0], (const myl_i16*)e[1], (const myl_i8*)e[2], (const myl_u8*)e[3], (const myl_i16*)e[4], (const myl_i16*)e[5], (const myl_i32*)e[6], (myl_i16*)e[7], (myl_i32*)e[8], (int)e[9], (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14], (int)e[15], (int)e[16], (int)e[17], (int)e[18], (int)e[19], 1);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_zustand_aus_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_zustand_aus_rumpf((const myl_u64*)e[0], (const myl_i16*)e[1], (const myl_i8*)e[2], (const myl_u8*)e[3],
                          (const myl_i16*)e[4], (const myl_i16*)e[5], (const myl_i32*)e[6], (myl_i16*)e[7],
                          (myl_i32*)e[8], (int)e[9], (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14],
                          (int)e[15], (int)e[16], (int)e[17], (int)e[18], (int)e[19], 0);
}

// ⚑ **Die Vorbereitung der Zustandsschicht in einem Start** (2026-12-13), wie
// nacheinander `myl_faltung`, die Einheitslaenge von q und k (`myl_rmsnorm`
// je Schluesselkopf), `myl_zustand_vor` und `myl_umskalieren` fuer v. Jede
// Fadengruppe (256 Faeden) hat eine Rolle: q-Kopf (Faltung seiner sd Kanaele,
// dann die Norm), k-Kopf ebenso, ein Block zu 256 Wertkanaelen (Faltung, dann
// auf `wert_frac`), oder die Tore aller Wertkoepfe. Jeder Kanal gehoert genau
// einer Gruppe, also schiebt jede nur ihr eigenes Fenster.
// zahlen: kanaele, qkv_frac, sig_laenge, sig_versatz, sig_ein, sig_aus, sk,
// sd, wk, rsqrt_laenge, lut_ein, lut_aus, norm_frac, sp_laenge, sp_ein,
// sp_aus, zf_laenge, zf_raster, zf_aus, wert_frac, b_frac, a_frac.
MYL_GERAET void myl_zustand_vorbereiten_rumpf(const myl_i8* conv_w, const myl_u8* conv_s, const myl_u8* conv_af,
                                      const myl_i16* sig_lut, myl_i16* fenster, const myl_i16* qkv,
                                      const myl_i32* q_xs, const myl_i32* k_xs, const myl_i8* eins,
                                      const myl_u8* null_s, const myl_i16* rsqrt, myl_i16* qn, myl_i16* kn,
                                      const myl_u8* v_fin, myl_i16* vw, const myl_i16* b_roh, const myl_i16* a_roh,
                                      const myl_i32* softplus_rest, const myl_i32* zerfall_exp,
                                      const myl_i16* dt_bias, const myl_u8* dt_s, const myl_i16* exp_a,
                                      const myl_u8* exp_s, myl_i16* beta, myl_i64* g, const myl_i32* z,
                                      const myl_u64* e, int zeile, int t) {
    // `e` (sonst null): die Zeile des Tokens t einer Folge; dann kommt das
    // Fenster aus den Zeilen davor (`faltung_kanal_folge`).
    __shared__ myl_u64 hoch[KW_HOECHSTENS];
    __shared__ myl_u64 tief[KW_HOECHSTENS];
    __shared__ int ablage[KW_HOECHSTENS];
    __shared__ myl_i16 gefaltet[KW_HOECHSTENS];
    const int kanaele = z[0], qkv_frac = z[1], sig_laenge = z[2], sig_versatz = z[3], sig_ein = z[4], sig_aus = z[5];
    const int sk = z[6], sd = z[7], wk = z[8];
    const int rsqrt_laenge = z[9], lut_ein = z[10], lut_aus = z[11], norm_frac = z[12];
    const int kb = sk * sd;
    const int vb = kanaele - 2 * kb;
    const int vbloecke = (vb + (int)blockDim.x - 1) / (int)blockDim.x;
    const int blk = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    if (blk < 2 * sk) {
        // Ein Schluesselkopf von q (blk < sk) oder k: falten, dann normieren.
        const bool ist_q = blk < sk;
        const int kopf = ist_q ? blk : blk - sk;
        const int c0 = (ist_q ? 0 : kb) + kopf * sd;
        if (f < sd) {
            gefaltet[f] = e ? faltung_kanal_folge(c0 + f, conv_w, conv_s, conv_af, sig_lut, fenster, qkv, qkv_frac,
                                                  sig_laenge, sig_versatz, sig_ein, sig_aus, e, zeile, t)
                            : faltung_kanal(c0 + f, conv_w, conv_s, conv_af, sig_lut, fenster, qkv, qkv_frac,
                                            sig_laenge, sig_versatz, sig_ein, sig_aus);
        }
        __syncthreads();
        const myl_i32* xs = (ist_q ? q_xs : k_xs) + (myl_i64)kopf * sd;
        const int inv = ist_q ? (sd << 20) : (1 << 20);
        rmsnorm_zeile(gefaltet, xs, 1, eins, null_s, rsqrt, (ist_q ? qn : kn) + (myl_i64)kopf * sd, sd, rsqrt_laenge,
                      lut_ein, lut_aus, inv, 0, norm_frac, hoch, tief, ablage);
        return;
    }
    if (blk < 2 * sk + vbloecke) {
        // Wertkanaele: falten, dann auf `wert_frac`.
        const int i = (blk - 2 * sk) * (int)blockDim.x + f;
        if (i < vb) {
            const myl_i16 y = e ? faltung_kanal_folge(2 * kb + i, conv_w, conv_s, conv_af, sig_lut, fenster, qkv,
                                                      qkv_frac, sig_laenge, sig_versatz, sig_ein, sig_aus, e, zeile, t)
                                : faltung_kanal(2 * kb + i, conv_w, conv_s, conv_af, sig_lut, fenster, qkv,
                                                qkv_frac, sig_laenge, sig_versatz, sig_ein, sig_aus);
            vw[i] = klemmen16(rescale64((myl_i64)y, (int)v_fin[i], z[19]));
        }
        return;
    }
    // Die Tore aller Wertkoepfe.
    for (int h = f; h < wk; h += (int)blockDim.x) {
        tore_kopf(h, b_roh, a_roh, sig_lut, softplus_rest, zerfall_exp, dt_bias, dt_s, exp_a, exp_s, beta, g,
                  sig_laenge, sig_versatz, sig_ein, sig_aus, z[20], z[21], z[13], z[14], z[15], z[16], z[17], z[18],
                  z[19]);
    }
}

MYL_KERN void myl_zustand_vorbereiten(const myl_i8* conv_w, const myl_u8* conv_s, const myl_u8* conv_af,
                                      const myl_i16* sig_lut, myl_i16* fenster, const myl_i16* qkv,
                                      const myl_i32* q_xs, const myl_i32* k_xs, const myl_i8* eins,
                                      const myl_u8* null_s, const myl_i16* rsqrt, myl_i16* qn, myl_i16* kn,
                                      const myl_u8* v_fin, myl_i16* vw, const myl_i16* b_roh, const myl_i16* a_roh,
                                      const myl_i32* softplus_rest, const myl_i32* zerfall_exp,
                                      const myl_i16* dt_bias, const myl_u8* dt_s, const myl_i16* exp_a,
                                      const myl_u8* exp_s, myl_i16* beta, myl_i64* g, const myl_i32* z) {
    myl_zustand_vorbereiten_rumpf(conv_w, conv_s, conv_af, sig_lut, fenster, qkv, q_xs, k_xs, eins, null_s, rsqrt, qn, kn, v_fin, vw, b_roh, a_roh, softplus_rest, zerfall_exp, dt_bias, dt_s, exp_a, exp_s, beta, g, z, (const myl_u64*)0, 0, 0);
}

// ⚑ **Fuer eine Folge von Token, alle Token zugleich** (2026-12-14): je
// Token eine Zeile in `tafel` mit den Argumenten des Einzelstarts, Token t
// in `blockIdx.y`. Nur die Faltung haengt am Token davor, und nur ueber ihr
// Fenster, also die Eingaben der drei Token davor; die liegen alle schon in
// der Tafel. Das Fenster bleibt dabei unberuehrt, danach zieht
// `myl_fenster_nachziehen` es nach (`Allgemein::folge_starts`). Vorher liefen
// die Token in einer Fadengruppe der Reihe nach (128 k: 19 s).
MYL_KERN void myl_zustand_vorbereiten_folge(const myl_u64* tafel, int zeile, int n) {
    const int t = (int)blockIdx.y;
    if (t >= n) {
        return;
    }
    const myl_u64* e = tafel + (myl_i64)t * zeile;
    myl_zustand_vorbereiten_rumpf((const myl_i8*)e[0], (const myl_u8*)e[1], (const myl_u8*)e[2],
                                  (const myl_i16*)e[3], (myl_i16*)e[4], (const myl_i16*)e[5], (const myl_i32*)e[6],
                                  (const myl_i32*)e[7], (const myl_i8*)e[8], (const myl_u8*)e[9],
                                  (const myl_i16*)e[10], (myl_i16*)e[11], (myl_i16*)e[12], (const myl_u8*)e[13],
                                  (myl_i16*)e[14], (const myl_i16*)e[15], (const myl_i16*)e[16],
                                  (const myl_i32*)e[17], (const myl_i32*)e[18], (const myl_i16*)e[19],
                                  (const myl_u8*)e[20], (const myl_i16*)e[21], (const myl_u8*)e[22],
                                  (myl_i16*)e[23], (myl_i64*)e[24], (const myl_i32*)e[25], e, zeile, t);
}

// Das Fenster der Faltung nach den `n` Token der Folge: je Kanal die
// Eingaben der letzten drei Token (bei weniger als drei vorn die alten
// Werte), wie nach `n` Schritten mit Schieben. Ein Faden je Kanal.
MYL_KERN void myl_fenster_nachziehen(const myl_u64* tafel, int zeile, int n) {
    const int kanaele = ((const myl_i32*)tafel[25])[0];
    const int c = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (c >= kanaele || n <= 0) {
        return;
    }
    myl_i16* f = (myl_i16*)tafel[4] + (myl_i64)c * 3;
    myl_i16 neu[3];
    for (int j = 0; j < 3; j++) {
        const int s = n - 3 + j;
        neu[j] = s >= 0 ? ((const myl_i16*)tafel[(myl_i64)s * zeile + 5])[c] : f[n + j];
    }
    f[0] = neu[0];
    f[1] = neu[1];
    f[2] = neu[2];
}

// ⚑ **Die Vorbereitung der Aufmerksamkeit in einem Start** (2026-12-13), wie
// nacheinander die q/k-Norm (`qk_norm_heads`), RoPE (`rotate_half_split_i16`)
// fuer q und k, und das Ablegen von k und v im Speicher und im
// Ausgabebereich. Fadengruppe h < koepfe: Abfragekopf h (aus `qr` mit
// Zeilenabstand q_zeile), Ergebnis nach qn; danach je KV-Kopf eine Gruppe:
// k normieren und drehen, dann k und v an Position `pos` von `kc`/`vc`
// (Zeilenabstand kap * d) und nach `ablage` (k-Koepfe, dann v-Koepfe).
// zahlen: koepfe, kv, d, q_zeile, q_frac, k_frac, q_out, k_out, halb, pos,
// rope_frac, kap, rsqrt_laenge, lut_ein, lut_aus, inv_n.
MYL_GERAET void myl_achtung_vorbereiten_rumpf(const myl_i16* qr, const myl_i16* kr, const myl_i16* vr, const myl_i8* qg,
                                      const myl_u8* qgs, const myl_i8* kg, const myl_u8* kgs, const myl_i16* rsqrt,
                                      const myl_i16* cos_lut, const myl_i16* sin_lut, myl_i16* qn, myl_i16* kc,
                                      myl_i16* vc, myl_i16* ablage, int koepfe, int kv, int d, int q_zeile,
                                      int q_frac, int k_frac, int q_out, int k_out, int halb, int pos, int rope_frac,
                                      int kap, int rsqrt_laenge, int lut_ein, int lut_aus, int inv_n) {
    __shared__ myl_u64 hoch[KW_HOECHSTENS];
    __shared__ myl_u64 tief[KW_HOECHSTENS];
    __shared__ int ablage_r[KW_HOECHSTENS];
    __shared__ myl_i16 kopf[KW_HOECHSTENS];
    __shared__ int skala;
    const int blk = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    const bool ist_q = blk < koepfe;
    const int h = ist_q ? blk : blk - koepfe;
    if (f == 0) {
        skala = ist_q ? q_frac : k_frac;
    }
    __syncthreads();
    const myl_i16* x = ist_q ? qr + (myl_i64)h * q_zeile : kr + (myl_i64)h * d;
    rmsnorm_zeile(x, &skala, 0, ist_q ? qg : kg, ist_q ? qgs : kgs, rsqrt, kopf, d, rsqrt_laenge, lut_ein, lut_aus,
                  inv_n, 0, ist_q ? q_out : k_out, hoch, tief, ablage_r);
    __syncthreads();
    // RoPE auf die ersten 2 * halb Werte; die uebrigen bleiben.
    myl_i16 neu = 0;
    if (f < d) {
        neu = kopf[f];
        if (f < 2 * halb) {
            const int j = f < halb ? f : f - halb;
            const myl_i32 c = (myl_i32)cos_lut[(myl_i64)pos * halb + j];
            const myl_i32 s = (myl_i32)sin_lut[(myl_i64)pos * halb + j];
            const myl_i32 x0 = (myl_i32)kopf[j];
            const myl_i32 x1 = (myl_i32)kopf[j + halb];
            const myl_i32 r = f < halb ? minus32(mal32(x0, c), mal32(x1, s)) : plus32(mal32(x1, c), mal32(x0, s));
            neu = klemmen16((myl_i64)(myl_i32)rr64((myl_i64)r, rope_frac));
        }
    }
    if (f < d) {
        if (ist_q) {
            qn[(myl_i64)h * d + f] = neu;
        } else {
            const myl_i64 stelle = (myl_i64)h * kap * d + (myl_i64)pos * d + f;
            kc[stelle] = neu;
            vc[stelle] = vr[(myl_i64)h * d + f];
            ablage[(myl_i64)h * d + f] = neu;
            ablage[(myl_i64)(kv + h) * d + f] = vr[(myl_i64)h * d + f];
        }
    }
}

MYL_KERN void myl_achtung_vorbereiten(const myl_i16* qr, const myl_i16* kr, const myl_i16* vr, const myl_i8* qg,
                                      const myl_u8* qgs, const myl_i8* kg, const myl_u8* kgs, const myl_i16* rsqrt,
                                      const myl_i16* cos_lut, const myl_i16* sin_lut, myl_i16* qn, myl_i16* kc,
                                      myl_i16* vc, myl_i16* ablage, int koepfe, int kv, int d, int q_zeile,
                                      int q_frac, int k_frac, int q_out, int k_out, int halb, int pos, int rope_frac,
                                      int kap, int rsqrt_laenge, int lut_ein, int lut_aus, int inv_n) {
    myl_achtung_vorbereiten_rumpf(qr, kr, vr, qg, qgs, kg, kgs, rsqrt, cos_lut, sin_lut, qn, kc, vc, ablage, koepfe,
                                  kv, d, q_zeile, q_frac, k_frac, q_out, k_out, halb, pos, rope_frac, kap,
                                  rsqrt_laenge, lut_ein, lut_aus, inv_n);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_achtung_vorbereiten_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_achtung_vorbereiten_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i16*)e[2],
                                  (const myl_i8*)e[3], (const myl_u8*)e[4], (const myl_i8*)e[5],
                                  (const myl_u8*)e[6], (const myl_i16*)e[7], (const myl_i16*)e[8],
                                  (const myl_i16*)e[9], (myl_i16*)e[10], (myl_i16*)e[11], (myl_i16*)e[12],
                                  (myl_i16*)e[13], (int)e[14], (int)e[15], (int)e[16], (int)e[17], (int)e[18],
                                  (int)e[19], (int)e[20], (int)e[21], (int)e[22], (int)e[23], (int)e[24],
                                  (int)e[25], (int)e[26], (int)e[27], (int)e[28], (int)e[29]);
}

// ============================================================================
// Die Blockauswahl auf der Karte (Bauart mit vier Stroemen, 2026-12-15)
// ============================================================================
//
// ⚑ **Die Position steht im Speicher der Karte** (`posp[0]`), nicht in den
// Zahlen des Starts: So bleiben diese Kerne in einem aufgenommenen Ablauf und
// gelten fuer jede Position. Was erst ab der Grenze der Auswahl zu tun ist,
// pruefen sie selbst und kehren sonst sofort zurueck (fuer alle Faeden
// gleich).
//
// Vorbild auf der CPU: `blockauswahl_rechnen` und `blockindex_fortschreiben`
// (Laufzeit), `blockmittel`, `blockwertung`, `blockauswahl` (`vierstrom.rs`).

// ⚑ **Die Abfrage des Index und der Blockschluessel in einem Start.**
// Fadengruppe h < koepfe: Abfragekopf h aus `iq` normieren (q_norm mit eps)
// und an `pos` drehen, nach `iqn`. Die letzte Gruppe legt den rohen Schluessel
// dieser Position in den Ring (`r` Plaetze, Platz pos % r) und, wenn damit ein
// Block voll ist, bildet sie dessen Schluessel: Mittel der `r` rohen
// Schluessel (Rundung zur naechsten, bei Gleichstand zur geraden Zahl), Norm
// (k_norm mit eps), Drehung am Anfang des Blocks, nach `bloecke`.
// zahlen: koepfe, kd, r, q_frac, k_frac, q_out, k_out, halb, rope_frac,
// rsqrt_laenge, lut_ein, lut_aus, inv_n, eps.
// ⚑ **Im Stueck** (`stueck` nicht null, 2026-12-17, gebuendelter Vorlauf):
// Die Zeilen t = 0, 1, ... der Tafel sind aufeinanderfolgende Positionen.
// Die Gruppe des Schluessels schreibt dann nicht in den Ring (das tut
// `myl_index_ring_stueck` nach dem Start), sondern liest die rohen Schluessel
// des Blocks aus den Zeilen t - (pos - p) (Spalte 1), die vor dem Stueck aus
// dem Ring; dieselben Werte wie Token fuer Token.
MYL_GERAET void index_vorbereiten_rumpf(const myl_i16* iq, const myl_i16* kroh, const myl_i8* qg, const myl_u8* qgs,
                                    const myl_i8* kg, const myl_u8* kgs, const myl_i16* rsqrt, const myl_i16* cos_lut,
                                    const myl_i16* sin_lut, myl_i16* iqn, myl_i16* ring, myl_i16* bloecke,
                                    const myl_i32* posp, int koepfe, int kd, int r, int q_frac, int k_frac, int q_out,
                                    int k_out, int halb, int rope_frac, int rsqrt_laenge, int lut_ein, int lut_aus,
                                    int inv_n, int eps, const myl_u64* stueck, int t, int zeile) {
    __shared__ myl_u64 hoch[KW_HOECHSTENS];
    __shared__ myl_u64 tief[KW_HOECHSTENS];
    __shared__ int ablage_r[KW_HOECHSTENS];
    __shared__ myl_i16 kopf[KW_HOECHSTENS];
    __shared__ myl_i16 mittel[KW_HOECHSTENS];
    __shared__ int skala;
    const int blk = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    const int pos = posp[0];
    const bool ist_q = blk < koepfe;
    const myl_i16* x = iq + (myl_i64)blk * kd;
    int dreh_pos = pos;
    if (!ist_q) {
        if (stueck == nullptr) {
            if (f < kd) {
                ring[(myl_i64)(pos % r) * kd + f] = kroh[f];
            }
            __syncthreads();
        }
        if ((pos + 1) % r != 0) {
            return;
        }
        const int b = (pos + 1) / r - 1;
        dreh_pos = b * r;
        if (f < kd) {
            myl_i64 summe = 0;
            for (int j = 0; j < r; j++) {
                const int u = t - (pos - (b * r + j));
                const myl_i16* quelle = stueck == nullptr || u < 0
                                            ? ring + (myl_i64)j * kd
                                            : (const myl_i16*)stueck[(myl_i64)u * zeile + 1];
                summe += (myl_i64)quelle[f];
            }
            // Abrunden, dann wie `blockmittel`: zur naechsten, bei
            // Gleichstand zur geraden Zahl.
            myl_i64 qt = summe / r;
            if (qt * r > summe) {
                qt -= 1;
            }
            const myl_i64 rest2 = (summe - qt * r) * 2;
            if (rest2 > r || (rest2 == r && (qt & 1) != 0)) {
                qt += 1;
            }
            mittel[f] = klemmen16(qt);
        }
        x = mittel;
    }
    if (f == 0) {
        skala = ist_q ? q_frac : k_frac;
    }
    __syncthreads();
    rmsnorm_zeile(x, &skala, 0, ist_q ? qg : kg, ist_q ? qgs : kgs, rsqrt, kopf, kd, rsqrt_laenge, lut_ein, lut_aus,
                  inv_n, eps, ist_q ? q_out : k_out, hoch, tief, ablage_r);
    __syncthreads();
    myl_i16 neu = 0;
    if (f < kd) {
        neu = kopf[f];
        if (f < 2 * halb) {
            const int j = f < halb ? f : f - halb;
            const myl_i32 c = (myl_i32)cos_lut[(myl_i64)dreh_pos * halb + j];
            const myl_i32 s = (myl_i32)sin_lut[(myl_i64)dreh_pos * halb + j];
            const myl_i32 x0 = (myl_i32)kopf[j];
            const myl_i32 x1 = (myl_i32)kopf[j + halb];
            const myl_i32 v = f < halb ? minus32(mal32(x0, c), mal32(x1, s)) : plus32(mal32(x1, c), mal32(x0, s));
            neu = klemmen16((myl_i64)(myl_i32)rr64((myl_i64)v, rope_frac));
        }
        if (ist_q) {
            iqn[(myl_i64)blk * kd + f] = neu;
        } else {
            bloecke[(myl_i64)((pos + 1) / r - 1) * kd + f] = neu;
        }
    }
}

MYL_KERN void myl_index_vorbereiten(const myl_i16* iq, const myl_i16* kroh, const myl_i8* qg, const myl_u8* qgs,
                                    const myl_i8* kg, const myl_u8* kgs, const myl_i16* rsqrt, const myl_i16* cos_lut,
                                    const myl_i16* sin_lut, myl_i16* iqn, myl_i16* ring, myl_i16* bloecke,
                                    const myl_i32* posp, int koepfe, int kd, int r, int q_frac, int k_frac, int q_out,
                                    int k_out, int halb, int rope_frac, int rsqrt_laenge, int lut_ein, int lut_aus,
                                    int inv_n, int eps) {
    index_vorbereiten_rumpf(iq, kroh, qg, qgs, kg, kgs, rsqrt, cos_lut, sin_lut, iqn, ring, bloecke, posp, koepfe, kd, r,
                            q_frac, k_frac, q_out, k_out, halb, rope_frac, rsqrt_laenge, lut_ein, lut_aus, inv_n, eps,
                            nullptr, 0, 0);
}

// Je Token (`blockIdx.z`) eine Zeile mit den Argumenten des Einzelstarts; die
// Zeilen sind aufeinanderfolgende Positionen (siehe oben).
MYL_KERN void myl_index_vorbereiten_stueck(const myl_u64* tafel, int zeile) {
    const int t = (int)blockIdx.z;
    const myl_u64* e = tafel + (myl_i64)t * zeile;
    index_vorbereiten_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i8*)e[2], (const myl_u8*)e[3],
                            (const myl_i8*)e[4], (const myl_u8*)e[5], (const myl_i16*)e[6], (const myl_i16*)e[7],
                            (const myl_i16*)e[8], (myl_i16*)e[9], (myl_i16*)e[10], (myl_i16*)e[11],
                            (const myl_i32*)e[12], (int)e[13], (int)e[14], (int)e[15], (int)e[16], (int)e[17],
                            (int)e[18], (int)e[19], (int)e[20], (int)e[21], (int)e[22], (int)e[23], (int)e[24],
                            (int)e[25], (int)e[26], tafel, t, zeile);
}

// Nach `myl_index_vorbereiten_stueck`: die rohen Schluessel der letzten
// Positionen des Stuecks in den Ring (je Zeile eine Fadengruppe; der Aufrufer
// gibt nur die letzten hoechstens r Zeilen). Zeile wie beim Vorbereiten.
MYL_KERN void myl_index_ring_stueck(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    const myl_i16* kroh = (const myl_i16*)e[1];
    myl_i16* ring = (myl_i16*)e[10];
    const int pos = ((const myl_i32*)e[12])[0];
    const int kd = (int)e[14];
    const int r = (int)e[15];
    for (int f = (int)threadIdx.x; f < kd; f += (int)blockDim.x) {
        ring[(myl_i64)(pos % r) * kd + f] = kroh[f];
    }
}

// ⚑ **Die Wertung der vollen Bloecke**: je Block `b` die Summe ueber die Koepfe
// von relu(q_h . k_b), exakt in int64. Ein Warp je Block, acht je
// Fadengruppe (256 Faeden); jede Bahn nimmt jede 32. Stelle. Erst ab der
// Grenze (mehr volle Bloecke als `k`).
// zahlen: koepfe, kd, r, k.
MYL_GERAET void index_wertung_rumpf(const myl_i16* iqn, const myl_i16* bloecke, myl_i64* wertung, const myl_i32* posp,
                                int koepfe, int kd, int r, int k) {
    const int f = (int)threadIdx.x;
    const int pos = posp[0];
    const int voll = (pos + 1) / r;
    if (voll <= k) {
        return;
    }
    const int b = (int)blockIdx.x * ((int)blockDim.x / 32) + f / 32;
    const int bahn = f % 32;
    const bool da = b < voll;
    myl_i64 gesamt = 0;
    for (int h = 0; h < koepfe; h++) {
        myl_i64 s = 0;
        if (da) {
            for (int j = bahn; j < kd; j += 32) {
                s += (myl_i64)((myl_i32)iqn[(myl_i64)h * kd + j] * (myl_i32)bloecke[(myl_i64)b * kd + j]);
            }
        }
        for (int weite = 16; weite > 0; weite /= 2) {
            s += myl_tausch(s, weite);
        }
        gesamt += s > 0 ? s : 0;
    }
    if (da && bahn == 0) {
        wertung[b] = gesamt;
    }
}

MYL_KERN void myl_index_wertung(const myl_i16* iqn, const myl_i16* bloecke, myl_i64* wertung, const myl_i32* posp,
                                int koepfe, int kd, int r, int k) {
    index_wertung_rumpf(iqn, bloecke, wertung, posp, koepfe, kd, r, k);
}

// Je Token (`blockIdx.z`) eine Zeile mit den Argumenten des Einzelstarts.
MYL_KERN void myl_index_wertung_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    index_wertung_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (myl_i64*)e[2], (const myl_i32*)e[3], (int)e[4],
                        (int)e[5], (int)e[6], (int)e[7]);
}

// ⚑ **Die Wertung fuer ein Stueck Token auf den Tensor Cores** (2026-12-17,
// gebuendelter Vorlauf): Zeilen der Tafel wie bei `myl_index_wertung_z`,
// blockIdx.z ein Paar Token, blockIdx.x 64 Bloecke (vier Warps zu 16). Je
// Warp `mma m16n8k32` mit A = 16 Blockschluessel mal 32 Werte und B = 32 Werte
// mal 8 Spalten (die vier Abfragekoepfe beider Token), beide in Bytes zerlegt
// (x = 256 hoch + tief + 128): q . k = 65536 HH + 256 (HL + LH) + LL + das
// feste Glied der Spalte (32768 sum q-hoch + 128 sum q-tief + 16384 kd) + das
// der Zeile (32768 sum k-hoch + 128 sum k-tief), wie in
// `myl_achtung_punkte_rumpf`; jede Teilsumme in int32 unter 2^24 (kd <= 256).
// Danach je Token und Block die Summe ueber die Koepfe von relu(q . k), dieselbe
// ganze Zahl wie `myl_index_wertung`. `myl_mma_s8` laeuft ohne sm_80 ueber
// `dp4a`. Grenzen (prueft der Aufrufer): vier Koepfe, kd durch 32 teilbar und
// hoechstens 256. Geschrieben wird je Token nur ueber der Grenze und vor
// seinen vollen Bloecken.
MYL_KERN void myl_index_wertung_tc(const myl_u64* tafel, int zeile, int token) {
    __shared__ myl_i64 qk_s[4][8];
    const int f = (int)threadIdx.x;
    const int warp = f / 32;
    const int l = f % 32;
    const int g = l / 4;
    const int tz = l % 4;
    const int ta = 2 * (int)blockIdx.z;
    const int tb = ta + 1;
    const myl_u64* ea = tafel + (myl_i64)ta * zeile;
    const myl_i16* bloecke = (const myl_i16*)ea[1];
    const int kd = (int)ea[5];
    const int r = (int)ea[6];
    const int k = (int)ea[7];
    const int voll_a = (((const myl_i32*)ea[3])[0] + 1) / r;
    const int voll_b = tb < token ? (((const myl_i32*)tafel[(myl_i64)tb * zeile + 3])[0] + 1) / r : 0;
    const int vmax = voll_a > voll_b ? voll_a : voll_b;
    if ((int)blockIdx.x * 64 >= vmax || vmax <= k) {
        return;
    }
    const int base = ((int)blockIdx.x * 4 + warp) * 16;
    // Die Spalte g dieser Bahn: Token g / 4, Kopf g % 4 (ein fehlendes zweites
    // Token rechnet mit den Abfragen des ersten, geschrieben wird nichts).
    const int tok = g < 4 ? ta : (tb < token ? tb : ta);
    const myl_i16* q = (const myl_i16*)tafel[(myl_i64)tok * zeile] + (myl_i64)(g % 4) * kd;
    const int za = base + g < vmax ? base + g : vmax - 1;
    const int zb = base + g + 8 < vmax ? base + g + 8 : vmax - 1;
    const myl_i16* ka = bloecke + (myl_i64)za * kd;
    const myl_i16* kb = bloecke + (myl_i64)zb * kd;
    const unsigned int eins = 0x01010101u;
    myl_i32 hh[4] = {0, 0, 0, 0};
    myl_i32 mi[4] = {0, 0, 0, 0};
    myl_i32 ll[4] = {0, 0, 0, 0};
    myl_i32 skh_a = 0;
    myl_i32 skl_a = 0;
    myl_i32 skh_b = 0;
    myl_i32 skl_b = 0;
    myl_i32 qsh = 0;
    myl_i32 qsl = 0;
    for (int k0 = 0; k0 < kd; k0 += 32) {
        unsigned int ah[4];
        unsigned int al[4];
        unsigned int bh[2];
        unsigned int bl[2];
        myl_i32 x[4];
        mv_x4(ka, k0 + 4 * tz, x);
        zerlegen4(x, &ah[0], &al[0]);
        mv_x4(kb, k0 + 4 * tz, x);
        zerlegen4(x, &ah[1], &al[1]);
        mv_x4(ka, k0 + 16 + 4 * tz, x);
        zerlegen4(x, &ah[2], &al[2]);
        mv_x4(kb, k0 + 16 + 4 * tz, x);
        zerlegen4(x, &ah[3], &al[3]);
        mv_x4(q, k0 + 4 * tz, x);
        zerlegen4(x, &bh[0], &bl[0]);
        mv_x4(q, k0 + 16 + 4 * tz, x);
        zerlegen4(x, &bh[1], &bl[1]);
        skh_a = myl_dp4a(ah[2], eins, myl_dp4a(ah[0], eins, skh_a));
        skl_a = myl_dp4a(al[2], eins, myl_dp4a(al[0], eins, skl_a));
        skh_b = myl_dp4a(ah[3], eins, myl_dp4a(ah[1], eins, skh_b));
        skl_b = myl_dp4a(al[3], eins, myl_dp4a(al[1], eins, skl_b));
        qsh = myl_dp4a(bh[1], eins, myl_dp4a(bh[0], eins, qsh));
        qsl = myl_dp4a(bl[1], eins, myl_dp4a(bl[0], eins, qsl));
        myl_mma_s8(hh, ah, bh);
        myl_mma_s8(mi, ah, bl);
        myl_mma_s8(mi, al, bh);
        myl_mma_s8(ll, al, bl);
    }
    // Die festen Glieder: je Zeile und je Spalte ueber die vier Bahnen
    // derselben Gruppe (Bahnen 4 g bis 4 g + 3).
    myl_i64 sk_a = 32768 * (myl_i64)skh_a + 128 * (myl_i64)skl_a;
    myl_i64 sk_b = 32768 * (myl_i64)skh_b + 128 * (myl_i64)skl_b;
    myl_i64 sq = 32768 * (myl_i64)qsh + 128 * (myl_i64)qsl;
    for (int weite = 1; weite < 4; weite *= 2) {
        sk_a += myl_tausch(sk_a, weite);
        sk_b += myl_tausch(sk_b, weite);
        sq += myl_tausch(sq, weite);
    }
    if (tz == 0) {
        qk_s[warp][g] = sq + 16384 * (myl_i64)kd;
    }
    __syncthreads();
    // c[0], c[1]: Zeile g, Spalten 2 tz und 2 tz + 1; c[2], c[3]: Zeile g + 8.
    // Die Spalten einer Bahn gehoeren zu einem Token (tz < 2: das erste).
    myl_i64 summe_g = 0;
    myl_i64 summe_g8 = 0;
    MYL_ABROLLEN
    for (int rr = 0; rr < 4; rr++) {
        const int spalte = 2 * tz + (rr & 1);
        const myl_i64 v = 65536 * (myl_i64)hh[rr] + 256 * (myl_i64)mi[rr] + (myl_i64)ll[rr] + qk_s[warp][spalte] +
                          (rr >= 2 ? sk_b : sk_a);
        const myl_i64 relu = v > 0 ? v : 0;
        if (rr < 2) {
            summe_g += relu;
        } else {
            summe_g8 += relu;
        }
    }
    // Je Bahn die Zeilen g und g + 8 ihres Tokens; die beiden Bahnen eines
    // Tokens (tz und tz ^ 1) zusammen.
    summe_g += myl_tausch(summe_g, 1);
    summe_g8 += myl_tausch(summe_g8, 1);
    if (tz == 0 || tz == 2) {
        const int t = tz == 0 ? ta : tb;
        const int voll = tz == 0 ? voll_a : voll_b;
        if (t < token && voll > k) {
            myl_i64* wertung = (myl_i64*)tafel[(myl_i64)t * zeile + 2];
            if (base + g < voll) {
                wertung[base + g] = summe_g;
            }
            if (base + g + 8 < voll) {
                wertung[base + g + 8] = summe_g8;
            }
        }
    }
}

// ⚑ **Die Wahl der `k` besten Bloecke**, wie `blockauswahl`: hoehere Wertung
// zuerst, bei Gleichstand der fruehere Block, aufsteigend zurueck. Eine
// Fadengruppe zu `WAHL_FAEDEN`.
//
// ⚑ **Die Schwelle nach Ziffern** (2026-12-16, fuer langen Kontext): Die
// Wertungen sind nie negativ. Erst die groesste (gebuendelt gelesen), dann je
// acht Bit von oben ein Histogramm ueber die Bloecke, deren hoehere Ziffern
// schon feststehen; das Fach, in dem die k-te Wertung liegt, legt die naechste
// Ziffer fest. Am Ende ist T die k-hoechste Wertung, `ueber` zaehlt die
// Wertungen ueber T und `noch` die Gleichstaende an T, die noch genommen
// werden (die vordersten). 📌 Vorher wurde T durch Halbieren gesucht, rund
// 40 Durchgaenge, und jeder Faden las einen zusammenhaengenden Abschnitt:
// verstreute Zugriffe, bei 65 536 Bloecken Millisekunden je Ebene.
//
// Danach die Ausgabe: Jeder Faden hat einen zusammenhaengenden Abschnitt, die
// Zaehler davor kommen aus einem Praefix ueber die Faeden, also liegen die
// Bloecke in der Reihenfolge der Faeden. Nach `wahl` kommen die Positionen
// der gewaehlten Bloecke, dahinter die des angebrochenen.
// zahlen: r, k.
#define WAHL_FAEDEN 1024
MYL_GERAET void index_waehlen_rumpf(const myl_i64* wertung, myl_i32* wahl, const myl_i32* posp, int r, int k) {
    __shared__ myl_i64 red[WAHL_FAEDEN];
    __shared__ unsigned int fach[256];
    __shared__ int ueber[WAHL_FAEDEN];
    __shared__ int gleich[WAHL_FAEDEN];
    __shared__ myl_i64 schwelle;
    __shared__ int noch;
    const int f = (int)threadIdx.x;
    const int n = posp[0] + 1;
    const int voll = n / r;
    if (voll <= k) {
        return;
    }
    // Die groesste Wertung, gebuendelt gelesen.
    myl_i64 m = 0;
    for (int b = f; b < voll; b += WAHL_FAEDEN) {
        m = wertung[b] > m ? wertung[b] : m;
    }
    red[f] = m;
    __syncthreads();
    for (int s = WAHL_FAEDEN / 2; s > 0; s /= 2) {
        if (f < s && red[f + s] > red[f]) {
            red[f] = red[f + s];
        }
        __syncthreads();
    }
    int bits = 0;
    while (bits < 63 && (red[0] >> bits) != 0) {
        bits++;
    }
    if (f == 0) {
        schwelle = 0;
        noch = k;
    }
    __syncthreads();
    // Je acht Bit von oben.
    myl_i64 maske = 0;
    for (int verschiebung = ((bits + 7) / 8) * 8 - 8; verschiebung >= 0; verschiebung -= 8) {
        for (int i = f; i < 256; i += WAHL_FAEDEN) {
            fach[i] = 0;
        }
        __syncthreads();
        const myl_i64 praefix = schwelle;
        for (int b = f; b < voll; b += WAHL_FAEDEN) {
            const myl_i64 w = wertung[b];
            if ((w & maske) == praefix) {
                myl_atomar_plus(&fach[(int)((w >> verschiebung) & 255)], 1u);
            }
        }
        __syncthreads();
        // ⚑ Das Fach der k-ten Wertung ueber eine Suffixsumme (2026-12-18):
        // U(z) = Summe der Faecher ab z; gewaehlt wird das groesste z mit
        // U(z) >= noch (U(0) >= noch gilt immer), der Rest ist noch - U(z + 1).
        // Dasselbe wie die Schleife von oben, die bei U(z) >= noch oder bei
        // z = 0 haelt; vorher ging Faden 0 die 256 Faecher allein durch (bei
        // 25 000 Positionen 28 µs je Wahl, fuenf Runden).
        for (int weite = 1; weite < 256; weite *= 2) {
            const unsigned int dazu = (f < 256 && f + weite < 256) ? fach[f + weite] : 0u;
            __syncthreads();
            if (f < 256) {
                fach[f] += dazu;
            }
            __syncthreads();
        }
        const int vorher_noch = noch;
        // Erst lesen alle `noch`, dann schreibt einer.
        __syncthreads();
        if (f < 256 && (int)fach[f] >= vorher_noch && (f == 255 || (int)fach[f + 1] < vorher_noch)) {
            noch = vorher_noch - (f == 255 ? 0 : (int)fach[f + 1]);
            schwelle = praefix | ((myl_i64)f << verschiebung);
        }
        maske |= (myl_i64)255 << verschiebung;
        __syncthreads();
    }
    const myl_i64 t = schwelle;
    const int nehmen = noch;
    // Die Ausgabe in der Reihenfolge der Bloecke.
    const int je = (voll + WAHL_FAEDEN - 1) / WAHL_FAEDEN;
    const int von = f * je < voll ? f * je : voll;
    const int bis = von + je < voll ? von + je : voll;
    int u = 0;
    int g = 0;
    for (int b = von; b < bis; b++) {
        u += wertung[b] > t ? 1 : 0;
        g += wertung[b] == t ? 1 : 0;
    }
    ueber[f] = u;
    gleich[f] = g;
    __syncthreads();
    // Praefix ueber die Faeden (Hillis-Steele), dann ausschliessend.
    for (int s = 1; s < WAHL_FAEDEN; s *= 2) {
        const int au = f >= s ? ueber[f - s] : 0;
        const int ag = f >= s ? gleich[f - s] : 0;
        __syncthreads();
        ueber[f] += au;
        gleich[f] += ag;
        __syncthreads();
    }
    int gesehen = gleich[f] - g;
    int stelle = (ueber[f] - u) + (gesehen < nehmen ? gesehen : nehmen);
    for (int b = von; b < bis; b++) {
        const myl_i64 w = wertung[b];
        bool nimm = w > t;
        if (w == t) {
            nimm = gesehen < nehmen;
            gesehen++;
        }
        if (nimm) {
            for (int j = 0; j < r; j++) {
                wahl[(myl_i64)stelle * r + j] = b * r + j;
            }
            stelle++;
        }
    }
    if (f == 0) {
        for (int p = voll * r; p < n; p++) {
            wahl[(myl_i64)k * r + (p - voll * r)] = p;
        }
    }
}

MYL_KERN void myl_index_waehlen(const myl_i64* wertung, myl_i32* wahl, const myl_i32* posp, int r, int k) {
    index_waehlen_rumpf(wertung, wahl, posp, r, k);
}

MYL_KERN void myl_index_waehlen_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    index_waehlen_rumpf((const myl_i64*)e[0], (myl_i32*)e[1], (const myl_i32*)e[2], (int)e[3], (int)e[4]);
}

// ⚑ **Die gewaehlten Positionen zusammenlegen**, wie die CPU vor der
// Aufmerksamkeit: je Platz i der Wahl k und v aller KV-Koepfe von Position
// wahl[i] (Spiegel, Zeilenabstand kap * d) nach Platz i (Zeilenabstand
// kap2 * d). Eine Fadengruppe je Platz.
// zahlen: kvn, d, kap, kap2, r, k.
MYL_KERN void myl_index_sammeln(const myl_i32* wahl, const myl_i16* kp, const myl_i16* vp, myl_i16* kc, myl_i16* vc,
                                const myl_i32* posp, int kvn, int d, int kap, int kap2, int r, int k) {
    const int n = posp[0] + 1;
    const int voll = n / r;
    if (voll <= k) {
        return;
    }
    const int i = (int)blockIdx.x;
    if (i >= k * r + (n - voll * r)) {
        return;
    }
    const myl_i64 p = (myl_i64)wahl[i];
    for (int e = (int)threadIdx.x; e < kvn * d; e += (int)blockDim.x) {
        const int h = e / d;
        const int j = e % d;
        kc[((myl_i64)h * kap2 + i) * d + j] = kp[((myl_i64)h * kap + p) * d + j];
        vc[((myl_i64)h * kap2 + i) * d + j] = vp[((myl_i64)h * kap + p) * d + j];
    }
}

// ⚑ **Die Aufmerksamkeit mit Auswahl**: bis zur Grenze ueber alle n = pos + 1
// Positionen des Spiegels, danach ueber die zusammengelegten (`kc`, `vc`,
// Zeilenabstand kap2). Derselbe Rumpf; die Ablage hat Platz fuer kap >= kap2.
// zahlen: q_zeile, gruppe, d, kap, kap2, mult, punkt_schieb, laenge,
// lut_schieb, frac, r, k.
MYL_KERN void myl_aufmerksamkeit_wahl(const myl_i16* q, const myl_i16* kp, const myl_i16* vp, const myl_i16* kc,
                                      const myl_i16* vc, const myl_i16* lut, myl_i32* ablage, myl_i16* aus,
                                      const myl_i32* posp, int q_zeile, int gruppe, int d, int kap, int kap2, int mult,
                                      int punkt_schieb, int laenge, int lut_schieb, int frac, int r, int k) {
    const int n = posp[0] + 1;
    const int voll = n / r;
    if (voll > k) {
        myl_aufmerksamkeit_rumpf(q, kc, vc, lut, ablage, aus, q_zeile, gruppe, d, k * r + (n - voll * r), kap2, mult,
                                 punkt_schieb, laenge, lut_schieb, frac);
    } else {
        myl_aufmerksamkeit_rumpf(q, kp, vp, lut, ablage, aus, q_zeile, gruppe, d, n, kap, mult, punkt_schieb, laenge,
                                 lut_schieb, frac);
    }
}

// ⚑ **Die Aufmerksamkeit mit Auswahl, ueber die Positionen geteilt**
// (2026-12-17, Stromweg): dieselben vier Starts wie `myl_achtung_*`, aber n
// und die Quelle liest jeder Start aus `posp` auf der Karte (ueber der Grenze
// Platz i aus der Zeile wahl[i] des Spiegels, ohne die Positionen vorher
// zusammenzulegen; darunter die Positionen 0 bis n - 1), wie `myl_aufmerksamkeit_wahl`; so bleiben sie im aufgenommenen
// Ablauf. Das Gitter ist fest fuer kap2 = (k + 1) r Positionen (mehr sieht
// eine Abfrage nie: ueber der Grenze k r + n mod r, darunter n < (k + 1) r);
// Abschnitte hinter n kehren sofort zurueck. Alle vier rechnen dieselbe Zahl
// der Abschnitte, also passt die Lage in `teile`. Dieselben Zahlen wie
// `myl_aufmerksamkeit_wahl` (Groesstes, Summe mit Umlauf und die exakten
// int64-Summen haengen nicht an der Reihenfolge).
MYL_GERAET int myl_wahl_n(const myl_i32* posp, int r, int k, bool* zusammen) {
    const int n = posp[0] + 1;
    const int voll = n / r;
    *zusammen = voll > k;
    return voll > k ? k * r + (n - voll * r) : n;
}

// ⚑ Die Ablage hat hier immer den Zeilenabstand kap2 (n bleibt darunter, in
//   beiden Faellen); so passt sie auch je Token in die Puffer des
//   gebuendelten Vorlaufs (die Huellen `_z`, 2026-12-17).
MYL_GERAET void achtung_punkte_w_rumpf(const myl_i16* q, const myl_i16* kp, const myl_i32* wahl, myl_i32* ablage,
                                       myl_i32* teile, const myl_i32* posp, int q_zeile, int gruppe, int d, int kap,
                                       int kap2, int mult, int punkt_schieb, int C, int r, int k) {
    bool zusammen;
    const int n = myl_wahl_n(posp, r, k, &zusammen);
    myl_achtung_punkte_rumpf(q, kp, ablage, teile, q_zeile, gruppe, d, n, kap2, mult, punkt_schieb, C, (n + C - 1) / C,
                             zusammen ? wahl : nullptr, kap);
}

MYL_KERN void myl_achtung_punkte_w(const myl_i16* q, const myl_i16* kp, const myl_i32* wahl, myl_i32* ablage,
                                   myl_i32* teile, const myl_i32* posp, int q_zeile, int gruppe, int d, int kap,
                                   int kap2, int mult, int punkt_schieb, int C, int r, int k) {
    achtung_punkte_w_rumpf(q, kp, wahl, ablage, teile, posp, q_zeile, gruppe, d, kap, kap2, mult, punkt_schieb, C, r, k);
}

MYL_KERN void myl_achtung_punkte_w_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    achtung_punkte_w_rumpf((const myl_i16*)e[0], (const myl_i16*)e[1], (const myl_i32*)e[2], (myl_i32*)e[3],
                           (myl_i32*)e[4], (const myl_i32*)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9],
                           (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14], (int)e[15]);
}

MYL_GERAET void achtung_exp_w_rumpf(myl_i32* ablage, myl_i32* teile, const myl_i16* lut, const myl_i32* posp, int kap,
                                    int kap2, int laenge, int lut_schieb, int C, int r, int k) {
    // `kap` (der Spiegel) bleibt in der Liste wie bei den anderen drei Starts;
    // die Exponenten lesen nur die Ablage.
    (void)kap;
    bool zusammen;
    const int n = myl_wahl_n(posp, r, k, &zusammen);
    myl_achtung_exp_rumpf(ablage, teile, lut, n, kap2, laenge, lut_schieb, C, (n + C - 1) / C);
}

MYL_KERN void myl_achtung_exp_w(myl_i32* ablage, myl_i32* teile, const myl_i16* lut, const myl_i32* posp, int kap,
                                int kap2, int laenge, int lut_schieb, int C, int r, int k) {
    achtung_exp_w_rumpf(ablage, teile, lut, posp, kap, kap2, laenge, lut_schieb, C, r, k);
}

MYL_KERN void myl_achtung_exp_w_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    achtung_exp_w_rumpf((myl_i32*)e[0], (myl_i32*)e[1], (const myl_i16*)e[2], (const myl_i32*)e[3], (int)e[4],
                        (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10]);
}

MYL_GERAET void achtung_pv_w_rumpf(const myl_i16* vp, const myl_i32* wahl, myl_i32* ablage, myl_i32* teile,
                                   const myl_i32* posp, int gruppe, int d, int kap, int kap2, int frac, int C, int r,
                                   int k) {
    bool zusammen;
    const int n = myl_wahl_n(posp, r, k, &zusammen);
    myl_achtung_pv_rumpf(vp, ablage, teile, gruppe, d, n, kap2, frac, C, (n + C - 1) / C, zusammen ? wahl : nullptr,
                         kap);
}

MYL_KERN void myl_achtung_pv_w(const myl_i16* vp, const myl_i32* wahl, myl_i32* ablage, myl_i32* teile,
                               const myl_i32* posp, int gruppe, int d, int kap, int kap2, int frac, int C, int r,
                               int k) {
    achtung_pv_w_rumpf(vp, wahl, ablage, teile, posp, gruppe, d, kap, kap2, frac, C, r, k);
}

MYL_KERN void MYL_GRENZEN(256, 3) myl_achtung_pv_w_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    achtung_pv_w_rumpf((const myl_i16*)e[0], (const myl_i32*)e[1], (myl_i32*)e[2], (myl_i32*)e[3],
                       (const myl_i32*)e[4], (int)e[5], (int)e[6], (int)e[7], (int)e[8], (int)e[9], (int)e[10],
                       (int)e[11], (int)e[12]);
}

MYL_GERAET void achtung_summe_w_rumpf(const myl_i32* teile, myl_i16* aus, const myl_i32* posp, int d, int frac, int C,
                                      int r, int k) {
    bool zusammen;
    const int n = myl_wahl_n(posp, r, k, &zusammen);
    myl_achtung_summe_rumpf(teile, aus, d, (n + C - 1) / C, frac);
}

MYL_KERN void myl_achtung_summe_w(const myl_i32* teile, myl_i16* aus, const myl_i32* posp, int d, int frac, int C,
                                  int r, int k) {
    achtung_summe_w_rumpf(teile, aus, posp, d, frac, C, r, k);
}

MYL_KERN void myl_achtung_summe_w_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    achtung_summe_w_rumpf((const myl_i32*)e[0], (myl_i16*)e[1], (const myl_i32*)e[2], (int)e[3], (int)e[4], (int)e[5],
                          (int)e[6], (int)e[7]);
}

// ⚑ **Der Anteil einer Karte am Gemisch** (2026-12-13): die gewichtete Summe
// ihrer Experten in int64, ohne Runden, nach `ziel` und `ziel2` (die andere
// Karte). Die Plaetze dieser Karte sind teil, teil + teile, ...; ihre
// Ausgaben liegen dicht in `ausgaben` (je n Werte). Beide Anteile zusammen
// sind die Summe von `mische_experten` vor dem Runden.
MYL_GERAET void myl_mischen_teil_rumpf(const myl_i16* ausgaben, const myl_i32* gewichte, myl_i64* ziel, myl_i64* ziel2,
                                       int n, int k, int teil, int teile) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    myl_i64 akku = 0;
    for (int j = teil; j < k; j += teile) {
        akku += (myl_i64)ausgaben[(myl_i64)(j / teile) * n + i] * (myl_i64)gewichte[j];
    }
    ziel[i] = akku;
    ziel2[i] = akku;
}

MYL_KERN void myl_mischen_teil(const myl_i16* ausgaben, const myl_i32* gewichte, myl_i64* ziel, myl_i64* ziel2, int n,
                               int k, int teil, int teile) {
    myl_mischen_teil_rumpf(ausgaben, gewichte, ziel, ziel2, n, k, teil, teile);
}

// ⚑ **Die Teilsummen der Karten zusammen, als int16** (Stromweg mit Teilung
// je Ebene, R11 Weg B, 2026-12-25): dieselbe Rechnung wie der Residualkern
// des Kartenwegs mit `misch == 2` (Ausgangsprojektion: die rohen Summen je
// Zeile aller Karten zusammen, dann umskaliert wie `aus_schreiben`) und
// `misch == 3` (Gemisch aus `myl_mischen_teil` und geteilter Experte als
// Teilsumme, mal Sigmoid seines Tors). Das Ergebnis geht als int16 nach
// `aus` und nicht in einen Residualstrom: Danach speist die Bauart mit vier
// Stroemen es ein wie mit einer Karte. Ganze Zahlen addieren sich exakt,
// also dieselben Zahlen wie der Auftrag, der die ganze Zeile rechnet.
MYL_GERAET void myl_teilsummen_aus_rumpf(const myl_i64* b, const myl_i64* geteilt, const myl_i8* teil_abst,
                                         const myl_i16* tor_roh, const myl_i16* sig_lut, myl_i16* aus, int n,
                                         int teile, int misch, int frac, int tor_frac, int sig_laenge,
                                         int sig_versatz, int sig_ein, int sig_aus) {
    const int i = (int)(blockIdx.x * blockDim.x + threadIdx.x);
    if (i >= n) {
        return;
    }
    myl_i64 summe = 0;
    for (int c = 0; c < teile; c++) {
        summe += b[(myl_i64)c * n + i];
    }
    if (misch == 2) {
        aus[i] = klemmen(umskalieren(summe, (int)teil_abst[i]));
        return;
    }
    myl_i64 gsumme = 0;
    for (int c = 0; c < teile; c++) {
        gsumme += geteilt[(myl_i64)c * n + i];
    }
    const myl_i32 dom = rescale32((myl_i32)tor_roh[0], tor_frac, sig_ein);
    const myl_i64 tor = sigmoid_nach(dom, sig_lut, sig_laenge, sig_versatz, sig_aus);
    const myl_i16 gemischt = klemmen16(rr64(summe, frac));
    const myl_i16 g = klemmen(umskalieren(gsumme, (int)teil_abst[i]));
    aus[i] = klemmen16((myl_i64)gemischt + rr64((myl_i64)g * tor, sig_aus));
}

MYL_KERN void myl_teilsummen_aus(const myl_i64* b, const myl_i64* geteilt, const myl_i8* teil_abst,
                                 const myl_i16* tor_roh, const myl_i16* sig_lut, myl_i16* aus, int n, int teile,
                                 int misch, int frac, int tor_frac, int sig_laenge, int sig_versatz, int sig_ein,
                                 int sig_aus) {
    myl_teilsummen_aus_rumpf(b, geteilt, teil_abst, tor_roh, sig_lut, aus, n, teile, misch, frac, tor_frac,
                             sig_laenge, sig_versatz, sig_ein, sig_aus);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel` (gebuendelter
// Vorlauf auf zwei Karten, 2026-12-16: vorher ein Start je Token, bei 60 k
// Token 2,4 Millionen Starts je Karte).
MYL_KERN void myl_mischen_teil_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_mischen_teil_rumpf((const myl_i16*)e[0], (const myl_i32*)e[1], (myl_i64*)e[2], (myl_i64*)e[3], (int)e[4],
                           (int)e[5], (int)e[6], (int)e[7]);
}

// ── Rueckweg einer Matrix fuer das Training (2026-12-18) ──────────────
//
// `dL/dx` wie `backward::gx_spalten`: je Spalte j und Stapeleintrag b die
// exakte Summe `sum_i (g_bi * w_ij) << (ref - shift_i)` in 128 Bit (die CPU
// sammelt je Ausrichtung in int64 und schiebt am Ende in 128 Bit zusammen,
// dieselbe ganze Zahl), dann `rr128` um `ref`, gekappt auf int64,
// `rescale64(g_frac -> gx_frac)` und gekappt auf int32. Ein Faden je
// (j, b); `w` liegt Zeile fuer Zeile (zeilen x spalten, int8), `g` je
// Stapeleintrag eine Zeile zu `zeilen` int32.
MYL_KERN void myl_rueck_gx(const myl_i8* w, const myl_u8* shifts, const myl_i32* g, myl_i32* gx, int zeilen,
                           int spalten, int stapel, int ref_shift, int g_frac, int gx_frac) {
    const myl_i64 j = (myl_i64)blockIdx.x * blockDim.x + threadIdx.x;
    const myl_i64 b = blockIdx.y;
    if (j >= spalten || b >= stapel) {
        return;
    }
    const myl_i32* gb = g + b * zeilen;
    myl_i128 summe = 0;
    for (int i = 0; i < zeilen; i++) {
        const myl_i64 gi = (myl_i64)gb[i];
        if (gi == 0) {
            continue;
        }
        const int ausrichtung = ref_shift - (int)shifts[i];
        summe += ((myl_i128)(gi * (myl_i64)w[(myl_i64)i * spalten + j])) << ausrichtung;
    }
    myl_i128 geschoben = rr128(summe, ref_shift);
    const myl_i128 grenze = (myl_i128)9223372036854775807LL;
    if (geschoben > grenze) {
        geschoben = grenze;
    } else if (geschoben < -grenze - 1) {
        geschoben = -grenze - 1;
    }
    const myl_i64 y = rescale64((myl_i64)geschoben, g_frac, gx_frac);
    gx[b * spalten + j] = y < -2147483647LL - 1 ? (myl_i32)(-2147483647 - 1) : (y > 2147483647LL ? (myl_i32)2147483647 : (myl_i32)y);
}

// `dL/dW` wie die Summe in `backward::linear_backward_summierend`:
// `sum_b g_bi * x_bj` in int64, je Gewicht ein Faden (Gitter x ueber die
// Spalten, y ueber die Zeilen). Geschrieben wird die Summe des Stapels; der
// Aufrufer addiert sie zu seiner.
//
// `begrenzt != 0`: jedes Produkt erst auf int32 gekappt, wie
// `linear_backward_begrenzt` je Position (`begrenze(g_i * x_j)`), dessen
// Aufrufer die Positionen dann in int64 addieren.
MYL_KERN void myl_rueck_gw(const myl_i32* g, const myl_i16* x, myl_i64* summe, int zeilen, int spalten, int stapel,
                           int begrenzt) {
    const myl_i64 j = (myl_i64)blockIdx.x * blockDim.x + threadIdx.x;
    const myl_i64 i = blockIdx.y;
    if (j >= spalten || i >= zeilen) {
        return;
    }
    myl_i64 s = 0;
    for (int b = 0; b < stapel; b++) {
        myl_i64 p = (myl_i64)g[(myl_i64)b * zeilen + i] * (myl_i64)x[(myl_i64)b * spalten + j];
        if (begrenzt) {
            p = p < -2147483647LL - 1 ? -2147483647LL - 1 : (p > 2147483647LL ? 2147483647LL : p);
        }
        s += p;
    }
    summe[i * spalten + j] = s;
}

// ⚑ **Gekachelt, in 64 Bit** (2026-12-24): dieselben Summen wie
// `myl_rueck_gx` und `myl_rueck_gw`, als Matrixprodukt in Kacheln zu 64 x 64
// aus dem gemeinsamen Speicher (je Faden 4 x 4 Summen), Stuecke zu 16 ueber
// die summierte Achse. Vorher las jeder Faden seine ganze Spalte aus dem
// globalen Speicher, und `dL/dx` summierte in 128 Bit.
//
// `myl_rueck_gx_k` summiert in 64 Bit. Das gilt nur, wenn der Aufrufer belegt
// hat, dass keine Summe int64 verlaesst (`rueckweg.rs`, Schranke ueber die
// groessten Betraege je Zeile von `g`, die Gewichte und ihre Ausrichtung);
// dann ist sie dieselbe ganze Zahl wie in 128 Bit, und Runden, Kappen und
// Umskalieren danach sind dieselbe Rechnung. Das Gewicht kommt ausgerichtet
// in den gemeinsamen Speicher (`w * 2^(ref - shift)`, der Aufrufer belegt
// `ref - shift <= 24`, also passt es in int32).
//
// `myl_rueck_gw_k` kappt jedes Produkt nur in den Zeilenkacheln, die der
// Aufrufer in `kappen` markiert (ein Byte je 64 Zeilen): Dort kann ein Produkt
// die Grenze von int32 ueberschreiten. In den anderen ist jedes Produkt
// hoechstens `max|g_i| * max|x| <= 2^31 - 1`, das Kappen also ohne Wirkung.
#define RK_KACHEL 64
#define RK_STUECK 16
#define RK_SEITE 16
#define RK_JE (RK_KACHEL / RK_SEITE)
#define RK_FAEDEN (RK_SEITE * RK_SEITE)

// Gitter x ueber Spaltenkacheln (j), y ueber Kacheln der Positionen (b).
MYL_GERAET void rueck_gx_k_rumpf(const myl_i8* w, const myl_u8* shifts, const myl_i32* g, myl_i32* gx, int zeilen,
                                 int spalten, int stapel, int ref_shift, int g_frac, int gx_frac) {
    __shared__ myl_i32 kg[RK_STUECK][RK_KACHEL + 1];
    __shared__ myl_i32 kw[RK_STUECK][RK_KACHEL + 1];
    const int tx = (int)threadIdx.x;
    const int ty = (int)threadIdx.y;
    const int faden = ty * RK_SEITE + tx;
    const myl_i64 b0 = (myl_i64)blockIdx.y * RK_KACHEL;
    const myl_i64 j0 = (myl_i64)blockIdx.x * RK_KACHEL;
    myl_i64 summe[RK_JE][RK_JE];
    for (int r = 0; r < RK_JE; r++) {
        for (int c = 0; c < RK_JE; c++) {
            summe[r][c] = 0;
        }
    }
    for (int i0 = 0; i0 < zeilen; i0 += RK_STUECK) {
        for (int e = faden; e < RK_STUECK * RK_KACHEL; e += RK_FAEDEN) {
            // `g`: je Position 16 aufeinanderfolgende Zeilen.
            const int ii = e % RK_STUECK;
            const int bb = e / RK_STUECK;
            const myl_i64 b = b0 + bb;
            const int i = i0 + ii;
            kg[ii][bb] = (b < stapel && i < zeilen) ? g[b * zeilen + i] : 0;
            // `w`: je Zeile 64 aufeinanderfolgende Spalten, ausgerichtet.
            const int iw = i0 + e / RK_KACHEL;
            const myl_i64 j = j0 + e % RK_KACHEL;
            kw[e / RK_KACHEL][e % RK_KACHEL] =
                (iw < zeilen && j < spalten)
                    ? (myl_i32)w[(myl_i64)iw * spalten + j] * ((myl_i32)1 << (ref_shift - (int)shifts[iw]))
                    : 0;
        }
        __syncthreads();
        for (int k = 0; k < RK_STUECK; k++) {
            myl_i64 wv[RK_JE];
            for (int c = 0; c < RK_JE; c++) {
                wv[c] = (myl_i64)kw[k][tx + RK_SEITE * c];
            }
            for (int r = 0; r < RK_JE; r++) {
                const myl_i64 gv = (myl_i64)kg[k][ty + RK_SEITE * r];
                for (int c = 0; c < RK_JE; c++) {
                    summe[r][c] += gv * wv[c];
                }
            }
        }
        __syncthreads();
    }
    for (int r = 0; r < RK_JE; r++) {
        const myl_i64 b = b0 + ty + RK_SEITE * r;
        for (int c = 0; c < RK_JE; c++) {
            const myl_i64 j = j0 + tx + RK_SEITE * c;
            if (b < stapel && j < spalten) {
                const myl_i64 y = rescale64(rr64(summe[r][c], ref_shift), g_frac, gx_frac);
                gx[b * spalten + j] =
                    y < -2147483647LL - 1 ? (myl_i32)(-2147483647 - 1) : (y > 2147483647LL ? (myl_i32)2147483647 : (myl_i32)y);
            }
        }
    }
}

MYL_KERN MYL_GRENZEN(RK_FAEDEN, 2) void myl_rueck_gx_k(const myl_i8* w, const myl_u8* shifts, const myl_i32* g,
                                                       myl_i32* gx, int zeilen, int spalten, int stapel,
                                                       int ref_shift, int g_frac, int gx_frac) {
    rueck_gx_k_rumpf(w, shifts, g, gx, zeilen, spalten, stapel, ref_shift, g_frac, gx_frac);
}

// ⚑ **Viele Auftraege in einem Start** (2026-12-24): je Auftrag eine Ebene des
// Gitters (z) und eine Zeile in `tafel` (w, shifts, g, gx, zeilen, spalten,
// stapel, ref_shift, g_frac, gx_frac); derselbe Rumpf wie `myl_rueck_gx_k`.
// Bloecke ausserhalb der Masse ihres Auftrags kehren gleich zurueck. Fuer die
// Experten eines Gemischs: hunderte kleine Matrizen je Ebene, vorher je eine
// mit Sperre, Starts und Warten.
MYL_KERN MYL_GRENZEN(RK_FAEDEN, 2) void myl_rueck_gx_k_viele(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    const int spalten = (int)e[5];
    const int stapel = (int)e[6];
    if ((myl_i64)blockIdx.x * RK_KACHEL >= spalten || (myl_i64)blockIdx.y * RK_KACHEL >= stapel) {
        return;
    }
    rueck_gx_k_rumpf((const myl_i8*)e[0], (const myl_u8*)e[1], (const myl_i32*)e[2], (myl_i32*)e[3], (int)e[4], spalten,
                     stapel, (int)e[7], (int)e[8], (int)e[9]);
}

// Gitter x ueber Spaltenkacheln (j), y ueber Zeilenkacheln (i).
MYL_GERAET void rueck_gw_k_rumpf(const myl_i32* g, const myl_i16* x, const myl_u8* kappen, myl_i64* summe, int zeilen,
                                 int spalten, int stapel) {
    __shared__ myl_i32 kg[RK_STUECK][RK_KACHEL + 1];
    __shared__ myl_i32 kx[RK_STUECK][RK_KACHEL + 1];
    const int tx = (int)threadIdx.x;
    const int ty = (int)threadIdx.y;
    const int faden = ty * RK_SEITE + tx;
    const myl_i64 i0 = (myl_i64)blockIdx.y * RK_KACHEL;
    const myl_i64 j0 = (myl_i64)blockIdx.x * RK_KACHEL;
    const bool kappe = kappen[blockIdx.y] != 0;
    myl_i64 s[RK_JE][RK_JE];
    for (int r = 0; r < RK_JE; r++) {
        for (int c = 0; c < RK_JE; c++) {
            s[r][c] = 0;
        }
    }
    for (int b0 = 0; b0 < stapel; b0 += RK_STUECK) {
        for (int e = faden; e < RK_STUECK * RK_KACHEL; e += RK_FAEDEN) {
            const int bb = e / RK_KACHEL;
            const int ii = e % RK_KACHEL;
            const myl_i64 b = b0 + bb;
            kg[bb][ii] = (b < stapel && i0 + ii < zeilen) ? g[b * zeilen + i0 + ii] : 0;
            kx[bb][ii] = (b < stapel && j0 + ii < spalten) ? (myl_i32)x[b * spalten + j0 + ii] : 0;
        }
        __syncthreads();
        if (kappe) {
            for (int k = 0; k < RK_STUECK; k++) {
                for (int r = 0; r < RK_JE; r++) {
                    const myl_i64 gv = (myl_i64)kg[k][ty + RK_SEITE * r];
                    for (int c = 0; c < RK_JE; c++) {
                        myl_i64 p = gv * (myl_i64)kx[k][tx + RK_SEITE * c];
                        p = p < -2147483647LL - 1 ? -2147483647LL - 1 : (p > 2147483647LL ? 2147483647LL : p);
                        s[r][c] += p;
                    }
                }
            }
        } else {
            for (int k = 0; k < RK_STUECK; k++) {
                myl_i64 xv[RK_JE];
                for (int c = 0; c < RK_JE; c++) {
                    xv[c] = (myl_i64)kx[k][tx + RK_SEITE * c];
                }
                for (int r = 0; r < RK_JE; r++) {
                    const myl_i64 gv = (myl_i64)kg[k][ty + RK_SEITE * r];
                    for (int c = 0; c < RK_JE; c++) {
                        s[r][c] += gv * xv[c];
                    }
                }
            }
        }
        __syncthreads();
    }
    for (int r = 0; r < RK_JE; r++) {
        const myl_i64 i = i0 + ty + RK_SEITE * r;
        for (int c = 0; c < RK_JE; c++) {
            const myl_i64 j = j0 + tx + RK_SEITE * c;
            if (i < zeilen && j < spalten) {
                summe[i * spalten + j] = s[r][c];
            }
        }
    }
}

MYL_KERN MYL_GRENZEN(RK_FAEDEN, 2) void myl_rueck_gw_k(const myl_i32* g, const myl_i16* x, const myl_u8* kappen,
                                                       myl_i64* summe, int zeilen, int spalten, int stapel) {
    rueck_gw_k_rumpf(g, x, kappen, summe, zeilen, spalten, stapel);
}

// Wie `myl_rueck_gx_k_viele` fuer `dL/dW`: je Auftrag eine Zeile in `tafel`
// (g, x, kappen, summe, zeilen, spalten, stapel), derselbe Rumpf wie
// `myl_rueck_gw_k`.
MYL_KERN MYL_GRENZEN(RK_FAEDEN, 2) void myl_rueck_gw_k_viele(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    const int zeilen = (int)e[4];
    const int spalten = (int)e[5];
    if ((myl_i64)blockIdx.x * RK_KACHEL >= spalten || (myl_i64)blockIdx.y * RK_KACHEL >= zeilen) {
        return;
    }
    rueck_gw_k_rumpf((const myl_i32*)e[0], (const myl_i16*)e[1], (const myl_u8*)e[2], (myl_i64*)e[3], zeilen, spalten,
                     (int)e[6]);
}

// ⚑ **Der Kern der Aufmerksamkeit rueckwaerts** (Training, 2026-12-24):
// dieselbe Rechnung wie `backward::attention_backward_dazu` fuer jede
// Abfrage `t` jedes Kopfes `h`, ueber alle Abfragen summiert. Zwei Kerne:
// `myl_achtung_rueck_a` je Abfrage (Gitter x: t, y: h) rechnet
// `gp_j = kappe32(rr(sum_d g_d v_jd, v_frac))`, die Ableitung der Softmax
// (`gs_j = kappe32(rr((gp_j - rr(sum_j gp_j p_j, p_frac)) p_j, p_frac))`,
// abgelegt in `gs`, dreieckig wie `p`) und `gq_d` (Summe in 128 Bit, mal
// `score_mult`, gerundet um `gq_shift`, auf int64 und int32 gekappt);
// `myl_achtung_rueck_b` je Schluessel (Gitter x: j, y: KV-Kopf, ein Faden je
// Dimension) summiert ueber die Koepfe seiner Gruppe und alle Abfragen
// `t >= j` die gekappten Beitraege `kappe32(rr(gs q_d score_mult, gk_shift))`
// und `kappe32(rr(g_d p_j, p_frac))` exakt in int64. Ganze Zahlen, also ist
// jede Reihenfolge dieselbe Summe. Lage: `g` und `q` je Position, Kopf,
// Dimension; `k`, `v` je Position, KV-Kopf, Dimension; `p` und `gs` je Kopf
// dreieckig (Kopf h ab `h * t_len (t_len + 1) / 2`, Abfrage t ab
// `t (t + 1) / 2`, dann j = 0..=t).
#define AR_FAEDEN 256
#define AR_HD 256

MYL_GERAET myl_i32 ar_kappe32(myl_i64 x) {
    return x < -2147483647LL - 1 ? (myl_i32)(-2147483647 - 1) : (x > 2147483647LL ? (myl_i32)2147483647 : (myl_i32)x);
}

MYL_KERN MYL_GRENZEN(AR_FAEDEN, 1) void myl_achtung_rueck_a(const myl_i32* g, const myl_i16* k,
                                                          const myl_i16* v, const myl_i32* p, myl_i32* gs,
                                                          myl_i32* gq, int t_len, int koepfe, int kv_koepfe, int hd,
                                                          int p_frac, int v_frac, int gq_shift, int score_mult) {
    __shared__ myl_i32 sg[AR_HD];
    __shared__ myl_i64 teil[AR_FAEDEN];
    const int t = (int)blockIdx.x;
    const int h = (int)blockIdx.y;
    const int f = (int)threadIdx.x;
    const int gruppe = koepfe / kv_koepfe;
    const int kv = h / gruppe;
    const myl_i64 dreieck = (myl_i64)t_len * (t_len + 1) / 2;
    const myl_i64 zeile = (myl_i64)h * dreieck + (myl_i64)t * (t + 1) / 2;
    const myl_i32* gt = g + ((myl_i64)t * koepfe + h) * hd;
    for (int d = f; d < hd; d += AR_FAEDEN) {
        sg[d] = gt[d];
    }
    __syncthreads();
    // gp_j und die Summe gp_j * p_j (int64 wie auf der CPU).
    myl_i64 summe = 0;
    for (int j = f; j <= t; j += AR_FAEDEN) {
        const myl_i16* vj = v + ((myl_i64)j * kv_koepfe + kv) * hd;
        myl_i64 acc = 0;
        for (int d = 0; d < hd; d++) {
            acc += (myl_i64)sg[d] * (myl_i64)vj[d];
        }
        const myl_i32 gp = ar_kappe32(rr64(acc, v_frac));
        gs[zeile + j] = gp;
        summe += (myl_i64)gp * (myl_i64)p[zeile + j];
    }
    teil[f] = summe;
    __syncthreads();
    for (int breite = AR_FAEDEN / 2; breite > 0; breite /= 2) {
        if (f < breite) {
            teil[f] += teil[f + breite];
        }
        __syncthreads();
    }
    const myl_i64 mitte = rr64(teil[0], p_frac);
    for (int j = f; j <= t; j += AR_FAEDEN) {
        const myl_i64 pj = (myl_i64)p[zeile + j];
        gs[zeile + j] = ar_kappe32(rr64(((myl_i64)gs[zeile + j] - mitte) * pj, p_frac));
    }
    __syncthreads();
    // gq_d = kappe(rr128(sum_j gs_j k_jd * score_mult, gq_shift)).
    for (int d = f; d < hd; d += AR_FAEDEN) {
        myl_i128 acc = 0;
        for (int j = 0; j <= t; j++) {
            const myl_i64 gsj = (myl_i64)gs[zeile + j];
            if (gsj != 0) {
                acc += (myl_i128)gsj * (myl_i128)k[((myl_i64)j * kv_koepfe + kv) * hd + d];
            }
        }
        myl_i128 geschoben = rr128(acc * (myl_i128)score_mult, gq_shift);
        const myl_i128 grenze = (myl_i128)9223372036854775807LL;
        if (geschoben > grenze) {
            geschoben = grenze;
        } else if (geschoben < -grenze - 1) {
            geschoben = -grenze - 1;
        }
        gq[((myl_i64)t * koepfe + h) * hd + d] = ar_kappe32((myl_i64)geschoben);
    }
}

MYL_KERN MYL_GRENZEN(AR_HD, 2) void myl_achtung_rueck_b(const myl_i32* g, const myl_i16* q, const myl_i32* p,
                                                      const myl_i32* gs, myl_i64* gk, myl_i64* gv, int t_len,
                                                      int koepfe, int kv_koepfe, int hd, int p_frac, int gk_shift,
                                                      int score_mult) {
    const int j = (int)blockIdx.x;
    const int kv = (int)blockIdx.y;
    const int d = (int)threadIdx.x;
    if (d >= hd) {
        return;
    }
    const int gruppe = koepfe / kv_koepfe;
    const myl_i64 dreieck = (myl_i64)t_len * (t_len + 1) / 2;
    myl_i64 sk = 0;
    myl_i64 sv = 0;
    for (int im = 0; im < gruppe; im++) {
        const int h = kv * gruppe + im;
        for (int t = j; t < t_len; t++) {
            const myl_i64 stelle = (myl_i64)h * dreieck + (myl_i64)t * (t + 1) / 2 + j;
            const myl_i64 gsj = (myl_i64)gs[stelle];
            const myl_i64 pj = (myl_i64)p[stelle];
            const myl_i64 i = ((myl_i64)t * koepfe + h) * hd + d;
            if (gsj != 0) {
                sk += (myl_i64)ar_kappe32(rr64(gsj * (myl_i64)q[i] * (myl_i64)score_mult, gk_shift));
            }
            sv += (myl_i64)ar_kappe32(rr64((myl_i64)g[i] * pj, p_frac));
        }
    }
    gk[((myl_i64)j * kv_koepfe + kv) * hd + d] = sk;
    gv[((myl_i64)j * kv_koepfe + kv) * hd + d] = sv;
}

// ⚑ **Der Kern der Aufmerksamkeit vorwaerts mit Spur** (Training,
// 2026-12-24): dieselbe Rechnung wie `attention::attention_int_mit_spur` fuer
// eine Abfrage `t` eines Kopfes `h` ueber die Schluessel `0..=t` (Gitter x: t,
// y: h): Punktzahlen `(dot(q, k_j) * score_mult) >> score_shift` gerundet und
// auf int32 abgeschnitten wie `as i32`, `softmax_int` (Groesstes, Exponenten
// aus der Tafel, Summe mit Umlauf in int32, gerundete Division; Summe null
// gibt die Gleichverteilung), die Ausgabe `kappe16(rr(sum_j p_j v_jd,
// p_frac))`. Die Wahrscheinlichkeiten landen dreieckig in `p` wie im
// Rueckweg (`myl_achtung_rueck_a`). Summen in int64 und mit Umlauf in int32
// haengen nicht an der Reihenfolge.
MYL_KERN MYL_GRENZEN(AR_FAEDEN, 1) void myl_achtung_vor(const myl_i16* q, const myl_i16* k, const myl_i16* v,
                                                      const myl_i16* lut, myl_i32* p, myl_i16* aus, int t_len,
                                                      int koepfe, int kv_koepfe, int hd, int score_mult,
                                                      int score_shift, int laenge, int lut_shift, int p_frac) {
    __shared__ myl_i16 sq[AR_HD];
    __shared__ myl_i32 groesst[AR_FAEDEN];
    __shared__ unsigned int summe[AR_FAEDEN];
    const int t = (int)blockIdx.x;
    const int h = (int)blockIdx.y;
    const int f = (int)threadIdx.x;
    const int kv = h / (koepfe / kv_koepfe);
    const myl_i64 dreieck = (myl_i64)t_len * (t_len + 1) / 2;
    const myl_i64 zeile = (myl_i64)h * dreieck + (myl_i64)t * (t + 1) / 2;
    const myl_i16* qt = q + ((myl_i64)t * koepfe + h) * hd;
    for (int d = f; d < hd; d += AR_FAEDEN) {
        sq[d] = qt[d];
    }
    __syncthreads();
    // Punktzahlen, zunaechst in `p` abgelegt.
    myl_i32 m = (myl_i32)(-2147483647 - 1);
    for (int j = f; j <= t; j += AR_FAEDEN) {
        const myl_i16* kj = k + ((myl_i64)j * kv_koepfe + kv) * hd;
        myl_i64 acc = 0;
        for (int d = 0; d < hd; d++) {
            acc += (myl_i64)sq[d] * (myl_i64)kj[d];
        }
        const myl_i32 z = (myl_i32)(unsigned int)(myl_u64)rr64(acc * (myl_i64)score_mult, score_shift);
        p[zeile + j] = z;
        m = z > m ? z : m;
    }
    groesst[f] = m;
    __syncthreads();
    for (int breite = AR_FAEDEN / 2; breite > 0; breite /= 2) {
        if (f < breite) {
            groesst[f] = groesst[f + breite] > groesst[f] ? groesst[f + breite] : groesst[f];
        }
        __syncthreads();
    }
    m = groesst[0];
    const myl_i32 eins = (myl_i32)1 << p_frac;
    const myl_i32 lut_eins = laenge > 0 ? (myl_i32)lut[0] : 1;
    unsigned int s = 0;
    for (int j = f; j <= t; j += AR_FAEDEN) {
        const myl_i32 w = exp_nach(saett_minus32(m, p[zeile + j]), lut, laenge, lut_shift, lut_eins);
        p[zeile + j] = w;
        s += (unsigned int)w;
    }
    summe[f] = s;
    __syncthreads();
    for (int breite = AR_FAEDEN / 2; breite > 0; breite /= 2) {
        if (f < breite) {
            summe[f] += summe[f + breite];
        }
        __syncthreads();
    }
    const myl_i32 ss = (myl_i32)(summe[0] > 2147483647u ? (myl_i64)summe[0] - 4294967296LL : (myl_i64)summe[0]);
    const int n = t + 1;
    for (int j = f; j <= t; j += AR_FAEDEN) {
        if (ss == 0) {
            const myl_i32 basis = eins / n;
            const myl_i32 rest = eins - basis * n;
            p[zeile + j] = basis + (j < rest ? 1 : 0);
        } else {
            const myl_i32 num = mal32(p[zeile + j], eins);
            const myl_i32 qq = num / ss;
            const myl_i32 r = num % ss;
            const myl_i64 doppelt = (r < 0 ? -(myl_i64)r : (myl_i64)r) * 2;
            const myl_i64 nenner = ss < 0 ? -(myl_i64)ss : (myl_i64)ss;
            if (doppelt > nenner || (doppelt == nenner && (qq & 1) != 0)) {
                p[zeile + j] = ((num > 0) == (ss > 0)) ? qq + 1 : qq - 1;
            } else {
                p[zeile + j] = qq;
            }
        }
    }
    __syncthreads();
    for (int d = f; d < hd; d += AR_FAEDEN) {
        myl_i64 acc = 0;
        for (int j = 0; j <= t; j++) {
            const myl_i64 pj = (myl_i64)p[zeile + j];
            if (pj != 0) {
                acc += pj * (myl_i64)v[((myl_i64)j * kv_koepfe + kv) * hd + d];
            }
        }
        const myl_i64 y = rr64(acc, p_frac);
        aus[((myl_i64)t * koepfe + h) * hd + d] = (myl_i16)(y < -32768 ? -32768 : (y > 32767 ? 32767 : y));
    }
}

// ⚑ **Der Rueckweg der Rekurrenz eines Zustandskopfes** (Training, 2026-12-19):
// je Block ein Paar aus Folge und Wertkopf, dieselbe Rechnung wie
// `zustandsrueckweg::kopf_rueckwaerts` auf der CPU, Zahl fuer Zahl: vorwaerts
// jeden `abstand`-ten Zustand halten, dann je Abschnitt von hinten neu rechnen
// (mit Spur: davor, verblasst, danach, kv, delta) und Token fuer Token
// rueckwaerts. Spaltenrechnung (ein Faden je Spalte `b`) fuer den Schritt und
// die Summen ueber `a`, Zeilenrechnung (ein Faden je Zeile `a`) fuer die Summen
// ueber `b`; alle Summen exakt in `__int128`, also ist die Reihenfolge frei.
// Der Abstand aendert keine Zahl (das Neurechnen ist dieselbe Rechnung).
// Konstanten wie `zustandsschicht.rs`: ZUSTAND_FRAC 28, ZERFALL_FRAC 28,
// NORM_FRAC 12 (= RUECK_EXTRA), INTERN_FRAC 16, WERT_FRAC 8.
#define ZR_ZUSTAND 28
#define ZR_ZERFALL 28
#define ZR_NORM 12
#define ZR_INTERN 16
#define ZR_WERT 8

MYL_GERAET myl_i64 zr_verblassen(myl_i64 w, myl_i64 g) {
    return (myl_i64)rr128((myl_i128)w * (myl_i128)g, ZR_ZERFALL);
}

#define ZR_FAEDEN 1024

// Die Summe ueber die 32 Bahnen eines Warps, in jeder Bahn (128 Bit, als
// zwei Woerter getauscht; alle Bahnen rufen gemeinsam auf).
MYL_GERAET myl_i128 zr_warp_summe(myl_i128 x) {
    for (int m = 16; m > 0; m >>= 1) {
        const myl_i64 hoch = (myl_i64)(x >> 64);
        const myl_i64 tief = (myl_i64)(myl_u64)x;
        const myl_i64 h2 = myl_tausch(hoch, m);
        const myl_i64 t2 = myl_tausch(tief, m);
        x += (myl_i128)(((myl_u128)(myl_u64)h2 << 64) | (myl_u128)(myl_u64)t2);
    }
    return x;
}

// Die Summe von `feld[0..ZR_FAEDEN)` nach `feld[0]`, als Baum (alle Faeden
// rufen gemeinsam auf, `feld` ist schon geschrieben und abgeschlossen).
MYL_GERAET void zr_baum_summe(myl_i128* feld, int f) {
    for (int weite = ZR_FAEDEN / 2; weite > 0; weite /= 2) {
        if (f < weite) {
            feld[f] += feld[f + weite];
        }
        __syncthreads();
    }
}

MYL_GERAET myl_i32 zr_begrenze(myl_i64 x) {
    return x > (myl_i64)2147483647 ? (myl_i32)2147483647 : (x < -(myl_i64)2147483648LL ? (myl_i32)(-2147483647 - 1) : (myl_i32)x);
}

// Ein Schritt der Rekurrenz in Spalte `b` (nur dieser Faden schreibt sie).
MYL_GERAET void zr_schritt(myl_i64* z, const myl_i16* q, const myl_i16* k, const myl_i16* v, myl_i64 g, myl_i16 beta,
                           int sd, int wd, int b, myl_i64* davor, myl_i64* verblasst, myl_i64* danach, myl_i64* kv_aus,
                           myl_i64* delta_aus) {
    (void)q;
    myl_i128 kv = 0;
    for (int a = 0; a < sd; a++) {
        const myl_i64 i = (myl_i64)a * wd + b;
        if (davor) {
            davor[i] = z[i];
        }
        const myl_i64 s = zr_verblassen(z[i], g);
        z[i] = s;
        if (verblasst) {
            verblasst[i] = s;
        }
        kv += (myl_i128)s * (myl_i128)k[a];
    }
    const myl_i32 kv_mem = (myl_i32)rr128(kv, ZR_ZUSTAND + ZR_NORM - ZR_INTERN);
    const myl_i64 roh = ((myl_i64)v[b] << (ZR_INTERN - ZR_WERT)) - (myl_i64)kv_mem;
    const myl_i32 d = (myl_i32)rr128((myl_i128)(roh * (myl_i64)beta), ZR_WERT);
    for (int a = 0; a < sd; a++) {
        const myl_i64 i = (myl_i64)a * wd + b;
        z[i] += ((myl_i64)k[a] * (myl_i64)d) << (ZR_ZUSTAND - ZR_NORM - ZR_INTERN);
        if (danach) {
            danach[i] = z[i];
        }
    }
    if (kv_aus) {
        kv_aus[b] = kv_mem;
        delta_aus[b] = d;
    }
}

// ⚑ **Ein Schritt der Rekurrenz, die Zeilen auf Gruppen geteilt** (2026-12-24):
// dieselbe Rechnung wie `zr_schritt` fuer alle Spalten, von allen Faeden des
// Blocks gemeinsam. Faden `f` rechnet Spalte `f % wd` in den Zeilen
// `a = r, r + gruppen, ...` mit `r = f / wd` (Faeden ab `gruppen * wd`
// warten); die Summe `kv` je Spalte aus den Teilsummen der Gruppen (exakt in
// 128 Bit) ueber `red`. Vorher rechnete ein Faden je Spalte alle Zeilen.
MYL_GERAET void zr_schritt_gruppen(myl_i64* z, const myl_i16* k, const myl_i16* v, myl_i64 g, myl_i16 beta, int sd,
                                   int wd, int f, int gruppen, myl_i64* davor, myl_i64* verblasst, myl_i64* danach,
                                   myl_i64* kv_aus, myl_i64* delta_aus, myl_i128* red, myl_i64* sh_d) {
    const int b = f % wd;
    const int r = f / wd;
    if (r < gruppen) {
        myl_i128 kv = 0;
        for (int a = r; a < sd; a += gruppen) {
            const myl_i64 i = (myl_i64)a * wd + b;
            if (davor) {
                davor[i] = z[i];
            }
            const myl_i64 s = zr_verblassen(z[i], g);
            z[i] = s;
            if (verblasst) {
                verblasst[i] = s;
            }
            kv += (myl_i128)s * (myl_i128)k[a];
        }
        red[r * wd + b] = kv;
    }
    __syncthreads();
    if (f < wd) {
        myl_i128 kv = 0;
        for (int rr = 0; rr < gruppen; rr++) {
            kv += red[rr * wd + f];
        }
        const myl_i32 kv_mem = (myl_i32)rr128(kv, ZR_ZUSTAND + ZR_NORM - ZR_INTERN);
        const myl_i64 roh = ((myl_i64)v[f] << (ZR_INTERN - ZR_WERT)) - (myl_i64)kv_mem;
        const myl_i32 d = (myl_i32)rr128((myl_i128)(roh * (myl_i64)beta), ZR_WERT);
        sh_d[f] = d;
        if (kv_aus) {
            kv_aus[f] = kv_mem;
            delta_aus[f] = d;
        }
    }
    __syncthreads();
    if (r < gruppen) {
        const myl_i64 d = sh_d[b];
        for (int a = r; a < sd; a += gruppen) {
            const myl_i64 i = (myl_i64)a * wd + b;
            z[i] += ((myl_i64)k[a] * d) << (ZR_ZUSTAND - ZR_NORM - ZR_INTERN);
            if (danach) {
                danach[i] = z[i];
            }
        }
    }
    __syncthreads();
}

// Zeiger: q, k (je Token sd), v, d_aus (je Token wd), g (je Token), beta (je
// Token), dq, dk (je Token sd), dv (je Token wd), dg, dbeta (je Token), anfang
// (Paare + 1 Tokenversaetze), arbeit (je Paar `arbeit_je` i64).
MYL_KERN MYL_GRENZEN(ZR_FAEDEN, 1) void myl_zustand_rueck(const myl_i16* q, const myl_i16* k, const myl_i16* v, const myl_i32* d_aus,
                                const myl_i64* g, const myl_i16* beta, myl_i32* dq, myl_i32* dk, myl_i32* dv,
                                myl_i32* dg, myl_i32* dbeta, const myl_i32* anfang, myl_i64* arbeit, int sd, int wd,
                                int abstand, int gehalten_max, int arbeit_je_tief, int arbeit_je_hoch) {
    // Fest geteilt, fuer Koepfe bis 256 breit (der Wirt prueft das); der
    // Wirt startet `ZR_FAEDEN` Faeden.
    __shared__ myl_i128 red[ZR_FAEDEN];
    __shared__ myl_i128 dkr[256];
    __shared__ myl_i64 sh_alle[4 * 256];
    __shared__ myl_i64 sh_d[256];
    const int p = (int)blockIdx.x;
    const int f = (int)threadIdx.x;
    const int t_anf = anfang[p];
    const int n = anfang[p + 1] - t_anf;
    if (n <= 0) {
        return;
    }
    const myl_i64 S = (myl_i64)sd * wd;
    const myl_i64 arbeit_je = ((myl_i64)arbeit_je_hoch << 31) | (myl_i64)arbeit_je_tief;
    myl_i64* z = arbeit + (myl_i64)p * arbeit_je;
    myl_i64* ds = z + S;
    myl_i64* geh = ds + S;
    myl_i64* seg = geh + (myl_i64)gehalten_max * S;  // abstand * 3 Zustaende
    myl_i64* seg_kv = seg + (myl_i64)abstand * 3 * S;  // abstand * wd
    myl_i64* seg_delta = seg_kv + (myl_i64)abstand * wd;
    myl_i64* sh_do = sh_alle;
    myl_i64* sh_dd = sh_do + wd;
    myl_i64* sh_dkv = sh_dd + wd;
    myl_i64* sh_delta = sh_dkv + wd;
    // ⚑ Die Spaltenphasen mit den Zeilen auf Gruppen geteilt (2026-12-24):
    //   Faden `f` rechnet Spalte `f % wd`, Zeilen `f / wd + gruppen * i`.
    const int gruppen = ZR_FAEDEN / wd;
    const int sp_b = f % wd;
    const int sp_r = f / wd;
    const bool sp_an = sp_r < gruppen;
    // Vorwaerts; nur jeden `abstand`-ten Zustand halten.
    if (sp_an) {
        for (int a = sp_r; a < sd; a += gruppen) {
            z[(myl_i64)a * wd + sp_b] = 0;
            ds[(myl_i64)a * wd + sp_b] = 0;
        }
    }
    __syncthreads();
    for (int t = 0; t < n; t++) {
        const myl_i64 tt = t_anf + t;
        if (t % abstand == 0 && sp_an) {
            myl_i64* h = geh + (myl_i64)(t / abstand) * S;
            for (int a = sp_r; a < sd; a += gruppen) {
                h[(myl_i64)a * wd + sp_b] = z[(myl_i64)a * wd + sp_b];
            }
        }
        zr_schritt_gruppen(z, k + tt * sd, v + tt * wd, g[tt], beta[tt], sd, wd, f, gruppen, 0, 0, 0, 0, 0, red, sh_d);
    }
    const int abschnitte = (n + abstand - 1) / abstand;
    for (int ab = abschnitte - 1; ab >= 0; ab--) {
        const int t0 = ab * abstand;
        const int t1 = t0 + abstand < n ? t0 + abstand : n;
        // Den Abschnitt neu rechnen, mit Spur.
        if (sp_an) {
            const myl_i64* h = geh + (myl_i64)ab * S;
            for (int a = sp_r; a < sd; a += gruppen) {
                z[(myl_i64)a * wd + sp_b] = h[(myl_i64)a * wd + sp_b];
            }
        }
        __syncthreads();
        for (int t = t0; t < t1; t++) {
            const myl_i64 tt = t_anf + t;
            myl_i64* sp = seg + (myl_i64)(t - t0) * 3 * S;
            zr_schritt_gruppen(z, k + tt * sd, v + tt * wd, g[tt], beta[tt], sd, wd, f, gruppen, sp, sp + S, sp + 2 * S,
                               seg_kv + (myl_i64)(t - t0) * wd, seg_delta + (myl_i64)(t - t0) * wd, red, sh_d);
        }
        __syncthreads();
        // ⚑ **Die Zeilenphasen je Warp** (2026-12-24): Warp `w` rechnet die
        //   Zeilen `a = w, w + 32, ...`, seine Bahnen die Spalten `b = bahn,
        //   bahn + 32, ...`; die Zugriffe auf eine Zeile liegen so
        //   nebeneinander (vorher las je Faden eine Zeile, 1 KB auseinander),
        //   die Zeilensumme laeuft als Tausch im Warp. Summen ueber alle
        //   Zeilen und Spalten (dbeta, dg) als Baum statt in einem Faden.
        //   Alle Summen exakt in 128 Bit, also dieselben Zahlen.
        const int warp = f / 32;
        const int bahn = f % 32;
        const int warps = ZR_FAEDEN / 32;
        const int zeilen_runden = (sd + warps - 1) / warps;
        const int spalten_runden = (wd + 31) / 32;
        for (int t = t1 - 1; t >= t0; t--) {
            const myl_i64 tt = t_anf + t;
            const myl_i64* davor = seg + (myl_i64)(t - t0) * 3 * S;
            const myl_i64* verblasst = davor + S;
            const myl_i64* danach = davor + 2 * S;
            const myl_i16* qt = q + tt * sd;
            const myl_i16* kt = k + tt * sd;
            if (f < wd) {
                sh_do[f] = d_aus[tt * wd + f];
                sh_delta[f] = seg_delta[(myl_i64)(t - t0) * wd + f];
            }
            __syncthreads();
            // Lesen mit der Abfrage: dq = S_t . dO, dS += q (x) dO.
            for (int i = 0; i < zeilen_runden; i++) {
                const int a = warp + warps * i;
                myl_i128 summe = 0;
                if (a < sd) {
                    const myl_i64 r = (myl_i64)a * wd;
                    const myl_i64 qa = qt[a];
                    for (int j = 0; j < spalten_runden; j++) {
                        const int b = bahn + 32 * j;
                        if (b < wd) {
                            summe += (myl_i128)danach[r + b] * (myl_i128)sh_do[b];
                            ds[r + b] += qa * sh_do[b];
                        }
                    }
                }
                summe = zr_warp_summe(summe);
                if (a < sd && bahn == 0) {
                    dq[tt * sd + a] = zr_begrenze((myl_i64)rr128(summe, ZR_ZUSTAND));
                }
            }
            __syncthreads();
            // Erster Teil von dk = dS . delta (Zeilen, je Warp), dd = dS^T k
            // (Spalten, je Faden; die Spalten liegen nebeneinander).
            for (int i = 0; i < zeilen_runden; i++) {
                const int a = warp + warps * i;
                myl_i128 summe = 0;
                if (a < sd) {
                    const myl_i64 r = (myl_i64)a * wd;
                    for (int j = 0; j < spalten_runden; j++) {
                        const int b = bahn + 32 * j;
                        if (b < wd) {
                            summe += (myl_i128)ds[r + b] * (myl_i128)sh_delta[b];
                        }
                    }
                }
                summe = zr_warp_summe(summe);
                if (a < sd && bahn == 0) {
                    dkr[a] = summe << (ZR_ZUSTAND - ZR_INTERN);
                }
            }
            if (sp_an) {
                myl_i128 summe = 0;
                for (int a = sp_r; a < sd; a += gruppen) {
                    summe += (myl_i128)ds[(myl_i64)a * wd + sp_b] * (myl_i128)kt[a];
                }
                red[sp_r * wd + sp_b] = summe;
            }
            __syncthreads();
            if (f < wd) {
                myl_i128 summe = 0;
                for (int rr = 0; rr < gruppen; rr++) {
                    summe += red[rr * wd + f];
                }
                sh_dd[f] = (myl_i64)rr128(summe, ZR_NORM);
            }
            __syncthreads();
            // Die Korrektur: dv, dkv, dbeta.
            const myl_i64 be = beta[tt];
            red[f] = 0;
            if (f < wd) {
                const myl_i64 dd = sh_dd[f];
                dv[tt * wd + f] = zr_begrenze((myl_i64)rr128((myl_i128)(dd * be), ZR_WERT + ZR_NORM));
                sh_dkv[f] = -(myl_i64)rr128((myl_i128)(dd * be), ZR_WERT);
                const myl_i64 fehler = ((myl_i64)v[tt * wd + f] << (ZR_INTERN - ZR_WERT)) - seg_kv[(myl_i64)(t - t0) * wd + f];
                red[f] = (myl_i128)dd * (myl_i128)fehler;
            }
            __syncthreads();
            zr_baum_summe(red, f);
            if (f == 0) {
                dbeta[tt] = zr_begrenze((myl_i64)rr128(red[0], ZR_INTERN + ZR_NORM));
            }
            // Lesen mit dem Schluessel: zweiter Teil von dk = S' . dkv, dS += k (x) dkv.
            for (int i = 0; i < zeilen_runden; i++) {
                const int a = warp + warps * i;
                myl_i128 summe = 0;
                if (a < sd) {
                    const myl_i64 r = (myl_i64)a * wd;
                    const myl_i64 ka = kt[a];
                    for (int j = 0; j < spalten_runden; j++) {
                        const int b = bahn + 32 * j;
                        if (b < wd) {
                            summe += (myl_i128)verblasst[r + b] * (myl_i128)sh_dkv[b];
                            ds[r + b] += (myl_i64)rr128((myl_i128)(ka * sh_dkv[b]), ZR_NORM);
                        }
                    }
                }
                summe = zr_warp_summe(summe);
                if (a < sd && bahn == 0) {
                    dk[tt * sd + a] = zr_begrenze((myl_i64)rr128(dkr[a] + summe, ZR_ZUSTAND + ZR_NORM));
                }
            }
            __syncthreads();
            // Der Zerfall: dg = Summe dS' * S_(t-1), dann dS_(t-1) = g * dS'.
            {
                myl_i128 teil = 0;
                const myl_i64 gt = g[tt];
                for (int i = 0; i < zeilen_runden; i++) {
                    const int a = warp + warps * i;
                    if (a < sd) {
                        const myl_i64 r = (myl_i64)a * wd;
                        for (int j = 0; j < spalten_runden; j++) {
                            const int b = bahn + 32 * j;
                            if (b < wd) {
                                teil += (myl_i128)ds[r + b] * (myl_i128)davor[r + b];
                                ds[r + b] = zr_verblassen(ds[r + b], gt);
                            }
                        }
                    }
                }
                red[f] = teil;
            }
            __syncthreads();
            zr_baum_summe(red, f);
            if (f == 0) {
                dg[tt] = zr_begrenze((myl_i64)rr128(red[0], ZR_ZUSTAND + ZR_NORM));
            }
            __syncthreads();
        }
    }
}
