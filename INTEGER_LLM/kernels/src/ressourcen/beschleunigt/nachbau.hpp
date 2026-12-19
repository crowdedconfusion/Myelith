// Huelle, mit der `kerne.cu` als gewoehnliches C++ auf der CPU laeuft.
//
// Wozu: Die Kernel lassen sich so ohne Grafikkarte gegen die CPU-Kerne
// pruefen, Bit fuer Bit, mit derselben Quelle, die NVRTC und hiprtc
// uebersetzen. Geprueft wird damit alles, was im Kernel steht: Indizes,
// Kachelraender, Entpacken, Runden, Klemmen, das Zusammenspiel ueber den
// gemeinsamen Speicher.
//
// Wie: Jede Fadengruppe laeuft fuer sich, ihre Faeden als echte Threads.
// `__shared__` wird `static`: Eine statische lokale Variable teilen alle
// Threads, und weil die Gruppen nacheinander laufen, sieht jede Gruppe
// genau ihren gemeinsamen Speicher. `__syncthreads` ist eine Schranke ueber
// alle Faeden der Gruppe.
//
// Nicht geprueft: was der Uebersetzer der Karte anders macht. Dafuer gibt
// es die Selbstpruefung auf der Karte selbst.

#include <barrier>
#include <thread>
#include <vector>

struct MylDrei {
    unsigned int x, y, z;
};

static thread_local MylDrei threadIdx;
static MylDrei blockIdx;
static MylDrei blockDim;
static MylDrei gridDim;
static std::barrier<>* myl_schranke = nullptr;

#define __global__
#define __device__
#define __shared__ static
#define __syncthreads() myl_schranke->arrive_and_wait()
#define MYL_KERN
#define MYL_GERAET static inline

// Tausch im Warp (`__shfl_xor_sync`): jeder Faden legt seinen Wert ab, nach
// der Schranke liest er den des Fadens `id ^ maske`. Alle Faeden der Gruppe
// rufen ihn gemeinsam auf, wie auf der Karte alle Bahnen eines Warps.
static long long myl_tauschfeld[1024];
static inline long long myl_tausch(long long v, int maske) {
    const unsigned int id = threadIdx.x + blockDim.x * (threadIdx.y + blockDim.y * threadIdx.z);
    myl_tauschfeld[id] = v;
    __syncthreads();
    const long long w = myl_tauschfeld[id ^ (unsigned int)maske];
    __syncthreads();
    return w;
}

// Den Wert der Bahn `bahn` desselben Warps holen (alle Faeden der Gruppe rufen
// gemeinsam auf), wie `__shfl_sync` auf der Karte.
static unsigned int myl_holfeld[1024];
static inline unsigned int myl_holen(unsigned int v, int bahn) {
    const unsigned int id = threadIdx.x + blockDim.x * (threadIdx.y + blockDim.y * threadIdx.z);
    myl_holfeld[id] = v;
    __syncthreads();
    const unsigned int w = myl_holfeld[(id & ~31u) | (unsigned int)bahn];
    __syncthreads();
    return w;
}

// `myl_irgendein` fuer den ganzen Block statt den Warp: Tausch und der Ersatz
// der Tensor Cores laufen hier ueber Schranken des Blocks, also muessen alle
// Faeden gleich verzweigen (auf der Karte entscheidet jeder Warp).
static int myl_irgendfeld[1024];
static inline bool myl_irgendein(bool x) {
    const unsigned int id = threadIdx.x + blockDim.x * (threadIdx.y + blockDim.y * threadIdx.z);
    const unsigned int faeden = blockDim.x * blockDim.y * blockDim.z;
    myl_irgendfeld[id] = x ? 1 : 0;
    __syncthreads();
    bool r = false;
    for (unsigned int i = 0; i < faeden; i++) {
        r = r || myl_irgendfeld[i] != 0;
    }
    __syncthreads();
    return r;
}

template <class F>
static void myl_starten(MylDrei gitter, MylDrei gruppe, F kern) {
    gridDim = gitter;
    blockDim = gruppe;
    const unsigned int faeden = gruppe.x * gruppe.y * gruppe.z;
    for (unsigned int gz = 0; gz < gitter.z; gz++) {
        for (unsigned int gy = 0; gy < gitter.y; gy++) {
            for (unsigned int gx = 0; gx < gitter.x; gx++) {
                blockIdx = MylDrei{gx, gy, gz};
                std::barrier<> schranke((std::ptrdiff_t)faeden);
                myl_schranke = &schranke;
                std::vector<std::thread> alle;
                alle.reserve(faeden);
                for (unsigned int tz = 0; tz < gruppe.z; tz++) {
                    for (unsigned int ty = 0; ty < gruppe.y; ty++) {
                        for (unsigned int tx = 0; tx < gruppe.x; tx++) {
                            alle.emplace_back([=] {
                                threadIdx = MylDrei{tx, ty, tz};
                                kern();
                            });
                        }
                    }
                }
                for (auto& t : alle) {
                    t.join();
                }
                // Die Schranke endet mit dieser Gruppe; der Zeiger auf sie
                // auch (g++ 13 meldet sonst `-Wdangling-pointer`, mit
                // `-Werror` scheitert der Nachbau: die rote CI seit a095593).
                myl_schranke = nullptr;
            }
        }
    }
}
