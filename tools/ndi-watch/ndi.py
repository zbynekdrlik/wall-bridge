"""The few NDI receive functions ndi-watch needs, over ctypes (ticket #54).

The library is a path, so nstack's libnstack.so and the closed libndi.so.6 are the same to
the caller: both export these functions with the structures of the NDI SDK (x86-64).
"""

import ctypes as c

FRAME_NONE = 0
FRAME_VIDEO = 1
FRAME_ERROR = 4
FRAME_STATUS_CHANGE = 100

COLOR_FORMAT_FASTEST = 100
BANDWIDTH_HIGHEST = 100


class Source(c.Structure):
    _fields_ = [("name", c.c_char_p), ("url", c.c_char_p)]


class RecvCreate(c.Structure):
    _fields_ = [
        ("source", Source),
        ("color_format", c.c_int),
        ("bandwidth", c.c_int),
        ("allow_video_fields", c.c_bool),
        ("recv_name", c.c_char_p),
    ]


class VideoFrame(c.Structure):
    _fields_ = [
        ("xres", c.c_int),
        ("yres", c.c_int),
        ("fourcc_raw", c.c_uint32),
        ("rate_n", c.c_int),
        ("rate_d", c.c_int),
        ("aspect", c.c_float),
        ("format_type", c.c_int),
        ("timecode", c.c_int64),
        ("data", c.c_void_p),
        ("line_stride", c.c_int),
        ("metadata", c.c_void_p),
        ("timestamp", c.c_int64),
    ]

    @property
    def fourcc(self) -> str:
        return self.fourcc_raw.to_bytes(4, "little").decode("ascii", "replace")


class Performance(c.Structure):
    _fields_ = [("video", c.c_int64), ("audio", c.c_int64), ("metadata", c.c_int64)]


class Ndi:
    """One loaded and initialized NDI library."""

    def __init__(self, path: str):
        self.path = path
        lib = self._lib = c.CDLL(path)
        p = c.c_void_p
        for name, result, args in (
            ("NDIlib_initialize", c.c_bool, []),
            ("NDIlib_version", c.c_char_p, []),
            ("NDIlib_recv_create_v3", p, [c.POINTER(RecvCreate)]),
            ("NDIlib_recv_connect", None, [p, c.POINTER(Source)]),
            ("NDIlib_recv_destroy", None, [p]),
            ("NDIlib_recv_capture_v2", c.c_int, [p, c.POINTER(VideoFrame), p, p, c.c_uint32]),
            ("NDIlib_recv_free_video_v2", None, [p, c.POINTER(VideoFrame)]),
            ("NDIlib_recv_get_no_connections", c.c_int, [p]),
            ("NDIlib_recv_get_performance", None, [p, p, c.POINTER(Performance)]),
        ):
            f = getattr(lib, name)
            f.restype, f.argtypes = result, args
        if not lib.NDIlib_initialize():
            raise RuntimeError(f"NDIlib_initialize failed in {path}")

    def version(self) -> str:
        return (self._lib.NDIlib_version() or b"?").decode("utf-8", "replace")

    def connect(self, source_name: str, recv_name: str) -> int:
        """A new receiver for the source of this name."""
        cfg = RecvCreate(color_format=COLOR_FORMAT_FASTEST, bandwidth=BANDWIDTH_HIGHEST,
                         allow_video_fields=True, recv_name=recv_name.encode())
        recv = self._lib.NDIlib_recv_create_v3(c.byref(cfg))
        if not recv:
            raise RuntimeError("NDIlib_recv_create_v3 returned NULL")
        self._lib.NDIlib_recv_connect(recv, c.byref(Source(name=source_name.encode())))
        return recv

    def destroy(self, recv: int) -> None:
        self._lib.NDIlib_recv_destroy(recv)

    def capture(self, recv: int, timeout_ms: int) -> tuple[int, VideoFrame]:
        """The kind of what came and the video frame; a FRAME_VIDEO goes back with free()."""
        v = VideoFrame()
        return self._lib.NDIlib_recv_capture_v2(recv, c.byref(v), None, None, timeout_ms), v

    def free(self, recv: int, v: VideoFrame) -> None:
        self._lib.NDIlib_recv_free_video_v2(recv, c.byref(v))

    def connections(self, recv: int) -> int:
        return self._lib.NDIlib_recv_get_no_connections(recv)

    def dropped(self, recv: int) -> int:
        """Video frames this receiver let go since it was made."""
        d = Performance()
        self._lib.NDIlib_recv_get_performance(recv, None, c.byref(d))
        return d.video
