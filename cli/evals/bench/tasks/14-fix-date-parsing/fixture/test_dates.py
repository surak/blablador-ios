import unittest
from datetime import date
from dates import parse

class T(unittest.TestCase):
    def test_iso(self): self.assertEqual(parse("2024-03-15"), date(2024, 3, 15))
    def test_german(self): self.assertEqual(parse("15.03.2024"), date(2024, 3, 15))

if __name__ == "__main__": unittest.main()
