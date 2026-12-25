// Der Nachbau als Programm: liest Faelle aus einer Datei, rechnet sie mit
// den Kerneln aus `kerne.cu` auf der CPU und schreibt die Ausgaben.
//
// Aufruf: nachbau <eingabe> <ausgabe>
//
// Je Fall, alle Zahlen little-endian:
//   int32 art (0 int8, 1 ternaer, 2 vier Bit), zeilen, spalten, stapel
//   art 0: int8 w[zeilen*spalten]
//   art 1: uint8 muster[zeilen*spalten/4], int16 betraege[zeilen*spalten/128]
//   art 2: uint8 codes[zeilen*spalten/2], uint8 gitter[zeilen*spalten/128*2]
//   int16 x[stapel*spalten], int8 abstaende[zeilen]
// Ausgabe je Fall: int16 aus[stapel*zeilen].
//
// art 3, der Kopf: das vierte Feld ist der Zusatz statt des Stapels;
//   int16 w[zeilen*spalten], int16 x[spalten], uint8 abstaende[zeilen].
//   Ausgabe: int32 aus[zeilen].
//
// art 4, 5, 6: wie 0, 1, 2, aber mit den Vektorkernen (`myl_mv8`, `myl_mv3`,
//   `myl_mv4`), je Eingabe ein Start.
//
// art 8, der Sammelkern: das zweite Feld ist die Zahl der Teilfaelle; es
//   folgen so viele Faelle der Arten 0, 1, 2 mit Stapel 1, alle zusammen in
//   einem Start von `myl_mv_sammel`. Ausgabe: alle Ausgaben hintereinander.
//
// art 10, Kerne des Kartenwegs: Felder Zahl der Starts, Zahl der Puffer;
//   je Puffer int64 Laenge und die Bytes; int32 Zahl der Adresseintraege und
//   je Eintrag int64 Puffer, Versatz, Zielpuffer, Zielversatz (dort steht dann
//   die Adresse des Zielpuffers plus Versatz); je Start int32 Kernnummer (Platz in
//   `Allgemein::ALLE`), Zahl der Adressen, Zahl der Zahlen, Gitter x, y,
//   Gruppe x, y, Gitter z, dann die Pufferindizes der Adressen und die Zahlen. Ausgabe:
//   alle Puffer nach dem letzten Start, hintereinander.
//
// art 9, der Zustandsschritt: Felder Koepfe, sd, wd; dann int32 faecher,
//   int32 Token, die neun Schiebungen und Masse wie beim Start aus Rust
//   (int32 zerfall, kv_schieb, intern_wert, wert_frac, links, max_schieb),
//   int64 Zustand[koepfe*sd*wd]; je Token int16 q[koepfe/faecher*sd],
//   k[ebenso], v[koepfe*wd], int64 g[koepfe], int16 beta[koepfe]. Ausgabe je
//   Token int16 aus[koepfe*wd] und int32 fracs[koepfe], am Ende der Zustand.

#include <cstdint>
#include <cstdio>
#include <vector>

#include "nachbau.hpp"
#include "kerne.cu"

template <class T>
static bool lesen(FILE* f, std::vector<T>& v, size_t n) {
    v.resize(n);
    return n == 0 || fread(v.data(), sizeof(T), n, f) == n;
}

