// Stands in for nstack's library: what it is given it writes into the file that the source is named
// after. As in the real one, a thread of it goes on when the source has ended. As long as there is a file
// with ".hang" behind that name, a call to send does not come back.
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

typedef struct { const char *name, *groups; bool clock_video, clock_audio; } Wanted;
typedef struct {
    int width, height;
    uint32_t points;
    int rate, of_seconds;
    float aspect;
    int kind;
    int64_t timecode;
    const uint8_t *data;
    int stride;
    const char *metadata;
    int64_t timestamp;
} Frame;

static volatile int turns;
static char hang[4096];

static void *turn(void *nothing) {
    for (;;) { turns++; usleep(1000); }
    return nothing;
}

const char *NDIlib_version(void) { return "NDI SDK LINUX 00:00:00 Jan  1 2027 6.0.0.0"; }
bool NDIlib_is_supported_CPU(void) { return true; }
void NDIlib_destroy(void) {}

bool NDIlib_initialize(void) {
    pthread_t thread;
    return pthread_create(&thread, NULL, turn, NULL) == 0;
}

void *NDIlib_send_create(const Wanted *wanted) {
    FILE *file = fopen(wanted->name, "a");
    snprintf(hang, sizeof hang, "%s.hang", wanted->name);
    const char *keep_off = getenv("NSTACK_KEEP_OFF");
    if (file && keep_off) fprintf(file, "not in %s\n", keep_off);
    if (file && (wanted->groups || wanted->clock_video || wanted->clock_audio)) fputs("strange\n", file);
    return file;
}

void NDIlib_send_send_video_v2(void *source, const Frame *frame) {
    const uint8_t *last = frame->data + (frame->height - 1) * (size_t)frame->stride + (frame->width - 1) * 4;
    fprintf(source, "%dx%d %.4s %d/%d kind %d %d,%d,%d\n", frame->width, frame->height,
            (const char *)&frame->points, frame->rate, frame->of_seconds, frame->kind, last[0], last[1], last[2]);
    fflush(source);
    while (access(hang, F_OK) == 0) usleep(1000);
}

void NDIlib_send_destroy(void *source) {
    fputs("end\n", source);
    fclose(source);
}

// Without these no library is taken. Nobody calls them.
#define NEVER(name) void name(void) { abort(); }
NEVER(NDIlib_find_create_v2) NEVER(NDIlib_find_destroy) NEVER(NDIlib_find_get_current_sources)
NEVER(NDIlib_find_wait_for_sources) NEVER(NDIlib_recv_create_v3) NEVER(NDIlib_recv_destroy)
NEVER(NDIlib_recv_connect) NEVER(NDIlib_recv_capture_v3) NEVER(NDIlib_recv_free_video_v2)
NEVER(NDIlib_recv_free_audio_v3) NEVER(NDIlib_recv_free_metadata) NEVER(NDIlib_recv_send_metadata)
NEVER(NDIlib_recv_set_tally) NEVER(NDIlib_recv_get_performance) NEVER(NDIlib_recv_get_queue)
NEVER(NDIlib_recv_get_no_connections) NEVER(NDIlib_recv_ptz_is_supported) NEVER(NDIlib_recv_ptz_zoom)
NEVER(NDIlib_recv_ptz_zoom_speed) NEVER(NDIlib_recv_ptz_pan_tilt)
NEVER(NDIlib_recv_ptz_pan_tilt_speed) NEVER(NDIlib_recv_ptz_store_preset)
NEVER(NDIlib_recv_ptz_recall_preset) NEVER(NDIlib_recv_ptz_auto_focus) NEVER(NDIlib_recv_ptz_focus)
NEVER(NDIlib_recv_ptz_focus_speed) NEVER(NDIlib_recv_ptz_white_balance_auto)
NEVER(NDIlib_recv_ptz_white_balance_indoor) NEVER(NDIlib_recv_ptz_white_balance_outdoor)
NEVER(NDIlib_recv_ptz_white_balance_oneshot) NEVER(NDIlib_recv_ptz_white_balance_manual)
NEVER(NDIlib_recv_ptz_exposure_auto) NEVER(NDIlib_recv_ptz_exposure_manual)
NEVER(NDIlib_recv_ptz_exposure_manual_v2) NEVER(NDIlib_send_send_video_async_v2)
NEVER(NDIlib_send_send_audio_v3) NEVER(NDIlib_send_send_metadata) NEVER(NDIlib_send_get_tally)
NEVER(NDIlib_send_clear_connection_metadata) NEVER(NDIlib_send_add_connection_metadata)
NEVER(NDIlib_send_set_failover) NEVER(NDIlib_send_get_source_name) NEVER(NDIlib_framesync_create)
NEVER(NDIlib_framesync_destroy) NEVER(NDIlib_framesync_capture_audio_v2)
NEVER(NDIlib_framesync_free_audio_v2) NEVER(NDIlib_framesync_audio_queue_depth)
NEVER(NDIlib_framesync_capture_video) NEVER(NDIlib_framesync_free_video)
NEVER(NDIlib_send_get_no_connections)
