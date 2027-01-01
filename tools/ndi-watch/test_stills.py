import os
import tempfile
import unittest

from PIL import Image

import stills


def bars(stride: int) -> bytes:
    """Four points a row: red, red, white, black; the last two share their colour, which is none."""
    row = bytes([102, 63, 240, 63, 128, 235, 128, 16])
    return (row + bytes(stride - len(row))) * 2


class StillsTest(unittest.TestCase):
    def test_the_colours_are_those_of_the_wall(self):
        picture = stills.rgb(bars(12), 4, 2, 12)
        self.assertEqual(picture.size, (4, 2))
        for x, wanted in enumerate([(255, 0, 0), (255, 0, 0), (255, 255, 255), (0, 0, 0)]):
            for got, number in zip(picture.getpixel((x, 1)), wanted):
                self.assertLessEqual(abs(got - number), 2, (x, picture.getpixel((x, 1))))

    def test_a_still_is_kept_every_so_often(self):
        with tempfile.TemporaryDirectory() as tmp:
            kept = stills.Stills(os.path.join(tmp, "new"), 10)
            self.assertTrue(kept.is_due(1000.0))
            kept.keep(1000.0, bars(8), 4, 2, 8)
            kept.writer.join()
            self.assertFalse(kept.is_due(1009.9))
            self.assertTrue(kept.is_due(1010.0))
            kept.keep(1010.0, bars(8), 4, 2, 8)
            kept.writer.join()
            files = sorted(os.listdir(kept.dir))
            self.assertEqual(len(files), 2)
            with Image.open(os.path.join(kept.dir, files[0])) as picture:
                self.assertEqual(picture.size, (4, 2))


if __name__ == "__main__":
    unittest.main()
