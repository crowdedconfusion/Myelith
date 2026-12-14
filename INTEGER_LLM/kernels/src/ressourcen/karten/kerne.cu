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

// Zeilen je Fadengruppe des Sammelkerns.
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
MYL_GERAET myl_i64 silu_nach(int x, const myl_i16* lut, int laenge, int versatz, int ein_frac, int aus_frac);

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
    int a = 0;
    for (int i = 1; i < anzahl; i++) {
        if (auftraege[i].block0 <= block) {
            a = i;
        }
    }
    MylAuftrag t = auftraege[a];
    if (x_neu != 0) {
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
    for (int u = 0; u < je; u++) {
        const myl_i64 z = (myl_i64)(block - t.block0) * sammel_zeilen(art_voll, t.spalten) +
                          (myl_i64)(u * SAMMEL_Y + r) * je_warp + gi;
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
            } else {
                aus_schreiben(summe, z, (const myl_i8*)t.abstaende, (myl_i16*)t.aus);
            }
        }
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
// Zahl ist dieselbe wie bei einem Start je Token. Teilsummen (0x100) gibt es
// hier nicht.
MYL_KERN void myl_mv_stapel(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
                            const myl_u64* auss, int anzahl, int gesamt, int je_gruppe) {
    const int block = (int)blockIdx.x;
    if (block >= gesamt) {
        return;
    }
    int a = 0;
    for (int i = 1; i < anzahl; i++) {
        if (auftraege[i].block0 <= block) {
            a = i;
        }
    }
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
    int a = 0;
    for (int i = 1; i < anzahl; i++) {
        if (auftraege[i].block0 <= block) {
            a = i;
        }
    }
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
// 128 * sum w (jede Teilsumme bei hoechstens 4096 Spalten unter 2^27, in
// int64 zusammengesetzt); vier Bit je Gruppe, wo Schritt und Versatz fest
// sind: q * Schritt + (Summe der Eingaben) * Versatz, und q ist die Summe der
// `qx` der 16 Woerter (unter 2^27). Danach umskaliert und gekappt wie dort,
// ein Paar mit `silu_produkt` wie in `sammel_gruppe`. Voraussetzungen
// (prueft der Aufrufer): int8 mit durch vier teilbaren und hoechstens 4096
// Spalten, vier Bit mit ganzen Gruppen; keine Teilsummen.
#define MM_ZEILEN 64
#define MM_TOKEN 16
#define MM_WORTE 16
#define MM_FAEDEN 128

MYL_KERN void myl_mm_stapel(const MylAuftrag* auftraege, const myl_i32* listen, const myl_u64* xs,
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
    const bool paar = (t.art & 0x400) != 0;
    t.art &= 0xff;
    const MylAuftrag t2 = paar ? auftraege[a + 1] : t;
    const bool vier = t.art == 2;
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
    for (int k0 = 0; k0 < worte; k0 += MM_WORTE) {
        for (int q = f; q < MM_ZEILEN * MM_WORTE; q += MM_FAEDEN) {
            const int rr = q / MM_WORTE;
            const int kw = q % MM_WORTE;
            const myl_i64 z = zeile0 + rr;
            const int k = k0 + kw;
            const bool da = z < t.zeilen && k < worte;
            W0[rr][kw] = da ? mv_wort((const myl_u8*)t.w + z * bytes_zeile + 4 * k) : 0u;
            if (paar) {
                W1[rr][kw] = da ? mv_wort((const myl_u8*)t2.w + z * bytes_zeile + 4 * k) : 0u;
            }
        }
        for (int q = f; q < MM_TOKEN * MM_WORTE; q += MM_FAEDEN) {
            const int u = q / MM_WORTE;
            const int kw = q % MM_WORTE;
            const int k = k0 + kw;
            MylStapelX v;
            v.h0 = 0;
            v.t0 = 0;
            v.h1 = 0;
            v.t1 = 0;
            myl_i32 summe = 0;
            if (tok0 + u < n && k < worte) {
                const myl_i16* x = (const myl_i16*)xs[anfang + tok0 + u];
                myl_i32 x0[4];
                myl_i32 x1[4];
                if (vier) {
                    const int g = k / (GRUPPE / 8);
                    const int p = (k % (GRUPPE / 8)) * 4;
                    const int basis = g * GRUPPE + (p / 16) * 32 + (p % 16);
                    mv_x4(x, basis, x0);
                    mv_x4(x, basis + 16, x1);
                    zerlegen4(x1, &v.h1, &v.t1);
                    summe = x0[0] + x0[1] + x0[2] + x0[3] + x1[0] + x1[1] + x1[2] + x1[3];
                } else {
                    mv_x4(x, 4 * k, x0);
                }
                zerlegen4(x0, &v.h0, &v.t0);
            }
            X[u][kw] = v;
            XS[u][kw] = summe;
        }
        __syncthreads();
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
template <typename S>
MYL_GERAET bool rmsnorm_schnell(const myl_i16* xr, const S* sr, int xs_elem, const myl_i8* gr, const myl_u8* gsr,
                                const myl_i16* lut, myl_i16* ar, int n, int lut_laenge, int lut_ein, int lut_aus,
                                int inv_n, int eps, int aus_frac, myl_u64* hoch, myl_u64* tief, int* ablage) {
    const int f = (int)threadIdx.x;
    const int nb = (int)blockDim.x;
    if (n > RMS_JE * nb) {
        return false;
    }
    myl_i32 xv[RMS_JE];
    int sv[RMS_JE];
    int bezug = -2147483647;
    myl_u128 teil = 0;
    MYL_ABROLLEN
    for (int j = 0; j < RMS_JE; j++) {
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
    const myl_u128 summe = ((myl_u128)hoch[0] << 64) | (myl_u128)tief[0];
    const int b0 = ablage[0];
    __syncthreads();
    if (b0 > RMS_R0) {
        return false;
    }
    const myl_i128 akku = (myl_i128)(summe >> (2 * (RMS_R0 - b0)));
    if (akku == 0) {
        MYL_ABROLLEN
        for (int j = 0; j < RMS_JE; j++) {
            const int i = f + j * nb;
            if (i < n) {
                ar[i] = 0;
            }
        }
        return true;
    }
    myl_i128 m = (akku * (myl_i128)inv_n) >> 20;
    if (eps != 0) {
        m += ((myl_i128)eps << (2 * b0)) >> 40;
    }
    const myl_i128 groesst = (myl_i128)(lut_laenge - 1);
    int q = 0;
    while ((m >> q) > groesst) {
        q += 2;
    }
    myl_i128 idx = rr128(m, q);
    idx = idx > groesst ? groesst : (idx < 0 ? 0 : idx);
    const myl_i64 wert = (myl_i64)lut[(int)idx];
    const int basis = lut_aus + lut_ein / 2 + q / 2 - b0 - aus_frac;
    MYL_ABROLLEN
    for (int j = 0; j < RMS_JE; j++) {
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
    int q = 0;
    while ((m >> q) > groesst) {
        q += 2;
    }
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

// Ein Schritt der Faltung je Kanal (`faltung::kanal_schritt`): Fenster mit
// drei Werten je Kanal auf der Karte, Gewichte vier je Kanal.
// Ein Kanal der Faltung: rechnet den Ausgang und schiebt das Fenster.
MYL_GERAET myl_i16 faltung_kanal(int c, const myl_i8* gewicht, const myl_u8* w_schieb, const myl_u8* aus_fracs,
                                 const myl_i16* lut, myl_i16* fenster, const myl_i16* x, int ein_frac, int laenge,
                                 int versatz, int sig_ein, int sig_aus) {
    const myl_i8* w = gewicht + (myl_i64)c * 4;
    myl_i16* f = fenster + (myl_i64)c * 3;
    const myl_i64 akku = (myl_i64)w[0] * f[0] + (myl_i64)w[1] * f[1] + (myl_i64)w[2] * f[2] + (myl_i64)w[3] * x[c];
    const int x_frac = (int)w_schieb[c] + ein_frac;
    const myl_i16 y = klemmen16(silu_zerlegt_k(akku, x_frac, lut, laenge, versatz, sig_ein, sig_aus, (int)aus_fracs[c]));
    f[0] = f[1];
    f[1] = f[2];
    f[2] = x[c];
    return y;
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
MYL_KERN void myl_mischen(const myl_i16* ausgaben, const myl_i32* gewichte, const myl_i16* geteilt,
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
                    s += (myl_i64)qh[i] * (myl_i64)kh[(myl_i64)p * d + i];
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
// je Kopf, Abschnitt und Dimension ein int64.
MYL_KERN void myl_achtung_punkte(const myl_i16* q, const myl_i16* k, myl_i32* ablage, myl_i32* teile, int q_zeile,
                                 int gruppe, int d, int n, int kap, int mult, int punkt_schieb, int C) {
    __shared__ myl_i32 geteilt[KW_HOECHSTENS];
    const int h = (int)blockIdx.x;
    const int c = (int)blockIdx.y;
    const int abschnitte = (int)gridDim.y;
    const int f = (int)threadIdx.x;
    const myl_i16* qh = q + (myl_i64)h * q_zeile;
    const myl_i16* kh = k + (myl_i64)(h / gruppe) * kap * d;
    myl_i32* w = ablage + (myl_i64)h * kap;
    const int von = c * C;
    const int bis = von + C < n ? von + C : n;
    const int bahn = f % 32;
    const int warp = f / 32;
    const int warps = (int)blockDim.x / 32;
    myl_i32 m = -2147483647 - 1;
    for (int p0 = von; p0 < bis; p0 += warps) {
        const int p = p0 + warp;
        myl_i64 s = 0;
        if (p < bis) {
            for (int i = bahn; i < d; i += 32) {
                s += (myl_i64)qh[i] * (myl_i64)kh[(myl_i64)p * d + i];
            }
        }
        for (int weite = 16; weite > 0; weite /= 2) {
            s += myl_tausch(s, weite);
        }
        // Die volle Summe gilt in Bahn null (wie oben).
        if (bahn == 0 && p < bis) {
            const myl_i32 wert = abschneiden32((myl_i128)rr64(s * (myl_i64)mult, punkt_schieb));
            w[p] = wert;
            m = wert > m ? wert : m;
        }
    }
    m = groesstes32(m, geteilt);
    if (f == 0) {
        teile[(myl_i64)h * abschnitte + c] = m;
    }
}

MYL_KERN void myl_achtung_exp(myl_i32* ablage, myl_i32* teile, const myl_i16* lut, int n, int kap, int laenge,
                              int lut_schieb, int C) {
    __shared__ myl_i32 geteilt[KW_HOECHSTENS];
    const int h = (int)blockIdx.x;
    const int c = (int)blockIdx.y;
    const int abschnitte = (int)gridDim.y;
    const int koepfe = (int)gridDim.x;
    const int f = (int)threadIdx.x;
    myl_i32* w = ablage + (myl_i64)h * kap;
    myl_i32 m = -2147483647 - 1;
    for (int u = 0; u < abschnitte; u++) {
        const myl_i32 x = teile[(myl_i64)h * abschnitte + u];
        m = x > m ? x : m;
    }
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

MYL_KERN void myl_achtung_pv(const myl_i16* v, myl_i32* ablage, myl_i32* teile, int gruppe, int d, int n, int kap,
                             int frac, int C) {
    const int h = (int)blockIdx.x;
    const int c = (int)blockIdx.y;
    const int abschnitte = (int)gridDim.y;
    const int koepfe = (int)gridDim.x;
    const int f = (int)threadIdx.x;
    myl_i32* w = ablage + (myl_i64)h * kap;
    const myl_i16* vh = v + (myl_i64)(h / gruppe) * kap * d;
    myl_i32 s = 0;
    for (int u = 0; u < abschnitte; u++) {
        s = plus32(s, teile[(myl_i64)koepfe * abschnitte + (myl_i64)h * abschnitte + u]);
    }
    const myl_i32 eins = (myl_i32)1 << frac;
    const int von = c * C;
    const int bis = von + C < n ? von + C : n;
    for (int p = von + f; p < bis; p += (int)blockDim.x) {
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
    myl_i64* pv = (myl_i64*)(teile + 2 * (myl_i64)koepfe * abschnitte);
    for (int i = f; i < d; i += (int)blockDim.x) {
        myl_i64 a = 0;
        for (int p = von; p < bis; p++) {
            a += (myl_i64)w[p] * (myl_i64)vh[(myl_i64)p * d + i];
        }
        pv[((myl_i64)h * abschnitte + c) * d + i] = a;
    }
}

MYL_KERN void myl_achtung_summe(const myl_i32* teile, myl_i16* aus, int d, int abschnitte, int frac) {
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
    int q = 0;
    while ((m >> q) > groesst) {
        q += 2;
    }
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
// wd / 32), Fadengruppe 32 Spalten mal 16 Zeilengruppen; jeder Faden haelt
// seine (hoechstens 8) Zeilen zwischen beiden Durchgaengen in Registern, also
// wird der Zustand einmal gelesen und einmal geschrieben statt je zweimal.
// Dieselbe Rechnung wie `myl_zustand_schritt`; die Skala des Kopfes braucht
// alle Spalten und kommt deshalb in `myl_zustand_aus`. Ausgabe je Spalte die
// rohe Summe in 128 Bit (zwei Woerter, das untere zuerst).
#define ZS_SPALTEN 32
#define ZS_GRUPPEN 16
#define ZS_JE 8
// Ein Schritt auf den Zeilen eines Fadens, ohne Laden und Speichern: `st`
// haelt seine (hoechstens `ZS_JE`) Werte des Zustands davor und danach.
MYL_GERAET void zs_schritt(myl_i64* st, const myl_i16* q, const myl_i16* k, const myl_i16* v, const myl_i64* g,
                           const myl_i16* beta, myl_u64* akkus, int sd, int wd, int faecher, int zerfall,
                           int kv_schieb, int intern_wert, int wert_frac, int links) {
    __shared__ myl_u64 hoch[ZS_GRUPPEN][ZS_SPALTEN];
    __shared__ myl_u64 tief[ZS_GRUPPEN][ZS_SPALTEN];
    __shared__ myl_i32 delta[ZS_SPALTEN];
    const int h = (int)blockIdx.x;
    const int tx = (int)threadIdx.x;
    const int ty = (int)threadIdx.y;
    const int b = (int)blockIdx.y * ZS_SPALTEN + tx;
    const int s_kopf = h / faecher;
    const myl_i16* qh = q + (myl_i64)s_kopf * sd;
    const myl_i16* kh = k + (myl_i64)s_kopf * sd;
    const myl_i64 gh = g[h];
    myl_i64 sv[ZS_JE];
    myl_i128 kv = 0;
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = ty + ZS_GRUPPEN * j;
        sv[j] = 0;
        if (a < sd) {
            sv[j] = (myl_i64)rr128((myl_i128)st[j] * (myl_i128)gh, zerfall);
            kv += (myl_i128)sv[j] * (myl_i128)kh[a];
        }
    }
    hoch[ty][tx] = (myl_u64)((myl_u128)kv >> 64);
    tief[ty][tx] = (myl_u64)(myl_u128)kv;
    __syncthreads();
    if (ty == 0) {
        myl_u128 summe = 0;
        for (int t = 0; t < ZS_GRUPPEN; t++) {
            summe += ((myl_u128)hoch[t][tx] << 64) | (myl_u128)tief[t][tx];
        }
        const myl_i32 kv_mem = abschneiden32(rr128((myl_i128)summe, kv_schieb));
        const myl_i64 v_intern = umlauf_links((myl_i64)v[(myl_i64)h * wd + b], intern_wert);
        const myl_i64 roh = v_intern - (myl_i64)kv_mem;
        delta[tx] = abschneiden32(rr128((myl_i128)(roh * (myl_i64)beta[h]), wert_frac));
    }
    __syncthreads();
    const myl_i32 d = delta[tx];
    myl_i128 akku = 0;
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = ty + ZS_GRUPPEN * j;
        if (a < sd) {
            myl_i64 s = sv[j];
            if (kh[a] != 0) {
                s = umlauf_plus(s, umlauf_links((myl_i64)kh[a] * (myl_i64)d, links));
            }
            st[j] = s;
            akku += (myl_i128)s * (myl_i128)qh[a];
        }
    }
    __syncthreads();
    hoch[ty][tx] = (myl_u64)((myl_u128)akku >> 64);
    tief[ty][tx] = (myl_u64)(myl_u128)akku;
    __syncthreads();
    if (ty == 0) {
        myl_u128 summe = 0;
        for (int t = 0; t < ZS_GRUPPEN; t++) {
            summe += ((myl_u128)hoch[t][tx] << 64) | (myl_u128)tief[t][tx];
        }
        akkus[((myl_i64)h * wd + b) * 2] = (myl_u64)summe;
        akkus[((myl_i64)h * wd + b) * 2 + 1] = (myl_u64)(summe >> 64);
    }
    // Die gemeinsamen Felder gehoeren danach dem naechsten Schritt.
    __syncthreads();
}

// Die Zeilen eines Fadens aus dem Zustand des Kopfes laden und speichern.
MYL_GERAET void zs_laden(const myl_i64* werte, myl_i64* st, int sd, int wd) {
    const myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd;
    const int b = (int)blockIdx.y * ZS_SPALTEN + (int)threadIdx.x;
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.y + ZS_GRUPPEN * j;
        st[j] = a < sd ? S[(myl_i64)a * wd + b] : 0;
    }
}

MYL_GERAET void zs_speichern(myl_i64* werte, const myl_i64* st, int sd, int wd) {
    myl_i64* S = werte + (myl_i64)blockIdx.x * sd * wd;
    const int b = (int)blockIdx.y * ZS_SPALTEN + (int)threadIdx.x;
    MYL_ABROLLEN
    for (int j = 0; j < ZS_JE; j++) {
        const int a = (int)threadIdx.y + ZS_GRUPPEN * j;
        if (a < sd) {
            S[(myl_i64)a * wd + b] = st[j];
        }
    }
}

MYL_KERN void myl_zustand_spalten(myl_i64* werte, const myl_i16* q, const myl_i16* k, const myl_i16* v,
                                  const myl_i64* g, const myl_i16* beta, myl_u64* akkus, int sd, int wd,
                                  int faecher, int zerfall, int kv_schieb, int intern_wert, int wert_frac,
                                  int links) {
    myl_i64 st[ZS_JE];
    zs_laden(werte, st, sd, wd);
    zs_schritt(st, q, k, v, g, beta, akkus, sd, wd, faecher, zerfall, kv_schieb, intern_wert, wert_frac, links);
    zs_speichern(werte, st, sd, wd);
}

// ⚑ **Der Zustandsschritt fuer eine Folge von Token** (gebuendelter Vorlauf,
// 2026-12-14): je Token eine Zeile in `tafel` mit den Argumenten des
// Einzelstarts (derselbe Zustand `werte` in jeder). Jede Fadengruppe besitzt
// ihre Spalten ganz, also laedt sie ihren Teil des Zustands einmal, rechnet
// die Token der Reihe nach in Registern und speichert ihn einmal; dieselben
// Schritte wie `n` Einzelstarts.
MYL_KERN void MYL_GRENZEN(ZS_SPALTEN * ZS_GRUPPEN, 2) myl_zustand_spalten_folge(const myl_u64* tafel, int zeile, int n) {
    myl_i64 st[ZS_JE];
    myl_i64* werte = (myl_i64*)tafel[0];
    const int sd = (int)tafel[7];
    const int wd = (int)tafel[8];
    zs_laden(werte, st, sd, wd);
    for (int t = 0; t < n; t++) {
        const myl_u64* e = tafel + (myl_i64)t * zeile;
        zs_schritt(st, (const myl_i16*)e[1], (const myl_i16*)e[2], (const myl_i16*)e[3], (const myl_i64*)e[4],
                   (const myl_i16*)e[5], (myl_u64*)e[6], sd, wd, (int)e[9], (int)e[10], (int)e[11], (int)e[12],
                   (int)e[13], (int)e[14]);
    }
    zs_speichern(werte, st, sd, wd);
}

// ⚑ **Ausgang der Zustandsschicht je Kopf** (2026-12-13): aus den rohen
// Summen die Skala wie `ausgabe_skalieren` und die Rundung, dann die getorte
// Norm (`rmsnorm_kern` mit dieser Skala, eps) und das Tor `silu_produkt(z,
// normiert)`, alles in einem Start. Eine Fadengruppe je Kopf, Zweierpotenz
// Faeden, mindestens wd. skalen: z_frac, zwischen_frac, norm_aus_frac.
MYL_GERAET void myl_zustand_aus_rumpf(const myl_u64* akkus, const myl_i16* z, const myl_i8* gamma, const myl_u8* gs,
                              const myl_i16* rsqrt, const myl_i16* silu_lut, const myl_i32* skalen, myl_i16* aus,
                              myl_i32* fracs, int wd, int max_schieb, int rsqrt_laenge, int lut_ein, int lut_aus,
                              int inv_n, int eps, int silu_laenge, int silu_ein, int silu_versatz, int silu_aus) {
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
        const myl_i64 akt = silu_nach(dom, silu_lut, silu_laenge, silu_versatz, silu_ein, silu_aus);
        aus[(myl_i64)h * wd + f] = klemmen16(rescale64(akt * (myl_i64)normiert[f], silu_aus + skalen[1], skalen[2]));
    }
}

MYL_KERN void myl_zustand_aus(const myl_u64* akkus, const myl_i16* z, const myl_i8* gamma, const myl_u8* gs,
                              const myl_i16* rsqrt, const myl_i16* silu_lut, const myl_i32* skalen, myl_i16* aus,
                              myl_i32* fracs, int wd, int max_schieb, int rsqrt_laenge, int lut_ein, int lut_aus,
                              int inv_n, int eps, int silu_laenge, int silu_ein, int silu_versatz, int silu_aus) {
    myl_zustand_aus_rumpf(akkus, z, gamma, gs, rsqrt, silu_lut, skalen, aus, fracs, wd, max_schieb, rsqrt_laenge,
                          lut_ein, lut_aus, inv_n, eps, silu_laenge, silu_ein, silu_versatz, silu_aus);
}

// Je Token (`blockIdx.z`) eine Zeile von `zeile` Werten in `tafel`: die
// Argumente des Einzelstarts in ihrer Reihenfolge (gebuendelter Vorlauf).
MYL_KERN void myl_zustand_aus_z(const myl_u64* tafel, int zeile) {
    const myl_u64* e = tafel + (myl_i64)blockIdx.z * zeile;
    myl_zustand_aus_rumpf((const myl_u64*)e[0], (const myl_i16*)e[1], (const myl_i8*)e[2], (const myl_u8*)e[3],
                          (const myl_i16*)e[4], (const myl_i16*)e[5], (const myl_i32*)e[6], (myl_i16*)e[7],
                          (myl_i32*)e[8], (int)e[9], (int)e[10], (int)e[11], (int)e[12], (int)e[13], (int)e[14],
                          (int)e[15], (int)e[16], (int)e[17], (int)e[18], (int)e[19]);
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
                                      const myl_u8* exp_s, myl_i16* beta, myl_i64* g, const myl_i32* z) {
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
            gefaltet[f] = faltung_kanal(c0 + f, conv_w, conv_s, conv_af, sig_lut, fenster, qkv, qkv_frac, sig_laenge,
                                        sig_versatz, sig_ein, sig_aus);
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
            const myl_i16 y = faltung_kanal(2 * kb + i, conv_w, conv_s, conv_af, sig_lut, fenster, qkv, qkv_frac,
                                            sig_laenge, sig_versatz, sig_ein, sig_aus);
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
    myl_zustand_vorbereiten_rumpf(conv_w, conv_s, conv_af, sig_lut, fenster, qkv, q_xs, k_xs, eins, null_s, rsqrt, qn, kn, v_fin, vw, b_roh, a_roh, softplus_rest, zerfall_exp, dt_bias, dt_s, exp_a, exp_s, beta, g, z);
}

// ⚑ Fuer eine Folge von Token (gebuendelter Vorlauf): je Token eine Zeile in
// `tafel` mit den Argumenten des Einzelstarts, der Reihe nach in derselben
// Fadengruppe. Jede Gruppe schiebt nur die Fenster ihrer eigenen Kanaele
// (siehe oben), also sieht sie beim naechsten Token ihre eigenen Schritte.
MYL_KERN void myl_zustand_vorbereiten_folge(const myl_u64* tafel, int zeile, int n) {
    for (int t = 0; t < n; t++) {
        const myl_u64* e = tafel + (myl_i64)t * zeile;
        myl_zustand_vorbereiten_rumpf((const myl_i8*)e[0], (const myl_u8*)e[1], (const myl_u8*)e[2],
                                      (const myl_i16*)e[3], (myl_i16*)e[4], (const myl_i16*)e[5],
                                      (const myl_i32*)e[6], (const myl_i32*)e[7], (const myl_i8*)e[8],
                                      (const myl_u8*)e[9], (const myl_i16*)e[10], (myl_i16*)e[11], (myl_i16*)e[12],
                                      (const myl_u8*)e[13], (myl_i16*)e[14], (const myl_i16*)e[15],
                                      (const myl_i16*)e[16], (const myl_i32*)e[17], (const myl_i32*)e[18],
                                      (const myl_i16*)e[19], (const myl_u8*)e[20], (const myl_i16*)e[21],
                                      (const myl_u8*)e[22], (myl_i16*)e[23], (myl_i64*)e[24],
                                      (const myl_i32*)e[25]);
        __syncthreads();
    }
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

// ⚑ **Der Anteil einer Karte am Gemisch** (2026-12-13): die gewichtete Summe
// ihrer Experten in int64, ohne Runden, nach `ziel` und `ziel2` (die andere
// Karte). Die Plaetze dieser Karte sind teil, teil + teile, ...; ihre
// Ausgaben liegen dicht in `ausgaben` (je n Werte). Beide Anteile zusammen
// sind die Summe von `mische_experten` vor dem Runden.
MYL_KERN void myl_mischen_teil(const myl_i16* ausgaben, const myl_i32* gewichte, myl_i64* ziel, myl_i64* ziel2, int n,
                               int k, int teil, int teile) {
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
