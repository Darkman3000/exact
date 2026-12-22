// Included in a separate build of the stock recorder for attribution only.
// It keeps the stacks its sampler just read, after resuming the app thread.
// Non-app frames have no address. Each app address is relative to __TEXT.
#include <fcntl.h>
#include <sys/mman.h>

enum { slots = 32768 };
typedef struct {
  double time, taken;
  uint32_t thread, count, frames[128];
  char leaf[32], via[32];
} PressSample;
typedef struct {
  uint32_t magic, size, textSize;
  _Atomic uint32_t end;
  PressSample sample[slots];
} PressSamples;
static PressSamples *samples;
static uintptr_t pressStart, pressEnd;

static void openSamples(uintptr_t lo, uintptr_t hi) {
  const char *path = getenv("PRESS_SAMPLES");
  if (!path || hi - lo > UINT32_MAX) return;
  int fd = open(path, O_CREAT | O_EXCL | O_RDWR, 0600);
  if (fd < 0) return;
  if (!ftruncate(fd, sizeof(PressSamples))) {
    void *map = mmap(NULL, sizeof(PressSamples), PROT_READ | PROT_WRITE, MAP_SHARED, fd, 0);
    if (map != MAP_FAILED) {
      samples = map;
      samples->magic = 0x31525250;
      samples->size = sizeof(PressSample);
      samples->textSize = (uint32_t)(hi - lo);
      atomic_init(&samples->end, 0);
      pressStart = lo;
      pressEnd = hi;
    }
  }
  close(fd);
}

static void keepStack(double when, uint32_t thread, const uintptr_t *pcs, int n, int what, int via) {
  if (!samples) return;
  uint32_t i = atomic_load_explicit(&samples->end, memory_order_relaxed);
  if (i < slots) {
    PressSample *s = &samples->sample[i];
    s->time = when;
    s->taken = CACurrentMediaTime();
    s->thread = thread;
    s->count = n;
    for (int j = 0; j < n; ++j) {
      uintptr_t pc = pcs[j];
      s->frames[j] = pc >= pressStart && pc < pressEnd ? (uint32_t)(pc - pressStart) : UINT32_MAX;
    }
    if (what) strlcpy(s->leaf, gLabels[what], sizeof s->leaf);
    if (via) strlcpy(s->via, gLabels[via], sizeof s->via);
  }
  atomic_store_explicit(&samples->end, i + 1, memory_order_release);
}
