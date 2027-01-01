"""Keeps a still of a source now and then, to lay two programs beside each other (#69)."""

import os
import threading
from datetime import datetime

import numpy
from PIL import Image


def rgb(data: bytes, width: int, height: int, stride: int) -> Image.Image:
    """The picture of a UYVY frame (or UYVA, whose alpha comes after it): BT.709, 16 to 235."""
    rows = numpy.frombuffer(data, numpy.uint8, stride * height).reshape(height, stride)
    four = rows[:, : width * 2].reshape(height, width // 2, 4).astype(numpy.float32)
    light = (four[:, :, 1::2].reshape(height, width) - 16) * (255 / 219)
    blue, red = (numpy.repeat(four[:, :, at] - 128, 2, axis=1) * (255 / 224) for at in (0, 2))
    picture = numpy.stack([light + 1.5748 * red,
                           light - 0.1873 * blue - 0.4681 * red,
                           light + 1.8556 * blue], axis=2)
    return Image.fromarray(numpy.clip(picture + 0.5, 0, 255).astype(numpy.uint8))


class Stills:
    """Who receives gives only the bytes: the picture is made and written beside it."""

    def __init__(self, directory: str, every_s: float):
        self.dir, self.every_s = directory, every_s
        self.next = 0.0
        self.writer: threading.Thread | None = None
        os.makedirs(directory, exist_ok=True)

    def is_due(self, now: float) -> bool:
        return now >= self.next and not (self.writer and self.writer.is_alive())

    def keep(self, now: float, data: bytes, width: int, height: int, stride: int) -> None:
        self.next = now + self.every_s
        file = os.path.join(self.dir, datetime.fromtimestamp(now).strftime("%Y-%m-%d_%H-%M-%S.jpg"))
        self.writer = threading.Thread(target=self._write, args=(file, data, width, height, stride))
        self.writer.start()

    def _write(self, file: str, data: bytes, width: int, height: int, stride: int) -> None:
        rgb(data, width, height, stride).save(file, quality=92, subsampling=0)
