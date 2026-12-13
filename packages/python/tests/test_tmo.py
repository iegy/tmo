# Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
# SPDX-License-Identifier: Apache-2.0

import pathlib
import unittest

import tmo

EXAMPLES = pathlib.Path(__file__).resolve().parents[3] / "examples"


class OpenTest(unittest.TestCase):
    def test_example(self):
        doc = tmo.open(EXAMPLES / "report-ar.tmo")
        self.assertTrue(doc.info["verified"])
        self.assertTrue(doc.info["rtl"])
        self.assertEqual(doc.title, "تقرير مشروع TMO")
        self.assertEqual(doc.page_count, doc.info["pages"])
        self.assertTrue(doc.text.startswith("تقرير مشروع TMO"))
        w, h = doc.page_size(0)
        self.assertAlmostEqual(w, 595.28, places=2)
        self.assertAlmostEqual(h, 841.89, places=2)
        self.assertTrue(doc.page_svg(0).startswith("<svg"))
        self.assertTrue(doc.text_layer(0))
        self.assertEqual(doc.outline()[0]["text"], "تقرير مشروع TMO")
        self.assertTrue(doc.to_pdf().startswith(b"%PDF-"))
        with self.assertRaises(tmo.TmoError):
            doc.page_svg(99)

    def test_damaged_file(self):
        data = bytearray((EXAMPLES / "report-ar.tmo").read_bytes())
        data[len(data) // 2] ^= 0xFF
        with self.assertRaises(tmo.TmoError):
            tmo.open(bytes(data))
        with self.assertRaises(tmo.TmoError):
            tmo.open(b"not a tmo file")

    def test_signed(self):
        [sig] = tmo.open(EXAMPLES / "report-ar-signed.tmo").signatures
        self.assertEqual(sig["status"]["kind"], "valid")
        self.assertEqual(sig["signer"], "مثال للتجربة")

    def test_locked(self):
        path = EXAMPLES / "report-ar-locked.tmo"
        self.assertTrue(tmo.is_encrypted(path))
        with self.assertRaises(tmo.TmoError):
            tmo.open(path)
        with self.assertRaises(tmo.TmoError):
            tmo.open(path, "wrong")
        self.assertTrue(tmo.open(path, "tmo-2026").encrypted)


class CreateTest(unittest.TestCase):
    def test_build_sign_encrypt(self):
        data = tmo.build("# عنوان\n\nفقرة فيها **English** و `.tmo`.", paper="a5", author="اختبار")
        doc = tmo.open(data)
        self.assertEqual(doc.title, "عنوان")
        self.assertEqual(doc.authors, ["اختبار"])
        self.assertIn("فقرة فيها English", doc.text)
        w, h = doc.page_size(0)
        self.assertLess(w, h)
        self.assertAlmostEqual(w, 419.53, delta=1)

        secret, public, fp = tmo.generate_key()
        self.assertEqual(tmo.fingerprint(public), fp)
        signed = tmo.sign(data, secret, signer="اختبار")
        [sig] = tmo.open(signed).signatures
        self.assertEqual((sig["status"]["kind"], sig["fingerprint"]), ("valid", fp))

        locked = tmo.encrypt(signed, "سر")
        self.assertTrue(tmo.is_encrypted(locked))
        self.assertEqual(tmo.open(locked, "سر").text, doc.text)

    def test_bad_picture(self):
        with self.assertRaises(tmo.TmoError):
            tmo.build("![x](x.png)", images={"x.png": b"nope"})

    def test_import_round_trip(self):
        back = tmo.import_file(EXAMPLES / "report-ar.tmo")
        self.assertEqual(back["source"], "tmo-file")
        rebuilt = tmo.open(tmo.build(back["markdown"]))
        self.assertEqual(rebuilt.title, "تقرير مشروع TMO")
        pdf = tmo.import_file(EXAMPLES / "report-ar.pdf")
        self.assertEqual(pdf["source"], "tmo")


if __name__ == "__main__":
    unittest.main()
