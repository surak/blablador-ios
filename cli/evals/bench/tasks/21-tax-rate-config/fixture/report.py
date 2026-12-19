from shop import invoice

print("basket", invoice.line_total([(500, 2), (250, 4)]))
print("till", invoice.quick_total(1000))
