// vplay: open a video (file or http URL) with the Brick's FFmpeg 6.1, decode it on a
// thread, and hand out ready-to-draw RGBA frames (scaled to fit a box) and 44.1 kHz stereo
// 16-bit sound. The Rust side shows the frames against the sound's clock.
#include <libavformat/avformat.h>
#include <libavcodec/avcodec.h>
#include <libavutil/imgutils.h>
#include <libavutil/channel_layout.h>
#include <libswscale/swscale.h>
#include <libswresample/swresample.h>
#include <pthread.h>
#include <stdlib.h>
#include <string.h>

#define NFRAMES 6
#define ARATE 44100
#define ABUF (ARATE * 2 * 3) /* 3 s of stereo samples */

/* from libavutil/opt.h, which isn't among the headers here */
int av_opt_set_int(void *obj, const char *name, int64_t val, int search_flags);

typedef struct VP VP;
typedef struct {
    VP *v;
    AVFormatContext *fmt;
    int video, audio; /* which of v's streams this input carries */
    pthread_t th;
} Input;

struct VP {
    AVFormatContext *fmt;  /* the video's input */
    AVFormatContext *afmt; /* a separate sound input (YouTube sends them apart), or NULL */
    Input in[2];
    int running;           /* reader threads still going */
    AVCodecContext *vdec, *adec;
    int vi, ai;
    struct SwsContext *sws;
    SwrContext *swr;
    int w, h; /* frame size handed out */
    double dur, start;
    double next; /* no frame before this moment is shown (at most about 30 a second) */
    /* frames */
    uint8_t *fr[NFRAMES];
    double fpts[NFRAMES];
    int fhead, fcount;
    /* sound: ring of int16 samples (interleaved) */
    int16_t *ab;
    int ahead, acount;
    long long played; /* stereo samples handed to the speaker */
    int state;        /* 0 playing, 1 finished, -1 error */
    int stop;
    char err[160];
    pthread_mutex_t mu;
    pthread_cond_t cv;
};

static AVStream *astream(VP *v) { return (v->afmt ? v->afmt : v->fmt)->streams[v->ai]; }

static double ts(AVStream *s, int64_t t) { return t == AV_NOPTS_VALUE ? 0 : t * av_q2d(s->time_base); }

/* the slots are ours: FFmpeg only borrows them */
static void keep(void *o, uint8_t *data) { (void)o; (void)data; }

static void put_frame(VP *v, AVFrame *f) {
    double pts = ts(v->fmt->streams[v->vi], f->best_effort_timestamp);
    /* a 60 or 120 a second video: every second or fourth frame, or the Brick falls behind */
    if (pts < v->next && pts > v->next - 1) return;
    v->next = pts + 1 / 31.0;
    pthread_mutex_lock(&v->mu);
    while (v->fcount == NFRAMES && !v->stop) pthread_cond_wait(&v->cv, &v->mu);
    if (v->stop) { pthread_mutex_unlock(&v->mu); return; }
    int slot = (v->fhead + v->fcount) % NFRAMES;
    pthread_mutex_unlock(&v->mu);
    /* onto the slot, in strips on every core (sws_scale alone uses one) */
    AVFrame *d = av_frame_alloc();
    d->width = v->w;
    d->height = v->h;
    d->format = AV_PIX_FMT_RGBA;
    d->data[0] = v->fr[slot];
    d->linesize[0] = v->w * 4;
    d->buf[0] = av_buffer_create(v->fr[slot], v->w * v->h * 4, keep, NULL, 0);
    sws_scale_frame(v->sws, d, f);
    av_frame_free(&d);
    pthread_mutex_lock(&v->mu);
    v->fpts[slot] = pts;
    v->fcount++;
    pthread_mutex_unlock(&v->mu);
}

static void put_audio(VP *v, AVFrame *f) {
    int max = swr_get_out_samples(v->swr, f->nb_samples);
    int16_t *tmp = malloc(max * 4);
    uint8_t *out[1] = { (uint8_t *)tmp };
    int n = swr_convert(v->swr, out, max, (const uint8_t **)f->extended_data, f->nb_samples);
    for (int i = 0; i < n * 2;) {
        pthread_mutex_lock(&v->mu);
        while (v->acount == ABUF && !v->stop) pthread_cond_wait(&v->cv, &v->mu);
        if (v->stop) { pthread_mutex_unlock(&v->mu); break; }
        while (i < n * 2 && v->acount < ABUF) {
            v->ab[(v->ahead + v->acount) % ABUF] = tmp[i++];
            v->acount++;
        }
        pthread_mutex_unlock(&v->mu);
    }
    free(tmp);
}

