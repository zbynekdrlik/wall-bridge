"""ndi.py against a small C library with its own declaration of the SDK's structures."""

import os
import subprocess
import tempfile
import unittest

import ndi

STAND_IN = r"""
#include <stdbool.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
typedef struct { const char *p_ndi_name; const char *p_url_address; } source_t;
typedef struct { source_t source_to_connect_to; int color_format; int bandwidth;
                 bool allow_video_fields; const char *p_ndi_recv_name; } recv_create_v3_t;
typedef struct { int xres, yres; uint32_t FourCC; int frame_rate_N, frame_rate_D;
                 float picture_aspect_ratio; int frame_format_type; int64_t timecode;
                 uint8_t *p_data; union { int line_stride_in_bytes; int data_size_in_bytes; };
                 const char *p_metadata; int64_t timestamp; } video_t;
static int live = 0, step = 0;
static bool known = false;
bool NDIlib_initialize(void) { return getenv("STAND_IN_BROKEN") == NULL; }
const char *NDIlib_version(void) { return "stand-in 1"; }
void *NDIlib_recv_create_v3(const recv_create_v3_t *c) {
    if (c->color_format != 100 || c->bandwidth != 100 || !c->allow_video_fields ||
        strcmp(c->p_ndi_recv_name, "watcher")) return NULL;
    return &live;
}
void NDIlib_recv_connect(void *r, const source_t *s) {
    known = r == &live && !strcmp(s->p_ndi_name, "PC (OUT)") && !s->p_url_address;
}
void NDIlib_recv_destroy(void *r) { if (r == &live) known = false; }
int NDIlib_recv_capture_v2(void *r, video_t *v, void *a, void *m, uint32_t ms) {
    if (r != &live || !known || a || m || ms != 200) return 4;
    if (step++) return 100;
    v->xres = 1920; v->yres = 1080; memcpy(&v->FourCC, "UYVA", 4);
    v->frame_rate_N = 60000; v->frame_rate_D = 1001; v->timecode = 17981911363240382;
    v->p_data = malloc(8); v->timestamp = 17981911363250799; live++;
    return 1;
}
void NDIlib_recv_free_video_v2(void *r, const video_t *v) {
    if (r == &live && v->p_data) { free(v->p_data); live--; }
}
typedef struct { int64_t video_frames, audio_frames, metadata_frames; } performance_t;
void NDIlib_recv_get_performance(void *r, performance_t *total, performance_t *dropped) {
    if (r == &live && !total) { dropped->video_frames = 7; dropped->audio_frames = 8; }
}
int NDIlib_recv_get_no_connections(void *r) { return known ? 1 + live : 0; }
"""


class NdiTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        src = os.path.join(tmp.name, "stand_in.c")
        cls.path = os.path.join(tmp.name, "libstandin.so")
        with open(src, "w") as f:
            f.write(STAND_IN)
        subprocess.run(["cc", "-shared", "-fPIC", "-o", cls.path, src], check=True)

    def test_receives_and_frees_a_frame(self):
        lib = ndi.Ndi(self.path)
        self.assertEqual(lib.version(), "stand-in 1")
        recv = lib.connect("PC (OUT)", "watcher")
        kind, v = lib.capture(recv, 200)
        self.assertEqual(kind, ndi.FRAME_VIDEO)
        self.assertEqual((v.xres, v.yres, v.rate_n, v.rate_d, v.fourcc),
                         (1920, 1080, 60000, 1001, "UYVA"))
        self.assertEqual((v.timecode, v.timestamp), (17981911363240382, 17981911363250799))
        self.assertEqual(lib.connections(recv), 2)  # the stand-in counts the frame held
        lib.free(recv, v)
        self.assertEqual(lib.connections(recv), 1)
        self.assertEqual(lib.dropped(recv), 7)
        self.assertEqual(lib.capture(recv, 200)[0], ndi.FRAME_STATUS_CHANGE)
        lib.destroy(recv)
        self.assertEqual(lib.connections(recv), 0)

    def test_a_refused_receiver_is_an_error(self):
        with self.assertRaisesRegex(RuntimeError, "recv_create_v3"):
            ndi.Ndi(self.path).connect("PC (OUT)", "someone else")

    def test_a_library_that_does_not_start_is_an_error(self):
        os.environ["STAND_IN_BROKEN"] = "1"
        self.addCleanup(os.environ.pop, "STAND_IN_BROKEN")
        with self.assertRaisesRegex(RuntimeError, "NDIlib_initialize"):
            ndi.Ndi(self.path)

    def test_a_missing_library_is_an_error(self):
        with self.assertRaises(OSError):
            ndi.Ndi("/nonexistent/libnstack.so")


if __name__ == "__main__":
    unittest.main()
