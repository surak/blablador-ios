from shop.cart import Cart
from shop.report import line
c = Cart(); c.add(10, 2); c.add(5)
print(c.total())
print(line(c.items))