static void *run(void *arg) {
    Input *in = arg;
    VP *v = in->v;
    AVPacket *p = av_packet_alloc();
    AVFrame *f = av_frame_alloc();
    while (!v->stop) {
        int r = av_read_frame(in->fmt, p);
        if (r < 0) break;
        AVCodecContext *c = in->video && p->stream_index == v->vi ? v->vdec : in->audio && p->stream_index == v->ai ? v->adec : NULL;
        if (c && avcodec_send_packet(c, p) >= 0) {
            while (!v->stop && avcodec_receive_frame(c, f) >= 0) {
                if (c == v->vdec) put_frame(v, f); else put_audio(v, f);
            }
        }
        av_packet_unref(p);
    }
    av_frame_free(&f);
    av_packet_free(&p);
    pthread_mutex_lock(&v->mu);
    if (--v->running == 0 && !v->stop) v->state = 1;
    pthread_mutex_unlock(&v->mu);
    return NULL;
}

static AVCodecContext *open_dec(AVStream *s, int threads) {
    const AVCodec *codec = avcodec_find_decoder(s->codecpar->codec_id);
    if (!codec) return NULL;
    AVCodecContext *c = avcodec_alloc_context3(codec);
    avcodec_parameters_to_context(c, s->codecpar);
    c->thread_count = threads;
    if (avcodec_open2(c, codec, NULL) < 0) { avcodec_free_context(&c); return NULL; }
    return c;
}

void vp_close(VP *v);

static int open_in(AVFormatContext **fmt, const char *url, char *err) {
    AVDictionary *o = NULL;
    av_dict_set(&o, "reconnect", "1", 0);
    av_dict_set(&o, "reconnect_streamed", "1", 0);
    av_dict_set(&o, "rw_timeout", "15000000", 0);
    int r = avformat_open_input(fmt, url, NULL, &o);
    av_dict_free(&o);
    if (r < 0) { av_strerror(r, err, 160); return r; }
    avformat_find_stream_info(*fmt, NULL);
    return 0;
}

/* Open `url` (and the sound from `aurl` when the sound comes separately; NULL otherwise)
   and start decoding at `start` seconds. Frames are scaled to fit box_w×box_h.
   On failure returns NULL and writes a message into err (160 bytes). */
VP *vp_open(const char *url, const char *aurl, int box_w, int box_h, double start, char *err) {
    VP *v = calloc(1, sizeof(VP));
    pthread_mutex_init(&v->mu, NULL);
    pthread_cond_init(&v->cv, NULL);
    av_log_set_level(AV_LOG_ERROR);
    if (open_in(&v->fmt, url, err) < 0) { free(v); return NULL; }
    if (aurl && open_in(&v->afmt, aurl, err) < 0) { avformat_close_input(&v->fmt); free(v); return NULL; }
    v->vi = av_find_best_stream(v->fmt, AVMEDIA_TYPE_VIDEO, -1, -1, NULL, 0);
    v->ai = av_find_best_stream(v->afmt ? v->afmt : v->fmt, AVMEDIA_TYPE_AUDIO, -1, -1, NULL, 0);
    if (v->vi < 0) { strcpy(err, "no video in it"); vp_close(v); return NULL; }
    v->vdec = open_dec(v->fmt->streams[v->vi], 4);
    if (v->ai >= 0) v->adec = open_dec(astream(v), 1);
    if (v->vdec && av_q2d(v->fmt->streams[v->vi]->avg_frame_rate) > 35) {
        v->vdec->skip_loop_filter = AVDISCARD_ALL;
        v->vdec->skip_frame = AVDISCARD_NONREF; /* the frames no other frame needs */
    }
    if (!v->vdec) { strcpy(err, "can't decode this video"); vp_close(v); return NULL; }
    v->dur = v->fmt->duration > 0 ? v->fmt->duration / (double)AV_TIME_BASE : 0;
    int sw = v->vdec->width, sh = v->vdec->height;
    double k = (double)box_w / sw < (double)box_h / sh ? (double)box_w / sw : (double)box_h / sh;
    v->w = ((int)(sw * k)) & ~1;
    v->h = ((int)(sh * k)) & ~1;
    v->sws = sws_alloc_context();
    av_opt_set_int(v->sws, "srcw", sw, 0);
    av_opt_set_int(v->sws, "srch", sh, 0);
    av_opt_set_int(v->sws, "src_format", v->vdec->pix_fmt, 0);
    av_opt_set_int(v->sws, "dstw", v->w, 0);
    av_opt_set_int(v->sws, "dsth", v->h, 0);
    av_opt_set_int(v->sws, "dst_format", AV_PIX_FMT_RGBA, 0);
    av_opt_set_int(v->sws, "sws_flags", SWS_BILINEAR, 0);
    av_opt_set_int(v->sws, "threads", 4, 0);
    if (sws_init_context(v->sws, NULL, NULL) < 0) { strcpy(err, "can't show this video"); vp_close(v); return NULL; }
    for (int i = 0; i < NFRAMES; i++) v->fr[i] = malloc(v->w * v->h * 4);
    v->ab = malloc(ABUF * 2);
    if (v->adec) {
        AVChannelLayout stereo = AV_CHANNEL_LAYOUT_STEREO;
        swr_alloc_set_opts2(&v->swr, &stereo, AV_SAMPLE_FMT_S16, ARATE, &v->adec->ch_layout, v->adec->sample_fmt, v->adec->sample_rate, 0, NULL);
        swr_init(v->swr);
    }
    if (start > 0) {
        int64_t t = (int64_t)(start * AV_TIME_BASE);
        avformat_seek_file(v->fmt, -1, INT64_MIN, t, t, 0);
        if (v->afmt) avformat_seek_file(v->afmt, -1, INT64_MIN, t, t, 0);
    }
    v->start = start;
    v->in[0] = (Input){ v, v->fmt, 1, v->afmt == NULL, 0 };
    v->running = 1;
    if (v->afmt) {
        v->in[1] = (Input){ v, v->afmt, 0, 1, 0 };
        v->running = 2;
    }
    for (int i = 0; i < v->running; i++) pthread_create(&v->in[i].th, NULL, run, &v->in[i]);
    return v;
}

