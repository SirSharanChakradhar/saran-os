// The laptop's stand-in for vplay.c (which needs the Brick's own FFmpeg): coloured stripes
// that move with the clock, upright when the address says so. For drawing and trying screens.
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
typedef struct { int w, h, tall; long long played; double shown, dur; } VP;
VP *vp_open(const char *url, const char *aurl, int bw, int bh, double start, char *err) {
    (void)aurl;
    if (strstr(url, "bad")) { strcpy(err, "can't decode this video"); return NULL; }
    VP *v = calloc(1, sizeof(VP));
    v->tall = strstr(url, "short") != NULL;
    v->h = v->tall ? bh : bw * 9 / 16; v->w = v->tall ? bh * 9 / 16 : bw;
    v->dur = v->tall ? 6 : 300; v->played = (long long)(start * 44100); v->shown = start;
    return v;
}
void vp_size(VP *v, int *w, int *h, double *d) { *w = v->w; *h = v->h; *d = v->dur; }
int vp_has_audio(VP *v) { (void)v; return 1; }
double vp_clock(VP *v) { return v->played / 44100.0; }
int vp_state(VP *v) { return vp_clock(v) >= v->dur; }
void vp_audio(VP *v, int16_t *o, int n) { memset(o, 0, n * 4); v->played += n; }
double vp_peek(VP *v) { return v->shown < v->dur ? v->shown : -1; }
void vp_take(VP *v, uint8_t *d, int stride) {
    int t = (int)(v->shown * 60);
    for (int y = 0; d && y < v->h; y++)
        for (int x = 0; x < v->w; x++) {
            uint8_t *p = d + y * stride + x * 4;
            int k = ((x + y + t) / 90) % 3;
            p[0] = k == 0 ? 200 : 40; p[1] = k == 1 ? 140 : 50; p[2] = k == 2 ? 200 : 70; p[3] = 255;
        }
    v->shown += 1 / 30.0;
}
void vp_close(VP *v) { free(v); }
