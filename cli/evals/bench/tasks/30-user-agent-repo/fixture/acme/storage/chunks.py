def chunks(data, size=1 << 20):
    return [data[i:i + size] for i in range(0, len(data), size)]