void vp_size(VP *v, int *w, int *h, double *dur) { *w = v->w; *h = v->h; *dur = v->dur; }

int vp_has_audio(VP *v) { return v->adec != NULL; }

/* 0 playing, 1 finished (nothing more will come), -1 error */
int vp_state(VP *v) {
    pthread_mutex_lock(&v->mu);
    int s = v->state;
    int empty = v->fcount == 0 && v->acount == 0;
    pthread_mutex_unlock(&v->mu);
    return s == 1 && !empty ? 0 : s;
}

/* The playback clock: seconds of sound played (or -1 if the video has no sound). */
double vp_clock(VP *v) {
    if (!v->adec) return -1;
    pthread_mutex_lock(&v->mu);
    double t = v->start + v->played / (double)ARATE;
    pthread_mutex_unlock(&v->mu);
    return t;
}

/* Fill `out` with `n` interleaved stereo samples (silence when none are ready). */
void vp_audio(VP *v, int16_t *out, int n) {
    pthread_mutex_lock(&v->mu);
    int got = n * 2 < v->acount ? n * 2 : v->acount;
    for (int i = 0; i < got; i++) out[i] = v->ab[(v->ahead + i) % ABUF];
    v->ahead = (v->ahead + got) % ABUF;
    v->acount -= got;
    v->played += got / 2;
    pthread_cond_broadcast(&v->cv);
    pthread_mutex_unlock(&v->mu);
    memset(out + got, 0, (n * 2 - got) * 2);
}

/* The next frame's time, or -1 if none is ready. */
double vp_peek(VP *v) {
    pthread_mutex_lock(&v->mu);
    double t = v->fcount ? v->fpts[v->fhead] : -1;
    pthread_mutex_unlock(&v->mu);
    return t;
}

/* Copy the next frame (w×h RGBA) into dst with `stride` bytes per row and drop it from the
   queue; dst NULL just drops it. */
void vp_take(VP *v, uint8_t *dst, int stride) {
    pthread_mutex_lock(&v->mu);
    if (!v->fcount) { pthread_mutex_unlock(&v->mu); return; }
    uint8_t *src = v->fr[v->fhead];
    pthread_mutex_unlock(&v->mu);
    if (dst)
        for (int y = 0; y < v->h; y++) memcpy(dst + y * stride, src + y * v->w * 4, v->w * 4);
    pthread_mutex_lock(&v->mu);
    v->fhead = (v->fhead + 1) % NFRAMES;
    v->fcount--;
    pthread_cond_broadcast(&v->cv);
    pthread_mutex_unlock(&v->mu);
}

void vp_close(VP *v) {
    if (!v) return;
    pthread_mutex_lock(&v->mu);
    v->stop = 1;
    pthread_cond_broadcast(&v->cv);
    pthread_mutex_unlock(&v->mu);
    for (int i = 0; i < 2; i++)
        if (v->in[i].th) pthread_join(v->in[i].th, NULL);
    if (v->vdec) avcodec_free_context(&v->vdec);
    if (v->adec) avcodec_free_context(&v->adec);
    if (v->sws) sws_freeContext(v->sws);
    if (v->swr) swr_free(&v->swr);
    if (v->fmt) avformat_close_input(&v->fmt);
    if (v->afmt) avformat_close_input(&v->afmt);
    for (int i = 0; i < NFRAMES; i++) free(v->fr[i]);
    free(v->ab);
    free(v);
}
