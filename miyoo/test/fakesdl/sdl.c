/* Stand-in for the device's SDL 1.2: a panel mounted upside down, scripted buttons, recorded sound.
 * FAKE_KEYS=ms:sym,...  FAKE_OUT=dir  FAKE_EVERY=ms between pictures */
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>
typedef struct { uint32_t flags; void *fmt; int w, h; uint16_t pitch; void *px; } Surface;
typedef struct { uint8_t type, which, state; struct { uint8_t scancode; int sym, mod; uint16_t uni; } k; } Ev;
typedef struct { int freq; uint16_t format; uint8_t ch, sil; uint16_t samples, pad; uint32_t size; void (*cb)(void *, uint8_t *, int); void *ud; } Spec;
static Surface s; static Spec a; static int flips; static struct { int at, sym, down; } q[4000]; static int nq, iq;
static int now(void) { static struct timespec t0; struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); if (!t0.tv_sec) t0 = t; return (t.tv_sec - t0.tv_sec) * 1000 + (t.tv_nsec - t0.tv_nsec) / 1000000; }
int SDL_InitSubSystem(uint32_t f) { now(); return 0; }
int SDL_ShowCursor(int x) { return 0; }
const char *SDL_GetError(void) { return "fake"; }
Surface *SDL_SetVideoMode(int w, int h, int b, uint32_t f) {
  s = (Surface){f, 0, w, h, w * 4, calloc(w * h, 4)}; const char *k = getenv("FAKE_KEYS");
  while (k && *k && nq < 3998) { int at, sym, hold = 120, n = 0; if (sscanf(k, "%d:%d%n", &at, &sym, &n) != 2) break; k += n; if (*k == ':') { hold = strtol(k + 1, (char **)&k, 10); }
    q[nq].at = at; q[nq].sym = sym; q[nq++].down = 1; q[nq].at = at + hold; q[nq].sym = sym; q[nq++].down = 0; if (*k == ',') k++; }
  for (int i = 1; i < nq; i++) for (int j = i; j && q[j].at < q[j - 1].at; j--) { __typeof__(q[0]) t = q[j]; q[j] = q[j - 1]; q[j - 1] = t; }
  return &s; }
int SDL_LockSurface(Surface *x) { return 0; }
void SDL_UnlockSurface(Surface *x) {}
int SDL_Flip(Surface *x) {
  const char *o = getenv("FAKE_OUT"), *e = getenv("FAKE_EVERY"); static int next; if (o && now() >= next) { next = now() + (e ? atoi(e) : 2000);
    char p[300]; snprintf(p, 300, "%s/%06d.ppm", o, now()); FILE *f = fopen(p, "wb"); if (f) { fprintf(f, "P6 %d %d 255\n", s.w, s.h); static uint8_t b[640 * 480 * 3]; uint32_t *px = s.px; int n = s.w * s.h; for (int i = 0; i < n; i++) { uint32_t c = px[n - 1 - i]; b[i * 3] = c >> 16; b[i * 3 + 1] = c >> 8; b[i * 3 + 2] = c; } fwrite(b, 3, n, f); fclose(f); } }
  flips++; return 0; }
int SDL_PollEvent(Ev *e) { if (iq < nq && now() >= q[iq].at) { e->type = q[iq].down ? 2 : 3; e->k.sym = q[iq].sym; iq++; return 1; } return 0; }
static void *play(void *u) { int n = a.samples * 4; uint8_t *b = malloc(n); const char *o = getenv("FAKE_OUT"); char p[300]; snprintf(p, 300, "%s/sound.raw", o ? o : "."); FILE *f = o ? fopen(p, "wb") : 0; int t0 = now(); long long done = 0;
  for (;;) { a.cb(a.ud, b, n); if (f) { fwrite(b, 1, n, f); fflush(f); } done += a.samples; int due = t0 + done * 1000 / a.freq, t = now(); if (due > t) usleep((due - t) * 1000); } }
int SDL_OpenAudio(Spec *w, Spec *g) { a = *w; w->size = w->samples * 4; return 0; }
void SDL_PauseAudio(int p) { pthread_t t; if (!p) pthread_create(&t, 0, play, 0); }
