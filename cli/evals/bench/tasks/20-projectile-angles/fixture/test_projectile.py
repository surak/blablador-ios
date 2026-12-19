import unittest
from projectile import range_m

class T(unittest.TestCase):
    def test_45(self): self.assertAlmostEqual(range_m(10, 45), 10.1937, places=3)
    def test_30(self): self.assertAlmostEqual(range_m(20, 30), 35.3119, places=3)

if __name__ == "__main__": unittest.main()