int main(int argc, char** argv) {
    if (argc != 3) {
        fprintf(stderr, "Aufruf: nachbau <eingabe> <ausgabe>\n");
        return 2;
    }
    FILE* ein = fopen(argv[1], "rb");
    FILE* aus = fopen(argv[2], "wb");
    if (!ein || !aus) {
        fprintf(stderr, "Dateien nicht zu oeffnen\n");
        return 2;
    }
    for (;;) {
        int32_t kopf[4];
        if (fread(kopf, sizeof(int32_t), 4, ein) != 4) {
            break;
        }
        const int art = kopf[0], zeilen = kopf[1], spalten = kopf[2], stapel = kopf[3];
        if (art == 10) {
            const int schritte = zeilen, anzahl = spalten;
            (void)stapel;
            std::vector<std::vector<myl_u64>> puffer((size_t)anzahl);
            std::vector<size_t> laengen((size_t)anzahl);
            std::vector<void*> alle((size_t)anzahl);
            for (int i = 0; i < anzahl; i++) {
                int64_t n = 0;
                if (fread(&n, sizeof(int64_t), 1, ein) != 1) {
                    fprintf(stderr, "Puffer unvollstaendig\n");
                    return 1;
                }
                laengen[i] = (size_t)n;
                puffer[i].assign(((size_t)n + 7) / 8 + 1, 0);
                if (n > 0 && fread(puffer[i].data(), 1, (size_t)n, ein) != (size_t)n) {
                    fprintf(stderr, "Puffer unvollstaendig\n");
                    return 1;
                }
                alle[i] = puffer[i].data();
            }
            int32_t eintraege = 0;
            if (fread(&eintraege, sizeof(int32_t), 1, ein) != 1) {
                fprintf(stderr, "Adresseintraege fehlen\n");
                return 1;
            }
            for (int e = 0; e < eintraege; e++) {
                int64_t ae[4];
                if (fread(ae, sizeof(int64_t), 4, ein) != 4) {
                    fprintf(stderr, "Adresseintrag unvollstaendig\n");
                    return 1;
                }
                const myl_u64 adresse = (myl_u64)(uintptr_t)alle[ae[2]] + (myl_u64)ae[3];
                __builtin_memcpy((char*)alle[ae[0]] + ae[1], &adresse, 8);
            }
            for (int st = 0; st < schritte; st++) {
                int32_t kopf2[8];
                if (fread(kopf2, sizeof(int32_t), 8, ein) != 8) {
                    fprintf(stderr, "Schritt unvollstaendig\n");
                    return 1;
                }
                const int kern = kopf2[0], na = kopf2[1], nz = kopf2[2];
                std::vector<int32_t> idx((size_t)na), z((size_t)nz);
                if ((na > 0 && fread(idx.data(), sizeof(int32_t), (size_t)na, ein) != (size_t)na) ||
                    (nz > 0 && fread(z.data(), sizeof(int32_t), (size_t)nz, ein) != (size_t)nz)) {
                    fprintf(stderr, "Schritt unvollstaendig\n");
                    return 1;
                }
                std::vector<void*> p((size_t)na);
                for (int i = 0; i < na; i++) {
                    p[i] = alle[idx[i]];
                }
                MylDrei raster{(unsigned)kopf2[3], (unsigned)kopf2[4], (unsigned)kopf2[7]};
                MylDrei gruppe{(unsigned)kopf2[5], (unsigned)kopf2[6], 1};
                bool bekannt = true;
                myl_starten(raster, gruppe, [&] {
                switch (kern) {
                case 1:
                    myl_rmsnorm((const myl_i16*)p[0], (const myl_i32*)p[1], (const myl_i8*)p[2], (const myl_u8*)p[3],
                                (const myl_i16*)p[4], (myl_i16*)p[5], z[0], z[1], z[2], z[3], z[4], z[5], z[6],
                                z[7], z[8], z[9], z[10], z[11]);
                    break;
                case 2:
                    myl_residual((const myl_i16*)p[0], (const myl_u8*)p[1], (const myl_u8*)p[2],
                                 (const myl_i16*)p[3], (const myl_u8*)p[4], (myl_i16*)p[5], z[0]);
                    break;
                case 3:
                    myl_silu_produkt((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i32*)p[2],
                                     (const myl_i16*)p[3], (myl_i16*)p[4], z[0], z[1], z[2], z[3], z[4], z[5]);
                    break;
                case 4:
                    myl_tor((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2], (myl_i16*)p[3], z[0],
                            z[1], z[2], z[3], z[4], z[5], z[6], z[7]);
                    break;
                case 5:
                    myl_faltung((const myl_i8*)p[0], (const myl_u8*)p[1], (const myl_u8*)p[2], (const myl_i16*)p[3],
                                (myl_i16*)p[4], (const myl_i16*)p[5], (myl_i16*)p[6], z[0], z[1], z[2], z[3], z[4],
                                z[5]);
                    break;
                case 6:
                    myl_zustand_vor((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                    (const myl_i32*)p[3], (const myl_i32*)p[4], (const myl_i16*)p[5],
                                    (const myl_u8*)p[6], (const myl_i16*)p[7], (const myl_u8*)p[8], (myl_i16*)p[9],
                                    (myl_i64*)p[10], z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7], z[8], z[9],
                                    z[10], z[11], z[12], z[13]);
                    break;
                case 7:
                    myl_umskalieren((const myl_i16*)p[0], (const myl_u8*)p[1], (myl_i16*)p[2], z[0], z[1], z[2], z[3],
                                    z[4]);
                    break;
                case 8:
                    myl_router((const myl_i16*)p[0], (const myl_i16*)p[1], (myl_i32*)p[2], (myl_i32*)p[3],
                               (const MylAuftrag*)p[4], (MylAuftrag*)p[5], (MylAuftrag*)p[6], z[0], z[1], z[2], z[3],
                               z[4], z[5], z[6], z[7]);
                    break;
                case 9:
                    myl_mischen((const myl_i16*)p[0], (const myl_i32*)p[1], (const myl_i16*)p[2],
                                (const myl_i16*)p[3], (const myl_i16*)p[4], (myl_i16*)p[5], z[0], z[1], z[2], z[3],
                                z[4], z[5], z[6], z[7], z[8]);
                    break;
                case 10:
                    myl_rope((myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2], z[0], z[1], z[2], z[3],
                             z[4]);
                    break;
                case 11:
                    myl_kopieren((const myl_i16*)p[0], (myl_i16*)p[1], z[0], z[1], z[2], z[3]);
                    break;
                case 12:
                    myl_aufmerksamkeit((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                       (const myl_i16*)p[3], (myl_i32*)p[4], (myl_i16*)p[5], z[0], z[1], z[2], z[3],
                                       z[4], z[5], z[6], z[7], z[8], z[9]);
                    break;
                case 13:
                    myl_residual_norm((const myl_i16*)p[0], (const myl_u8*)p[1], (const myl_u8*)p[2],
                                      (const myl_i16*)p[3], (const myl_i32*)p[4], (const myl_i16*)p[5],
                                      (const myl_i16*)p[6], (const myl_i16*)p[7], (const myl_u8*)p[8],
                                      (myl_i16*)p[9], (const myl_i8*)p[10], (const myl_u8*)p[11],
                                      (const myl_i16*)p[12], (myl_i16*)p[13], (unsigned int*)p[14],
                                      (myl_u64*)p[15], (const myl_i8*)p[16], z[0], z[1], z[2], z[3], z[4], z[5],
                                      z[6], z[7], z[8], z[9], z[10], z[11], z[12], z[13], z[14], z[15], z[16]);
                    break;
                case 14:
                    myl_zustand_spalten((myl_i64*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                        (const myl_i16*)p[3], (const myl_i64*)p[4], (const myl_i16*)p[5],
                                        (myl_u64*)p[6], z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7]);
                    break;
                case 15:
                    myl_zustand_aus((const myl_u64*)p[0], (const myl_i16*)p[1], (const myl_i8*)p[2],
                                    (const myl_u8*)p[3], (const myl_i16*)p[4], (const myl_i16*)p[5],
                                    (const myl_i32*)p[6], (myl_i16*)p[7], (myl_i32*)p[8], z[0], z[1], z[2], z[3],
                                    z[4], z[5], z[6], z[7], z[8], z[9], z[10]);
                    break;
                case 16:
                    myl_zustand_vorbereiten(
                        (const myl_i8*)p[0], (const myl_u8*)p[1], (const myl_u8*)p[2], (const myl_i16*)p[3],
                        (myl_i16*)p[4], (const myl_i16*)p[5], (const myl_i32*)p[6], (const myl_i32*)p[7],
                        (const myl_i8*)p[8], (const myl_u8*)p[9], (const myl_i16*)p[10], (myl_i16*)p[11],
                        (myl_i16*)p[12], (const myl_u8*)p[13], (myl_i16*)p[14], (const myl_i16*)p[15],
                        (const myl_i16*)p[16], (const myl_i32*)p[17], (const myl_i32*)p[18], (const myl_i16*)p[19],
                        (const myl_u8*)p[20], (const myl_i16*)p[21], (const myl_u8*)p[22], (myl_i16*)p[23],
                        (myl_i64*)p[24], (const myl_i32*)p[25]);
                    break;
                case 17:
                    myl_achtung_vorbereiten((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                            (const myl_i8*)p[3], (const myl_u8*)p[4], (const myl_i8*)p[5],
                                            (const myl_u8*)p[6], (const myl_i16*)p[7], (const myl_i16*)p[8],
                                            (const myl_i16*)p[9], (myl_i16*)p[10], (myl_i16*)p[11], (myl_i16*)p[12],
                                            (myl_i16*)p[13], z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7], z[8],
                                            z[9], z[10], z[11], z[12], z[13], z[14], z[15]);
                    break;
                case 18:
                    myl_mischen_teil((const myl_i16*)p[0], (const myl_i32*)p[1], (myl_i64*)p[2], (myl_i64*)p[3],
                                     z[0], z[1], z[2], z[3]);
                    break;
                case 19:
                    myl_mv_sammel((const MylAuftrag*)p[0], z[0], z[1]);
                    break;
                case 20:
                    myl_kopf12((const myl_u8*)p[0], (const myl_u8*)p[1], (const myl_i16*)p[2], (const myl_u8*)p[3],
                               (myl_i32*)p[4], z[0], z[1], z[2]);
                    break;
                case 21:
                    myl_mv_stapel((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2],
                                  (const myl_u64*)p[3], z[0], z[1], z[2]);
                    break;
                case 22:
                    myl_mm_stapel((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2],
                                  (const myl_u64*)p[3], z[0], z[1]);
                    break;
                case 23:
                    myl_rmsnorm_z((const myl_u64*)p[0], z[0]);
                    break;
                case 24:
                    myl_silu_produkt_z((const myl_u64*)p[0], z[0]);
                    break;
                case 25:
                    myl_tor_z((const myl_u64*)p[0], z[0]);
                    break;
                case 26:
                    myl_umskalieren_z((const myl_u64*)p[0], z[0]);
                    break;
                case 27:
                    myl_router_z((const myl_u64*)p[0], z[0]);
                    break;
                case 28:
                    myl_aufmerksamkeit_z((const myl_u64*)p[0], z[0]);
                    break;
                case 29:
                    myl_residual_norm_z((const myl_u64*)p[0], z[0]);
                    break;
                case 30:
                    myl_zustand_aus_z((const myl_u64*)p[0], z[0]);
                    break;
                case 31:
                    myl_achtung_vorbereiten_z((const myl_u64*)p[0], z[0]);
                    break;
                case 32:
                    myl_zustand_spalten_folge((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 33:
                    myl_zustand_vorbereiten_folge((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 34:
                    myl_achtung_punkte((const myl_i16*)p[0], (const myl_i16*)p[1], (myl_i32*)p[2], (myl_i32*)p[3], z[0],
                                       z[1], z[2], z[3], z[4], z[5], z[6], z[7], z[8]);
                    break;
                case 35:
                    myl_achtung_exp((myl_i32*)p[0], (myl_i32*)p[1], (const myl_i16*)p[2], z[0], z[1], z[2], z[3], z[4],
                                    z[5]);
                    break;
                case 36:
                    myl_achtung_pv((const myl_i16*)p[0], (myl_i32*)p[1], (myl_i32*)p[2], z[0], z[1], z[2], z[3], z[4],
                                   z[5], z[6]);
                    break;
                case 37:
                    myl_achtung_summe((const myl_i32*)p[0], (myl_i16*)p[1], z[0], z[1], z[2]);
                    break;
                case 38:
                    myl_achtung_punkte_z((const myl_u64*)p[0], z[0]);
                    break;
                case 39:
                    myl_achtung_exp_z((const myl_u64*)p[0], z[0]);
                    break;
                case 40:
                    myl_achtung_pv_z((const myl_u64*)p[0], z[0]);
                    break;
                case 41:
                    myl_achtung_summe_z((const myl_u64*)p[0], z[0]);
                    break;
                case 42:
                    myl_mm_stapel8((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                   z[0], z[1]);
                    break;
                case 43:
                    myl_mm_stapel4((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                   z[0], z[1]);
                    break;
                case 44:
                    myl_mm_stapel4p((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                    z[0], z[1]);
                    break;
                case 45:
                    myl_kachel_punkte((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3], z[4], z[5], z[6]);
                    break;
                case 46:
                    myl_kachel_exp((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3]);
                    break;
                case 47:
                    myl_kachel_pv((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3], z[4]);
                    break;
                case 48:
                    myl_kachel_summe((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 49:
                    myl_kachel_pv4((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3], z[4]);
                    break;
                case 50:
                    myl_mma_probe((const myl_i8*)p[0], (const myl_i8*)p[1], (myl_i32*)p[2], z[0], z[1], z[2], z[3]);
                    break;
                case 51:
                    myl_tc_punkte((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3], z[4], z[5], z[6]);
                    break;
                case 52:
                    myl_kachel_norm((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3]);
                    break;
                case 53:
                    myl_tc_pv((const myl_u64*)p[0], (const myl_i16*)p[1], z[0], z[1], z[2], z[3]);
                    break;
                case 54:
                    myl_tc_mm8((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                               z[0], z[1]);
                    break;
                case 55:
                    myl_tc_mm4((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                               z[0], z[1]);
                    break;
                case 56:
                    myl_tc_mm4p((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                z[0], z[1]);
                    break;
                case 57:
                    myl_tc_q((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 58:
                    myl_tc_x((const myl_u64*)p[0], (unsigned int*)p[1], z[0], z[1]);
                    break;
                case 59:
                    myl_fenster_nachziehen((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 60:
                    myl_strom_silu((const myl_i16*)p[0], (const myl_i16*)p[1], (myl_i16*)p[2], z[0], z[1], z[2], z[3],
                                   z[4], z[5], z[6]);
                    break;
                case 61:
                    myl_strom_tor((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2], (myl_i16*)p[3],
                                  z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7], z[8]);
                    break;
                case 62:
                    myl_strom_einspeisen((const myl_i16*)p[0], (const myl_u8*)p[1], (const myl_i16*)p[2],
                                         (const myl_i16*)p[3], (const myl_u8*)p[4], (const myl_u8*)p[5],
                                         (const myl_i16*)p[6], (myl_i16*)p[7], z[0], z[1], z[2], z[3], z[4], z[5],
                                         z[6]);
                    break;
                case 63:
                    myl_zustand_aus_sig((const myl_u64*)p[0], (const myl_i16*)p[1], (const myl_i8*)p[2],
                                        (const myl_u8*)p[3], (const myl_i16*)p[4], (const myl_i16*)p[5],
                                        (const myl_i32*)p[6], (myl_i16*)p[7], (myl_i32*)p[8], z[0], z[1], z[2], z[3],
                                        z[4], z[5], z[6], z[7], z[8], z[9], z[10]);
                    break;
                case 64:
                    myl_index_vorbereiten((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i8*)p[2],
                                          (const myl_u8*)p[3], (const myl_i8*)p[4], (const myl_u8*)p[5],
                                          (const myl_i16*)p[6], (const myl_i16*)p[7], (const myl_i16*)p[8],
                                          (myl_i16*)p[9], (myl_i16*)p[10], (myl_i16*)p[11], (const myl_i32*)p[12],
                                          z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7], z[8], z[9], z[10], z[11],
                                          z[12], z[13]);
                    break;
                case 65:
                    myl_index_wertung((const myl_i16*)p[0], (const myl_i16*)p[1], (myl_i64*)p[2], (const myl_i32*)p[3],
                                      z[0], z[1], z[2], z[3]);
                    break;
                case 66:
                    myl_index_waehlen((const myl_i64*)p[0], (myl_i32*)p[1], (const myl_i32*)p[2], z[0], z[1]);
                    break;
                case 67:
                    myl_index_sammeln((const myl_i32*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2], (myl_i16*)p[3],
                                      (myl_i16*)p[4], (const myl_i32*)p[5], z[0], z[1], z[2], z[3], z[4], z[5]);
                    break;
                case 68:
                    myl_aufmerksamkeit_wahl((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                            (const myl_i16*)p[3], (const myl_i16*)p[4], (const myl_i16*)p[5],
                                            (myl_i32*)p[6], (myl_i16*)p[7], (const myl_i32*)p[8], z[0], z[1], z[2],
                                            z[3], z[4], z[5], z[6], z[7], z[8], z[9], z[10], z[11]);
                    break;
                case 69:
                    myl_mischen_teil_z((const myl_u64*)p[0], z[0]);
                    break;
                case 70:
                    myl_strom_silu_z((const myl_u64*)p[0], z[0]);
                    break;
                case 71:
                    myl_strom_tor_z((const myl_u64*)p[0], z[0]);
                    break;
                case 72:
                    myl_strom_einspeisen_z((const myl_u64*)p[0], z[0]);
                    break;
                case 73:
                    myl_mischen_z((const myl_u64*)p[0], z[0]);
                    break;
                case 74:
                    myl_zustand_aus_sig_z((const myl_u64*)p[0], z[0]);
                    break;
                case 75:
                    myl_achtung_punkte_w((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i32*)p[2],
                                         (myl_i32*)p[3], (myl_i32*)p[4], (const myl_i32*)p[5], z[0], z[1], z[2], z[3],
                                         z[4], z[5], z[6], z[7], z[8], z[9]);
                    break;
                case 76:
                    myl_achtung_exp_w((myl_i32*)p[0], (myl_i32*)p[1], (const myl_i16*)p[2], (const myl_i32*)p[3], z[0],
                                      z[1], z[2], z[3], z[4], z[5], z[6]);
                    break;
                case 77:
                    myl_achtung_pv_w((const myl_i16*)p[0], (const myl_i32*)p[1], (myl_i32*)p[2], (myl_i32*)p[3],
                                     (const myl_i32*)p[4], z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7]);
                    break;
                case 78:
                    myl_achtung_summe_w((const myl_i32*)p[0], (myl_i16*)p[1], (const myl_i32*)p[2], z[0], z[1], z[2],
                                        z[3], z[4]);
                    break;
                case 79:
                    myl_ngramm_tor((const myl_i16*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                   (const myl_i16*)p[3], (myl_i16*)p[4], z[0], z[1], z[2], z[3], z[4], z[5], z[6]);
                    break;
                case 80:
                    myl_ngramm_faltung((const myl_i16*)p[0], (const myl_i8*)p[1], (const myl_u8*)p[2], (myl_i16*)p[3],
                                       (const myl_i16*)p[4], (const myl_u8*)p[5], (const myl_i16*)p[6],
                                       (const myl_u8*)p[7], (const myl_i16*)p[8], (myl_i16*)p[9], z[0], z[1], z[2],
                                       z[3], z[4], z[5], z[6], z[7], z[8], z[9]);
                    break;
                case 81:
                    myl_index_vorbereiten_stueck((const myl_u64*)p[0], z[0]);
                    break;
                case 82:
                    myl_index_ring_stueck((const myl_u64*)p[0], z[0]);
                    break;
                case 83:
                    myl_index_wertung_z((const myl_u64*)p[0], z[0]);
                    break;
                case 84:
                    myl_index_waehlen_z((const myl_u64*)p[0], z[0]);
                    break;
                case 85:
                    myl_achtung_punkte_w_z((const myl_u64*)p[0], z[0]);
                    break;
                case 86:
                    myl_achtung_exp_w_z((const myl_u64*)p[0], z[0]);
                    break;
                case 87:
                    myl_achtung_pv_w_z((const myl_u64*)p[0], z[0]);
                    break;
                case 88:
                    myl_achtung_summe_w_z((const myl_u64*)p[0], z[0]);
                    break;
                case 89:
                    myl_ngramm_tor_z((const myl_u64*)p[0], z[0]);
                    break;
                case 90:
                    myl_ngramm_faltung_folge((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 91:
                    myl_index_wertung_tc((const myl_u64*)p[0], z[0], z[1]);
                    break;
                case 102:
                    myl_tc_mm8k((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                z[0], z[1]);
                    break;
                case 103:
                    myl_tc_mm4k((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                z[0], z[1]);
                    break;
                case 104:
                    myl_tc_mm4pk((const MylAuftrag*)p[0], (const myl_i32*)p[1], (const myl_u64*)p[2], (const myl_u64*)p[3],
                                 z[0], z[1]);
                    break;
                case 105:
                    myl_zustand_spalten_schmal((myl_i64*)p[0], (const myl_i16*)p[1], (const myl_i16*)p[2],
                                               (const myl_i16*)p[3], (const myl_i64*)p[4], (const myl_i16*)p[5],
                                               (myl_u64*)p[6], z[0], z[1], z[2], z[3], z[4], z[5], z[6], z[7]);
                    break;
                case 106:
                    myl_teilsummen_aus((const myl_i64*)p[0], (const myl_i64*)p[1], (const myl_i8*)p[2],
                                       (const myl_i16*)p[3], (const myl_i16*)p[4], (myl_i16*)p[5], z[0], z[1], z[2],
                                       z[3], z[4], z[5], z[6], z[7], z[8]);
                    break;
                default:
                    bekannt = false;
                }
                });
                if (!bekannt) {
                    fprintf(stderr, "unbekannter Kern %d\n", kern);
                    return 1;
                }
            }
            for (int i = 0; i < anzahl; i++) {
                fwrite(puffer[i].data(), 1, laengen[i], aus);
            }
            continue;
        }
        if (art == 9) {
            const int koepfe = zeilen, sd = spalten, wd = stapel;
            int32_t p[8];
            if (fread(p, sizeof(int32_t), 8, ein) != 8) {
                fprintf(stderr, "Zustandsfall unvollstaendig\n");
                return 1;
            }
            const int faecher = p[0], token = p[1];
            std::vector<myl_i64> werte;
            if (!lesen(ein, werte, (size_t)koepfe * sd * wd)) {
                fprintf(stderr, "Zustand unvollstaendig\n");
                return 1;
            }
            for (int t = 0; t < token; t++) {
                std::vector<myl_i16> q, k, v, beta, a((size_t)koepfe * wd);
                std::vector<myl_i64> g;
                std::vector<myl_i32> fr((size_t)koepfe);
                const size_t n = (size_t)(koepfe / faecher) * sd;
                if (!lesen(ein, q, n) || !lesen(ein, k, n) || !lesen(ein, v, (size_t)koepfe * wd) ||
                    !lesen(ein, g, (size_t)koepfe) || !lesen(ein, beta, (size_t)koepfe)) {
                    fprintf(stderr, "Token unvollstaendig\n");
                    return 1;
                }
                MylDrei raster{(unsigned)koepfe, 1, 1};
                MylDrei gruppe{(unsigned)wd, 1, 1};
                myl_starten(raster, gruppe, [&] {
                    myl_zustand_schritt(werte.data(), q.data(), k.data(), v.data(), g.data(), beta.data(), a.data(),
                                        fr.data(), sd, wd, faecher, p[2], p[3], p[4], p[5], p[6], p[7]);
                });
                fwrite(a.data(), sizeof(myl_i16), a.size(), aus);
                fwrite(fr.data(), sizeof(myl_i32), fr.size(), aus);
            }
            fwrite(werte.data(), sizeof(myl_i64), werte.size(), aus);
            continue;
        }
        if (art == 8) {
            const int anzahl = zeilen;
            std::vector<std::vector<myl_u8>> w(anzahl), hilf(anzahl), ab(anzahl);
            std::vector<std::vector<myl_i16>> xs(anzahl), aus_t(anzahl);
            std::vector<MylAuftrag> tabelle(anzahl);
            int block0 = 0;
            for (int i = 0; i < anzahl; i++) {
                int32_t t[4];
                if (fread(t, sizeof(int32_t), 4, ein) != 4 || t[3] != 1) {
                    fprintf(stderr, "Teilfall unvollstaendig\n");
                    return 1;
                }
                const int ta = t[0], tz = t[1], ts = t[2];
                bool g = ta == 0   ? lesen(ein, w[i], (size_t)tz * ts)
                         : ta == 1 ? lesen(ein, w[i], (size_t)tz * ts / 4) &&
                                         lesen(ein, hilf[i], (size_t)tz * (ts / GRUPPE) * 2)
                                   : lesen(ein, w[i], (size_t)tz * ts / 2) &&
                                         lesen(ein, hilf[i], (size_t)tz * (ts / GRUPPE) * 2);
                g = g && lesen(ein, xs[i], (size_t)ts) && lesen(ein, ab[i], (size_t)tz);
                if (!g) {
                    fprintf(stderr, "Teilfall unvollstaendig\n");
                    return 1;
                }
                aus_t[i].resize((size_t)tz);
                tabelle[i] = MylAuftrag{(myl_u64)(uintptr_t)w[i].data(), (myl_u64)(uintptr_t)hilf[i].data(),
                                        (myl_u64)(uintptr_t)xs[i].data(), (myl_u64)(uintptr_t)ab[i].data(),
                                        (myl_u64)(uintptr_t)aus_t[i].data(), tz, ts, ta, block0};
                block0 += (tz + sammel_zeilen(ta, ts) - 1) / sammel_zeilen(ta, ts);
            }
            MylDrei raster{(unsigned)block0, 1, 1};
            MylDrei gruppe{MV_BAHNEN, SAMMEL_Y, 1};
            myl_starten(raster, gruppe, [&] { myl_mv_sammel(tabelle.data(), anzahl, block0); });
            for (int i = 0; i < anzahl; i++) {
                fwrite(aus_t[i].data(), sizeof(myl_i16), aus_t[i].size(), aus);
            }
            continue;
        }
        if (art == 3) {
            std::vector<myl_i16> kw, kx;
            std::vector<myl_u8> ka;
            std::vector<myl_i32> logits((size_t)zeilen);
            if (!lesen(ein, kw, (size_t)zeilen * spalten) || !lesen(ein, kx, (size_t)spalten) ||
                !lesen(ein, ka, (size_t)zeilen)) {
                fprintf(stderr, "Kopf unvollstaendig\n");
                return 1;
            }
            MylDrei raster{(unsigned)((zeilen + KOPF_ZEILEN - 1) / KOPF_ZEILEN), 1, 1};
            MylDrei gruppe{KOPF_BAHNEN, KOPF_ZEILEN, 1};
            myl_starten(raster, gruppe, [&] {
                myl_kopf(kw.data(), kx.data(), ka.data(), logits.data(), zeilen, spalten, stapel);
            });
            fwrite(logits.data(), sizeof(myl_i32), logits.size(), aus);
            continue;
        }
        std::vector<myl_i8> w;
        std::vector<myl_u8> muster, codes, gitter;
        std::vector<myl_i16> betraege, x, ergebnis((size_t)stapel * zeilen);
        std::vector<myl_i8> abstaende;
        const bool vektor = art >= 4;
        const int grundart = vektor ? art - 4 : art;
        bool gut = grundart == 0   ? lesen(ein, w, (size_t)zeilen * spalten)
                   : grundart == 1 ? lesen(ein, muster, (size_t)zeilen * spalten / 4) &&
                                    lesen(ein, betraege, (size_t)zeilen * (spalten / GRUPPE))
                              : lesen(ein, codes, (size_t)zeilen * spalten / 2) &&
                                    lesen(ein, gitter, (size_t)zeilen * (spalten / GRUPPE) * 2);
        gut = gut && lesen(ein, x, (size_t)stapel * spalten) && lesen(ein, abstaende, (size_t)zeilen);
        if (!gut) {
            fprintf(stderr, "Fall unvollstaendig\n");
            return 1;
        }
        MylDrei raster{(unsigned)((zeilen + KACHEL_ZEILEN - 1) / KACHEL_ZEILEN),
                       (unsigned)((stapel + KACHEL_EINGABEN - 1) / KACHEL_EINGABEN), 1};
        MylDrei gruppe{FAEDEN_X, FAEDEN_Y, 1};
        if (vektor) {
            MylDrei mraster{(unsigned)((zeilen + MV_ZEILEN - 1) / MV_ZEILEN), 1, 1};
            MylDrei mgruppe{MV_BAHNEN, MV_GRUPPE_Y, 1};
            for (int b = 0; b < stapel; b++) {
                const myl_i16* xb = x.data() + (size_t)b * spalten;
                myl_i16* ob = ergebnis.data() + (size_t)b * zeilen;
                myl_starten(mraster, mgruppe, [&] {
                    if (grundart == 0) {
                        myl_mv8(w.data(), xb, abstaende.data(), ob, zeilen, spalten, 1);
                    } else if (grundart == 1) {
                        myl_mv3(muster.data(), betraege.data(), xb, abstaende.data(), ob, zeilen, spalten, 1);
                    } else {
                        myl_mv4(codes.data(), gitter.data(), xb, abstaende.data(), ob, zeilen, spalten, 1);
                    }
                });
            }
        } else if (art == 0) {
            myl_starten(raster, gruppe, [&] {
                myl_w8a16(w.data(), x.data(), abstaende.data(), ergebnis.data(), zeilen, spalten, stapel);
            });
        } else if (art == 1) {
            myl_starten(raster, gruppe, [&] {
                myl_ternaer(muster.data(), betraege.data(), x.data(), abstaende.data(), ergebnis.data(), zeilen,
                            spalten, stapel);
            });
        } else {
            myl_starten(raster, gruppe, [&] {
                myl_vierbit(codes.data(), gitter.data(), x.data(), abstaende.data(), ergebnis.data(), zeilen,
                            spalten, stapel);
            });
        }
        fwrite(ergebnis.data(), sizeof(myl_i16), ergebnis.size(), aus);
    }
    fclose(aus);
    fclose(ein);
    return 0;
}
